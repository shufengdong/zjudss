//! 联仿结果的 CAS 批量发布；配额、全部引用与运行终态共用一个事务。

use super::{ArtifactService, CosimRunError, now_ms};
use crate::auth::CurrentUser;
use crate::db::repositories::{
    ArtifactDraft, CosimArtifactOutputs, CosimRunRepo, NewCosimDataset, RepoError,
};
use crate::storage::StagedArtifact;
use std::sync::{Arc, Mutex};

pub(super) struct Publication {
    pub run_id: i32,
    pub manifest: String,
    pub datasets: Vec<NewCosimDataset>,
    pub drafts: Vec<ArtifactDraft>,
    pub staged: Vec<StagedArtifact>,
}

pub(super) async fn publish(
    repo: &CosimRunRepo,
    artifacts: &ArtifactService,
    user: &CurrentUser,
    publication: Publication,
) -> Result<(), CosimRunError> {
    let repo = repo.clone();
    let artifacts = artifacts.clone();
    let user = user.clone();
    // 发布任务持有独占锁直至事务提交或回滚，调用方取消也不会在 GC 与 blob 清理之间留下窗口。
    tokio::spawn(async move {
        #[cfg(feature = "e2e-test")]
        crate::testing::pause_result_publication(artifacts.store().data_dir(), publication.run_id)
            .await;
        let _guard = artifacts.exclusive_publication_guard().await;
        let store = artifacts.store().clone();
        let publish_store = store.clone();
        let published = Arc::new(Mutex::new(Vec::<String>::new()));
        let callback_paths = published.clone();
        let Publication {
            run_id,
            manifest,
            datasets,
            drafts,
            mut staged,
        } = publication;
        let result = repo
            .complete_with_artifacts(
                &user.id,
                CosimArtifactOutputs {
                    scope_id: user.storage_scope_id,
                    run_id,
                    manifest_json: manifest,
                    drafts,
                    datasets,
                    finished_at_ms: now_ms(),
                },
                move |index, path| {
                    let existed = publish_store
                        .resolve(path)
                        .map_err(|_| RepoError::Storage("结果路径无效".into()))?
                        .is_file();
                    publish_store
                        .publish(&mut staged[index], path)
                        .map_err(|_| RepoError::Storage("结果发布失败".into()))?;
                    if !existed {
                        callback_paths
                            .lock()
                            .expect("联仿发布路径")
                            .push(path.to_owned());
                    }
                    Ok(())
                },
            )
            .await;
        #[cfg(feature = "e2e-test")]
        crate::testing::finish_result_publication(store.data_dir(), run_id);
        if result.is_err() {
            for path in published.lock().expect("联仿发布路径").iter() {
                let _ = store.remove(path);
            }
        }
        result.map(|_| ()).map_err(super::cosim_execution::map_repo)
    })
    .await
    .map_err(|_| CosimRunError::new("internal_error", "结果发布任务中断"))?
}

/// 旧成功结果首次读取时校验原字节并计量迁入；保留原目录，直到用户明确删除所属会话。
async fn adopt_legacy_inner(
    repo: &CosimRunRepo,
    artifacts: &ArtifactService,
    data_dir: &std::path::Path,
    user: &crate::auth::UserId,
    record: &crate::db::models::CosimResultDatasetRecord,
) -> Result<i32, CosimRunError> {
    use crate::storage::{ArtifactStore, ParquetInspector, StageLimits};
    let _guard = artifacts.exclusive_publication_guard().await;
    let aggregate = repo
        .find(user, record.run_id)
        .await
        .map_err(super::cosim_execution::map_repo)?;
    let current = aggregate
        .datasets
        .iter()
        .find(|item| item.id == record.id)
        .ok_or_else(|| CosimRunError::new("not_found", "结果不存在"))?;
    if let Some(artifact) = current.artifact_id {
        return Ok(artifact);
    }
    let invalid = || CosimRunError::new("cosim_result_invalid", "历史结果的路径或内容校验失败");
    let filename = std::path::Path::new(&current.file_name);
    if filename.components().count() != 1
        || !matches!(
            filename.components().next(),
            Some(std::path::Component::Normal(_))
        )
    {
        return Err(invalid());
    }
    let result_dir = std::path::Path::new(&aggregate.run.result_dir);
    if result_dir != std::path::Path::new(&aggregate.run.work_dir).join("result") {
        return Err(invalid());
    }
    let canonical_root =
        std::fs::canonicalize(data_dir.join("cosim-runs")).map_err(|_| invalid())?;
    let canonical_result = std::fs::canonicalize(result_dir).map_err(|_| invalid())?;
    if !canonical_result.starts_with(canonical_root) {
        return Err(invalid());
    }
    let source = result_dir.join(filename);
    let info = std::fs::symlink_metadata(&source).map_err(|_| invalid())?;
    if !info.is_file() || info.file_type().is_symlink() {
        return Err(invalid());
    }
    let metadata = ParquetInspector::metadata(&source).map_err(|_| invalid())?;
    let (_, schema_hash) = super::datasets::schema_json_and_hash(&metadata);
    if schema_hash != current.schema_hash
        || i64::try_from(metadata.row_count).ok() != Some(current.row_count)
        || i64::try_from(metadata.size_bytes).ok() != Some(current.size_bytes)
    {
        return Err(invalid());
    }
    let mut staged = artifacts
        .store()
        .stage(
            std::fs::File::open(&source).map_err(|_| invalid())?,
            StageLimits {
                max_bytes: metadata.size_bytes,
            },
        )
        .map_err(|_| invalid())?;
    if staged.sha256 != current.sha256 {
        return Err(invalid());
    }
    let draft = ArtifactDraft {
        sha256: staged.sha256.clone(),
        size_bytes: current.size_bytes,
        storage_path: ArtifactStore::relative_path(&staged.sha256),
        format: "parquet".into(),
        media_type: Some("application/vnd.apache.parquet".into()),
        created_at_ms: now_ms(),
    };
    let store = artifacts.store().clone();
    let callback_store = store.clone();
    let published = Arc::new(Mutex::new(None::<String>));
    let callback_paths = published.clone();
    let result = repo
        .adopt_legacy_artifact(user, current.id, draft, move |_, path| {
            let existed = callback_store
                .resolve(path)
                .map_err(|_| RepoError::Storage("历史结果路径无效".into()))?
                .is_file();
            callback_store
                .publish(&mut staged, path)
                .map_err(|_| RepoError::Storage("历史结果迁入失败".into()))?;
            if !existed {
                *callback_paths.lock().expect("历史结果迁入路径") = Some(path.to_owned());
            }
            Ok(())
        })
        .await;
    if result.is_err()
        && let Some(path) = published.lock().expect("历史结果迁入路径").as_ref()
    {
        let _ = store.remove(path);
    }
    result.map_err(super::cosim_execution::map_repo)
}

pub(super) async fn adopt_legacy(
    repo: &CosimRunRepo,
    artifacts: &ArtifactService,
    data_dir: &std::path::Path,
    user: &crate::auth::UserId,
    record: &crate::db::models::CosimResultDatasetRecord,
) -> Result<i32, CosimRunError> {
    let repo = repo.clone();
    let artifacts = artifacts.clone();
    let data_dir = data_dir.to_path_buf();
    let user = user.clone();
    let record = record.clone();
    // 请求中断后仍完成引用事务与回滚，独占发布锁由后台任务持有。
    tokio::spawn(
        async move { adopt_legacy_inner(&repo, &artifacts, &data_dir, &user, &record).await },
    )
    .await
    .map_err(|_| CosimRunError::new("internal_error", "历史结果迁入任务中断"))?
}
