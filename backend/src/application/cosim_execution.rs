//! Z6：确认后的 HELICS 研究配置执行与结果读取。
//!
//! 执行器把每网络 model version 的 Parquet artifact 导出到私有工作树，调用
//! `cosim compose` 生成 QSTS 案例，再通过 `CosimEngine::run` 启动联邦。输入在接受事务中冻结并持有；
//! 结果通过 CAS 配额事务与成功状态一起发布，运行私有目录在终态回收。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::RecordBatch;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, Notify, watch};

use crate::adapters::AdapterError;
use crate::adapters::helics::{
    CosimComposeSpec, CosimEngine, CosimNamedInput, CosimNetworkDir, CosimPccBinding, CosimRunSpec,
};
use crate::auth::{CurrentUser, UserId};
use crate::db::repositories::{
    ArtifactDraft, CosimRunAggregate, CosimRunRepo, CosimStudyRepo, DataResourceRepo,
    FrozenCosimInput, NewCosimDataset, NewCosimRun, RepoError, VersionRepo,
};
use crate::engine_resources::HelicsResourceSnapshot;
use crate::storage::{ArtifactStore, ParquetInspector, StageLimits};

use super::{ArtifactService, RunScheduler, SessionCancellationRegistry, now_ms};

#[derive(Debug)]
pub struct CosimRunError {
    code: &'static str,
    message: String,
}

impl CosimRunError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn code(&self) -> &'static str {
        self.code
    }
}
impl std::fmt::Display for CosimRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for CosimRunError {}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartCosimRunRequest {
    pub client_run_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimDatasetView {
    pub name: String,
    pub dataset_id: Option<String>,
    pub file_name: String,
    pub schema: Value,
    pub schema_hash: String,
    pub row_count: i64,
    pub size_bytes: i64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimRunView {
    pub id: i32,
    pub session_id: i32,
    pub study_id: i32,
    pub study_revision: i64,
    pub client_run_id: String,
    pub status: String,
    pub stage: String,
    pub helics_snapshot_id: String,
    pub config_sha256: String,
    pub created_at_ms: i64,
    pub started_at_ms: Option<i64>,
    pub finished_at_ms: Option<i64>,
    pub error: Option<Value>,
    pub datasets: Vec<CosimDatasetView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimRunDeletionPreview {
    pub impact_token: String,
    pub impact: crate::db::repositories::CosimRunDeletionImpact,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimDatasetPage {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub offset: usize,
    pub next_offset: Option<usize>,
}

/// 联仿执行器的具名依赖；调度和会话取消与普通运行共用。
pub struct CosimExecutionDependencies {
    pub runs: CosimRunRepo,
    pub studies: CosimStudyRepo,
    pub versions: VersionRepo,
    pub resources: DataResourceRepo,
    pub artifacts: ArtifactService,
    pub engine: Arc<dyn CosimEngine>,
    pub snapshot: Arc<HelicsResourceSnapshot>,
    pub data_dir: PathBuf,
    pub scheduler: RunScheduler,
    pub session_cancellations: SessionCancellationRegistry,
}

#[derive(Clone)]
pub struct CosimExecutionService {
    runs: CosimRunRepo,
    studies: CosimStudyRepo,
    artifacts: ArtifactService,
    engine: Arc<dyn CosimEngine>,
    snapshot: Arc<HelicsResourceSnapshot>,
    data_dir: PathBuf,
    scheduler: RunScheduler,
    session_cancellations: SessionCancellationRegistry,
    cancellations: Arc<Mutex<HashMap<i32, RunCancellation>>>,
    completed: Arc<Notify>,
}

struct RunCancellation {
    user: UserId,
    session_id: i32,
    sender: watch::Sender<bool>,
}

#[derive(Deserialize)]
struct FrozenInputs {
    config: super::CosimStudyConfig,
    inputs: Vec<FrozenCosimInput>,
}

impl CosimExecutionService {
    pub fn new(dependencies: CosimExecutionDependencies) -> Self {
        Self {
            runs: dependencies.runs,
            studies: dependencies.studies,
            artifacts: dependencies.artifacts,
            engine: dependencies.engine,
            snapshot: dependencies.snapshot,
            data_dir: dependencies.data_dir,
            scheduler: dependencies.scheduler,
            session_cancellations: dependencies.session_cancellations,
            cancellations: Arc::new(Mutex::new(HashMap::new())),
            completed: Arc::new(Notify::new()),
        }
    }

    pub async fn start(
        &self,
        user: &CurrentUser,
        study_id: i32,
        request: StartCosimRunRequest,
    ) -> Result<CosimRunView, CosimRunError> {
        let service = self.clone();
        let user = user.clone();
        // HTTP 调用方离开后，已接受的数据库事务仍必须完成注册与调度。
        tokio::spawn(async move { service.start_inner(&user, study_id, request).await })
            .await
            .map_err(|_| CosimRunError::new("internal_error", "运行接受任务中断"))?
    }

    async fn start_inner(
        &self,
        user: &CurrentUser,
        study_id: i32,
        request: StartCosimRunRequest,
    ) -> Result<CosimRunView, CosimRunError> {
        if request.client_run_id.trim().is_empty() {
            return Err(CosimRunError::new(
                "cosim_run_invalid",
                "clientRunId 不能为空",
            ));
        }
        let study = self
            .studies
            .find(&user.id, study_id)
            .await
            .map_err(map_repo)?;
        if study.study.status != "confirmed" {
            return Err(CosimRunError::new("cosim_study_state", "研究配置尚未确认"));
        }
        let config_sha = hex::encode(Sha256::digest(study.study.config_json.as_bytes()));
        // 重放不占队列，也不依赖已被删除的输入或当前资源快照。
        if let Some(existing) = self
            .runs
            .find_client(&user.id, study.study.session_id, &request.client_run_id)
            .await
            .map_err(map_repo)?
        {
            if existing.run.study_id != study_id
                || existing.run.study_revision != study.study.revision
                || existing.run.config_sha256 != config_sha
            {
                return Err(CosimRunError::new(
                    "idempotency_conflict",
                    "clientRunId 对应的请求不一致",
                ));
            }
            return self.view(existing);
        }
        let config: super::CosimStudyConfig = serde_json::from_str(&study.study.config_json)
            .map_err(|_| CosimRunError::new("cosim_study_invalid", "冻结配置无效"))?;
        if study.study.helics_snapshot_id != self.snapshot.id
            || config.snapshot_id != self.snapshot.id
        {
            return Err(CosimRunError::new(
                "cosim_snapshot_stale",
                "确认配置所属资源快照已变化，请重新创建并确认研究",
            ));
        }
        let ticket = self
            .scheduler
            .try_admit(&user.id, study.study.session_id)
            .map_err(|_| CosimRunError::new("run_queue_full", "运行队列已满，请稍后重试"))?;
        let parent = self.data_dir.join("cosim-runs");
        std::fs::create_dir_all(&parent).map_err(io_error)?;
        // tempfile 使用独占创建；不同请求即使同毫秒接受也不会共享目录。
        let work = PrivateWorkDir::create(&parent).map_err(io_error)?;
        let work_dir = work.path.clone();
        let (aggregate, replayed) = self
            .runs
            .create_or_find(
                &user.id,
                NewCosimRun {
                    session_id: study.study.session_id,
                    study_id,
                    study_revision: study.study.revision,
                    client_run_id: request.client_run_id,
                    helics_snapshot_id: study.study.helics_snapshot_id,
                    config_sha256: config_sha,
                    work_dir: work_dir.to_string_lossy().to_string(),
                    result_dir: work_dir.join("result").to_string_lossy().to_string(),
                    report_dir: work_dir.join("report").to_string_lossy().to_string(),
                    now_ms: now_ms(),
                },
            )
            .await
            .map_err(map_repo)?;
        if !replayed {
            let work_dir = work.keep();
            let (sender, mut cancellation) = watch::channel(false);
            self.cancellations.lock().await.insert(
                aggregate.run.id,
                RunCancellation {
                    user: user.id.clone(),
                    session_id: aggregate.run.session_id,
                    sender,
                },
            );
            let mut session_cancel = self
                .session_cancellations
                .subscribe(&user.id, aggregate.run.session_id);
            let service = self.clone();
            let user = user.clone();
            let run_id = aggregate.run.id;
            tokio::spawn(async move {
                let outcome = tokio::select! {
                    biased;
                    _ = cancelled(&mut cancellation) => Err(CosimRunError::new("cosim_run_cancelled", "运行已取消")),
                    _ = cancelled(&mut session_cancel) => Err(CosimRunError::new("cosim_run_cancelled", "会话已取消")),
                    result = ticket.run(service.execute(&user, run_id)) => result,
                };
                if let Err(error) = outcome {
                    // 取消是终态；其他失败只允许修改非终态，不能覆盖已成功发布或用户取消。
                    if error.code() == "cosim_run_cancelled" {
                        let _ = service.runs.cancel(&user.id, run_id, now_ms()).await;
                    } else {
                        let _ = service
                            .runs
                            .fail(
                                &user.id,
                                run_id,
                                &json!({"code":error.code,"message":error.message}).to_string(),
                                now_ms(),
                            )
                            .await;
                    }
                }
                let _ = std::fs::remove_dir_all(work_dir);
                service.cancellations.lock().await.remove(&run_id);
                service.completed.notify_waiters();
            });
        }

        self.view(aggregate)
    }

    pub async fn get(&self, user: &UserId, id: i32) -> Result<CosimRunView, CosimRunError> {
        self.view(self.runs.find(user, id).await.map_err(map_repo)?)
    }

    pub async fn preview_deletion(
        &self,
        user: &UserId,
        id: i32,
    ) -> Result<CosimRunDeletionPreview, CosimRunError> {
        let token = super::opaque_token::generate_token();
        let token_hash = super::opaque_token::hash_token(&token);
        let now = now_ms();
        let expires = now + 5 * 60 * 1000;
        let impact = self
            .runs
            .preview_deletion(user, id, token_hash, expires, now)
            .await
            .map_err(map_deletion)?;
        Ok(CosimRunDeletionPreview {
            impact_token: token,
            impact,
            expires_at: crate::application::ms_to_iso(expires),
        })
    }

    pub async fn delete(
        &self,
        user: &UserId,
        id: i32,
        impact_token: &str,
    ) -> Result<(), CosimRunError> {
        if impact_token.len() != 64 {
            return Err(CosimRunError::new(
                "invalid_deletion_impact_token",
                "删除确认已失效",
            ));
        }
        let token_hash = super::opaque_token::hash_token(impact_token);
        let work_dir = self
            .runs
            .delete_run(user, id, token_hash, now_ms())
            .await
            .map_err(map_deletion)?;
        crate::db::cleanup_cosim_work_dir(&work_dir);
        Ok(())
    }

    pub async fn list_for_study(
        &self,
        user: &UserId,
        study_id: i32,
    ) -> Result<Vec<CosimRunView>, CosimRunError> {
        let aggregates = self
            .runs
            .list_for_study(user, study_id)
            .await
            .map_err(map_repo)?;
        aggregates
            .into_iter()
            .map(|aggregate| self.view(aggregate))
            .collect()
    }

    pub async fn cancel(&self, user: &UserId, id: i32) -> Result<(), CosimRunError> {
        self.runs
            .cancel(user, id, now_ms())
            .await
            .map_err(map_repo)?;
        if let Some(entry) = self.cancellations.lock().await.get(&id) {
            entry.sender.send_replace(true);
        }
        Ok(())
    }

    /// 会话已关闭写入后，等待所属执行任务停止并清理私有文件。
    pub async fn stop_session(&self, user: &UserId, session_id: i32) {
        loop {
            let completed = self.completed.notified();
            tokio::pin!(completed);
            completed.as_mut().enable();
            let entries = self.cancellations.lock().await;
            let mut pending = false;
            for entry in entries
                .values()
                .filter(|entry| &entry.user == user && entry.session_id == session_id)
            {
                pending = true;
                entry.sender.send_replace(true);
            }
            drop(entries);
            if !pending {
                return;
            }
            completed.await;
        }
    }

    pub async fn dataset_page(
        &self,
        user: &UserId,
        run_id: i32,
        dataset: &str,
        offset: usize,
        limit: usize,
    ) -> Result<CosimDatasetPage, CosimRunError> {
        let aggregate = self.runs.find(user, run_id).await.map_err(map_repo)?;
        let record = aggregate
            .datasets
            .iter()
            .find(|record| record.dataset == dataset)
            .ok_or_else(|| CosimRunError::new("not_found", "结果 dataset 不存在"))?;
        let path = self.result_path(user, record).await?;
        let limit = limit.clamp(1, 500);
        let batches = ParquetInspector::projection(&path, &[], offset, limit)
            .map_err(|error| CosimRunError::new("cosim_result_invalid", error.to_string()))?;
        let columns = batches
            .first()
            .map(|batch| {
                batch
                    .schema()
                    .fields()
                    .iter()
                    .map(|field| field.name().clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut rows = Vec::new();
        for batch in &batches {
            for row in 0..batch.num_rows() {
                rows.push(record_values(batch, row)?);
            }
        }
        let next_offset = offset.saturating_add(rows.len());
        Ok(CosimDatasetPage {
            columns,
            rows,
            offset,
            next_offset: (next_offset < record.row_count as usize).then_some(next_offset),
        })
    }

    pub async fn dataset_path(
        &self,
        user: &UserId,
        run_id: i32,
        dataset: &str,
    ) -> Result<PathBuf, CosimRunError> {
        let aggregate = self.runs.find(user, run_id).await.map_err(map_repo)?;
        let record = aggregate
            .datasets
            .iter()
            .find(|record| record.dataset == dataset)
            .ok_or_else(|| CosimRunError::new("not_found", "结果 dataset 不存在"))?;
        let path = self.result_path(user, record).await?;
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|_| CosimRunError::new("not_found", "结果文件不存在"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(CosimRunError::new(
                "cosim_result_invalid",
                "结果文件必须是普通文件",
            ));
        }
        Ok(path)
    }

    async fn result_path(
        &self,
        user: &UserId,
        record: &crate::db::models::CosimResultDatasetRecord,
    ) -> Result<PathBuf, CosimRunError> {
        let artifact_id = match record.artifact_id {
            Some(id) => id,
            None => {
                super::cosim_publication::adopt_legacy(
                    &self.runs,
                    &self.artifacts,
                    &self.data_dir,
                    user,
                    record,
                )
                .await?
            }
        };
        let scope_id = self.runs.scope_id(user).await.map_err(map_repo)?;
        let artifact = self
            .artifacts
            .find_owned(scope_id, artifact_id)
            .await
            .map_err(|_| CosimRunError::new("not_found", "结果文件不存在"))?;
        self.artifacts
            .store()
            .resolve(&artifact.storage_path)
            .map_err(|_| CosimRunError::new("cosim_result_invalid", "结果 artifact 无效"))
    }

    async fn execute(&self, user: &CurrentUser, run_id: i32) -> Result<(), CosimRunError> {
        self.runs
            .mark_running(&user.id, run_id, now_ms())
            .await
            .map_err(map_repo)?;
        let aggregate = self.runs.find(&user.id, run_id).await.map_err(map_repo)?;
        let frozen: FrozenInputs = serde_json::from_str(&aggregate.run.input_snapshot_json)
            .map_err(|_| CosimRunError::new("cosim_study_invalid", "冻结输入无效"))?;
        let config = frozen.config;
        if aggregate.run.helics_snapshot_id != self.snapshot.id
            || config.snapshot_id != self.snapshot.id
        {
            return Err(CosimRunError::new(
                "cosim_snapshot_stale",
                "运行资源快照已变化",
            ));
        }
        let template = self
            .snapshot
            .cases
            .iter()
            .find(|case| case.case_id == config.template_case_id)
            .ok_or_else(|| CosimRunError::new("cosim_template_missing", "模板案例不存在"))?;
        let work = PathBuf::from(&aggregate.run.work_dir);
        let input = work.join("input");
        copy_tree(&template.root, &input.join("template")).map_err(io_error)?;
        for binding in frozen.inputs {
            let relative = Path::new(&binding.relative_path);
            if relative
                .components()
                .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                return Err(CosimRunError::new(
                    "cosim_study_invalid",
                    "冻结输入路径无效",
                ));
            }
            let target = input.join(relative);
            std::fs::create_dir_all(target.parent().expect("输入有父目录")).map_err(io_error)?;
            let mut source = self
                .artifacts
                .open_owned(user.storage_scope_id, binding.artifact_id)
                .await
                .map_err(|_| CosimRunError::new("cosim_study_invalid", "冻结输入不可用"))?;
            let mut file = std::fs::File::create(target).map_err(io_error)?;
            std::io::copy(&mut source, &mut file).map_err(io_error)?;
        }
        let data_path = |name: &str| {
            config
                .data_bindings
                .iter()
                .find(|binding| binding.input_name == name)
                .map(|_| PathBuf::from("data").join(format!("{}.parquet", name.replace('.', "_"))))
        };
        let compose = CosimComposeSpec {
            input_tree: input.clone(),
            template_case_relative: PathBuf::from("template"),
            case_out_relative: PathBuf::from("case"),
            report_relative: PathBuf::from("compose-report"),
            networks: config
                .federates
                .iter()
                .map(|federate| CosimNetworkDir {
                    id: federate.federate_id.clone(),
                    relative_path: PathBuf::from("networks").join(&federate.federate_id),
                })
                .collect(),
            pccs: config
                .pccs
                .iter()
                .map(|pcc| CosimPccBinding {
                    pcc_id: pcc.pcc_id.clone(),
                    from_federate: pcc.from_federate.clone(),
                    to_federate: pcc.to_federate.clone(),
                    distribution_bus: pcc.distribution_bus.clone(),
                    microgrid_bus: pcc.microgrid_bus.clone(),
                    zb_r: pcc.zb_r,
                    zb_x: pcc.zb_x,
                })
                .collect(),
            distribution_multiplier: data_path("scenario.distribution_load_multiplier"),
            microgrid_multiplier: data_path("scenario.microgrid_load_multiplier"),
        };
        let composed = self.engine.compose(compose).await.map_err(adapter_error)?;
        self.runs
            .set_stage(&user.id, run_id, "running")
            .await
            .map_err(map_repo)?;
        let selection = write_result_selection(&input, &config.result_selection)?;
        let mut named_inputs = vec![selection];
        if let Some(relative_path) = data_path("scenario.events") {
            named_inputs.push(CosimNamedInput {
                name: "scenario.events".into(),
                relative_path,
            });
        }
        let result_dir = work.join("result");
        let report_dir = work.join("report");
        std::fs::create_dir_all(&report_dir).map_err(io_error)?;
        let execution = self
            .engine
            .run(CosimRunSpec {
                input_tree: input,
                case_relative: composed.case_relative,
                named_inputs,
                result_dir: result_dir.clone(),
                report_dir,
            })
            .await
            .map_err(adapter_error)?;
        let actual = execution
            .datasets
            .iter()
            .map(|output| output.name.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let expected = config
            .result_selection
            .iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        if actual != expected || actual.len() != execution.datasets.len() || actual.is_empty() {
            return Err(CosimRunError::new(
                "cosim_result_invalid",
                "引擎结果与已确认选择不一致",
            ));
        }
        let mut datasets = Vec::new();
        let mut drafts = Vec::new();
        let mut staged = Vec::new();
        for output in execution.datasets {
            let info = std::fs::symlink_metadata(&output.path).map_err(io_error)?;
            let canonical = std::fs::canonicalize(&output.path).map_err(io_error)?;
            if info.file_type().is_symlink()
                || !info.is_file()
                || !canonical.starts_with(std::fs::canonicalize(&result_dir).map_err(io_error)?)
            {
                return Err(CosimRunError::new(
                    "cosim_result_invalid",
                    "结果必须位于本次运行目录",
                ));
            }
            let metadata = ParquetInspector::metadata(&output.path)
                .map_err(|_| CosimRunError::new("cosim_result_invalid", "结果 Parquet 无效"))?;
            let (schema_json, schema_hash) = super::datasets::schema_json_and_hash(&metadata);
            let item = self
                .artifacts
                .store()
                .stage(
                    std::fs::File::open(&output.path).map_err(io_error)?,
                    StageLimits {
                        max_bytes: metadata.size_bytes,
                    },
                )
                .map_err(|_| CosimRunError::new("cosim_result_invalid", "结果暂存失败"))?;
            let size_bytes = i64::try_from(item.size_bytes)
                .map_err(|_| CosimRunError::new("cosim_result_invalid", "结果过大"))?;
            drafts.push(ArtifactDraft {
                sha256: item.sha256.clone(),
                size_bytes,
                storage_path: ArtifactStore::relative_path(&item.sha256),
                format: "parquet".into(),
                media_type: Some("application/vnd.apache.parquet".into()),
                created_at_ms: now_ms(),
            });
            datasets.push(NewCosimDataset {
                dataset: output.name,
                file_name: output
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_string(),
                schema_json,
                schema_hash,
                row_count: i64::try_from(metadata.row_count).unwrap_or(i64::MAX),
                size_bytes,
                sha256: item.sha256.clone(),
            });
            staged.push(item);
        }
        super::cosim_publication::publish(
            &self.runs,
            &self.artifacts,
            user,
            super::cosim_publication::Publication {
                run_id,
                manifest: execution.result_manifest.to_string(),
                datasets,
                drafts,
                staged,
            },
        )
        .await
    }

    fn view(&self, aggregate: CosimRunAggregate) -> Result<CosimRunView, CosimRunError> {
        Ok(CosimRunView {
            id: aggregate.run.id,
            session_id: aggregate.run.session_id,
            study_id: aggregate.run.study_id,
            study_revision: aggregate.run.study_revision,
            client_run_id: aggregate.run.client_run_id,
            status: aggregate.run.status,
            stage: aggregate.run.stage,
            helics_snapshot_id: aggregate.run.helics_snapshot_id,
            config_sha256: aggregate.run.config_sha256,
            created_at_ms: aggregate.run.created_at_ms,
            started_at_ms: aggregate.run.started_at_ms,
            finished_at_ms: aggregate.run.finished_at_ms,
            error: aggregate
                .run
                .error_json
                .as_deref()
                .and_then(|text| serde_json::from_str::<Value>(text).ok()),
            datasets: aggregate
                .datasets
                .into_iter()
                .map(|dataset| CosimDatasetView {
                    name: dataset.dataset,
                    dataset_id: dataset.result_dataset_id.map(|id| id.to_string()),
                    file_name: dataset.file_name,
                    schema: serde_json::from_str(&dataset.schema_json).unwrap_or(Value::Null),
                    schema_hash: dataset.schema_hash,
                    row_count: dataset.row_count,
                    size_bytes: dataset.size_bytes,
                    sha256: dataset.sha256,
                })
                .collect(),
        })
    }
}

async fn cancelled(receiver: &mut watch::Receiver<bool>) {
    loop {
        if *receiver.borrow_and_update() {
            return;
        }
        if receiver.changed().await.is_err() {
            return;
        }
    }
}

fn write_result_selection(
    input: &Path,
    selection: &[String],
) -> Result<CosimNamedInput, CosimRunError> {
    let names = super::cosim_studies::RESULT_DATASETS;
    let batch = RecordBatch::try_from_iter(vec![
        (
            "dataset",
            Arc::new(arrow_array::StringArray::from(names.to_vec())) as arrow_array::ArrayRef,
        ),
        (
            "selected",
            Arc::new(arrow_array::BooleanArray::from(
                names
                    .iter()
                    .map(|name| selection.iter().any(|selected| selected == name))
                    .collect::<Vec<_>>(),
            )) as arrow_array::ArrayRef,
        ),
    ])
    .map_err(|_| CosimRunError::new("cosim_study_invalid", "结果选择无效"))?;
    let relative_path = PathBuf::from("result-selection.parquet");
    let file = std::fs::File::create(input.join(&relative_path)).map_err(io_error)?;
    let properties = parquet::file::properties::WriterProperties::builder()
        .set_compression(parquet::basic::Compression::SNAPPY)
        .build();
    let mut writer = parquet::arrow::ArrowWriter::try_new(file, batch.schema(), Some(properties))
        .map_err(|_| CosimRunError::new("cosim_run_failed", "结果选择写入失败"))?;
    writer
        .write(&batch)
        .and_then(|_| writer.close().map(|_| ()))
        .map_err(|_| CosimRunError::new("cosim_run_failed", "结果选择写入失败"))?;
    Ok(CosimNamedInput {
        name: "study.result_selection".into(),
        relative_path,
    })
}

pub(super) fn map_repo(error: RepoError) -> CosimRunError {
    match error {
        RepoError::NotFound => CosimRunError::new("not_found", "运行不存在"),
        RepoError::VersionConflict => {
            CosimRunError::new("cosim_revision_stale", "运行 revision 已变化")
        }
        RepoError::InvalidState(message) => CosimRunError::new("cosim_run_state", message),
        RepoError::IdempotencyConflict => {
            CosimRunError::new("idempotency_conflict", "clientRunId 对应的请求不一致")
        }
        RepoError::QuotaExceeded => {
            CosimRunError::new("storage_quota_exceeded", "存储配额不足，结果未发布")
        }
        _ => CosimRunError::new("internal_error", "联仿运行存储失败"),
    }
}

fn map_deletion(error: crate::db::repositories::CosimRunDeletionError) -> CosimRunError {
    use crate::db::repositories::{CosimRunDeletionError, RepoError};
    match error {
        CosimRunDeletionError::Repository(RepoError::NotFound) => {
            CosimRunError::new("not_found", "运行不存在")
        }
        CosimRunDeletionError::Repository(RepoError::InvalidState(message)) => {
            CosimRunError::new("cosim_run_state", message)
        }
        CosimRunDeletionError::Repository(_) => {
            CosimRunError::new("internal_error", "联仿运行存储失败")
        }
        CosimRunDeletionError::RunBusy => CosimRunError::new("run_busy", "运行尚未结束"),
        CosimRunDeletionError::ResultBusy => {
            CosimRunError::new("result_busy", "运行结果正在被使用")
        }
        CosimRunDeletionError::InvalidDeletionToken => {
            CosimRunError::new("invalid_deletion_impact_token", "删除确认已失效")
        }
        CosimRunDeletionError::DeletionImpactChanged => {
            CosimRunError::new("deletion_impact_changed", "删除影响已经变化")
        }
        CosimRunDeletionError::Deleted => CosimRunError::new("cosim_run_state", "运行已删除"),
    }
}

fn adapter_error(_error: AdapterError) -> CosimRunError {
    CosimRunError::new("cosim_run_failed", "联合仿真引擎执行失败")
}

fn io_error(_error: std::io::Error) -> CosimRunError {
    CosimRunError::new("cosim_run_failed", "运行文件处理失败")
}

fn record_values(batch: &RecordBatch, row: usize) -> Result<Vec<Value>, CosimRunError> {
    use arrow_array::Array;
    let mut values = Vec::with_capacity(batch.num_columns());
    for column in batch.columns() {
        if column.is_null(row) {
            values.push(Value::Null);
            continue;
        }
        let value = match column.data_type() {
            arrow_schema::DataType::Boolean => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::BooleanArray>()
                    .expect("bool")
                    .value(row)
            ),
            arrow_schema::DataType::Int64 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::Int64Array>()
                    .expect("i64")
                    .value(row)
            ),
            arrow_schema::DataType::UInt64 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::UInt64Array>()
                    .expect("u64")
                    .value(row)
            ),
            arrow_schema::DataType::Float64 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::Float64Array>()
                    .expect("f64")
                    .value(row)
            ),
            arrow_schema::DataType::Utf8 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::StringArray>()
                    .expect("str")
                    .value(row)
            ),
            _ => Value::String(format!("<unsupported:{:?}>", column.data_type())),
        };
        values.push(value);
    }
    Ok(values)
}

fn copy_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let destination = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else {
            std::fs::copy(entry.path(), &destination)?;
        }
    }
    Ok(())
}

struct PrivateWorkDir {
    path: PathBuf,
    persisted: bool,
}
impl PrivateWorkDir {
    fn create(parent: &Path) -> std::io::Result<Self> {
        loop {
            let mut bytes = [0_u8; 24];
            getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
            let path = parent.join(format!("run-{}", hex::encode(bytes)));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    return Ok(Self {
                        path,
                        persisted: false,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
    fn keep(mut self) -> PathBuf {
        self.persisted = true;
        self.path.clone()
    }
}
impl Drop for PrivateWorkDir {
    fn drop(&mut self) {
        if !self.persisted {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}
