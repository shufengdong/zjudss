//! 联仿运行的真实数据库、冻结输入、调度与 CAS 发布回归；只替换外部引擎。

use arrow_array::{BooleanArray, RecordBatch, StringArray};
use async_trait::async_trait;
use diesel::{ExpressionMethods, QueryDsl, RunQueryDsl, connection::SimpleConnection};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zjudss::adapters::helics::*;
use zjudss::adapters::{AdapterError, CapturedStream, EngineDatasetOutput, InspectOutcome};
use zjudss::application::{
    ArtifactService, CosimExecutionDependencies, CosimExecutionService, DatasetService, EventBus,
    RunScheduler, SessionCancellationRegistry, StartCosimRunRequest,
};
use zjudss::auth::{CurrentUser, UserId};
use zjudss::db::{DbPool, repositories::*};
use zjudss::engine_resources::{HelicsCase, HelicsResourceSnapshot};
use zjudss::storage::{ArtifactStore, ParquetInspector};

#[derive(Default)]
struct ProbeEngine {
    selections: Mutex<Vec<Vec<(String, bool)>>>,
    input_trees: Mutex<Vec<PathBuf>>,
}

#[async_trait]
impl CosimEngine for ProbeEngine {
    fn capabilities(&self) -> &HelicsCapabilities {
        unreachable!()
    }
    fn binary_sha256(&self) -> &str {
        "test"
    }
    async fn project(&self, _: CosimProjectSpec) -> Result<CosimProjected, AdapterError> {
        unreachable!()
    }
    async fn validate(&self, _: CosimValidateSpec) -> Result<InspectOutcome, AdapterError> {
        unreachable!()
    }
    async fn replay(&self, _: &Path) -> Result<serde_json::Value, AdapterError> {
        unreachable!()
    }
    async fn compose(&self, spec: CosimComposeSpec) -> Result<CosimComposed, AdapterError> {
        self.input_trees.lock().unwrap().push(spec.input_tree);
        Ok(CosimComposed {
            case_relative: PathBuf::from("case"),
            manifest: json!({}),
        })
    }
    async fn run(&self, spec: CosimRunSpec) -> Result<CosimRunOutput, AdapterError> {
        let mut selected = Vec::new();
        if let Some(input) = spec
            .named_inputs
            .iter()
            .find(|input| input.name == "study.result_selection")
        {
            for batch in ParquetInspector::projection(
                &spec.input_tree.join(&input.relative_path),
                &[],
                0,
                100,
            )
            .unwrap()
            {
                let names = batch
                    .column_by_name("dataset")
                    .unwrap()
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                let flags = batch
                    .column_by_name("selected")
                    .unwrap()
                    .as_any()
                    .downcast_ref::<BooleanArray>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    selected.push((names.value(row).to_owned(), flags.value(row)));
                }
            }
        }
        self.selections.lock().unwrap().push(selected.clone());
        std::fs::create_dir_all(&spec.result_dir).unwrap();
        let names = if selected.is_empty() {
            vec![
                "bus_voltage".into(),
                "pcc_exchange".into(),
                "coupling_status".into(),
                "summary".into(),
                "event".into(),
            ]
        } else {
            selected
                .into_iter()
                .filter_map(|(name, selected)| selected.then_some(name))
                .collect()
        };
        let mut datasets = Vec::new();
        for name in names {
            let path = spec.result_dir.join(format!("{name}.parquet"));
            let batch = RecordBatch::try_from_iter(vec![(
                name.as_str(),
                Arc::new(arrow_array::Float64Array::from(vec![1.0, 2.0])) as arrow_array::ArrayRef,
            )])
            .unwrap();
            let mut writer = parquet::arrow::ArrowWriter::try_new(
                std::fs::File::create(&path).unwrap(),
                batch.schema(),
                Some(
                    parquet::file::properties::WriterProperties::builder()
                        .set_compression(parquet::basic::Compression::SNAPPY)
                        .build(),
                ),
            )
            .unwrap();
            writer.write(&batch).unwrap();
            writer.close().unwrap();
            datasets.push(EngineDatasetOutput {
                name,
                metadata: ParquetInspector::metadata(&path).unwrap(),
                path,
            });
        }
        Ok(CosimRunOutput {
            exit_code: 0,
            stdout: CapturedStream::empty(),
            stderr: CapturedStream::empty(),
            datasets,
            result_manifest: json!({}),
        })
    }
}

struct Fixture {
    root: tempfile::TempDir,
    pool: DbPool,
    user: CurrentUser,
    engine: Arc<ProbeEngine>,
    service: CosimExecutionService,
    artifacts: ArtifactService,
    scheduler: RunScheduler,
    cancellations: SessionCancellationRegistry,
}

fn fixture(snapshot_id: &str) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runtime.db").display()
    ))
    .unwrap();
    zjudss::db::run_migrations(&mut pool.get().unwrap()).unwrap();
    pool.get().unwrap().batch_execute("INSERT INTO storage_scopes(id,kind,scope_key,created_at_ms,updated_at_ms) VALUES(1,'user','u1',1,1); INSERT INTO users(id,name,password_hash,storage_scope_id,created_at_ms) VALUES('u1','One','x',1,1); INSERT INTO sessions(id,title,created_at_ms,updated_at_ms,user_id,title_source) VALUES(1,'联合仿真',1,1,'u1','default'); INSERT INTO workspaces(id,session_id,created_at_ms,updated_at_ms) VALUES(1,1,1,1);").unwrap();
    let config = json!({"engineKind":"psa_helics","templateCaseId":"case","snapshotId":"snap","federates":[],"dataBindings":[],"structs":[],"pccs":[],"resultSelection":["bus_voltage","pcc_exchange","coupling_status","summary"]});
    diesel::sql_query("INSERT INTO cosim_studies(id,session_id,template_case_id,helics_snapshot_id,status,revision,intent_json,config_json,created_at_ms,updated_at_ms) VALUES(1,1,'case','snap','confirmed',1,'{}',?1,1,1)").bind::<diesel::sql_types::Text,_>(config.to_string()).execute(&mut pool.get().unwrap()).unwrap();
    let template = root.path().join("template");
    std::fs::create_dir(&template).unwrap();
    let snapshot = Arc::new(HelicsResourceSnapshot {
        id: snapshot_id.into(),
        root: root.path().to_path_buf(),
        docs_root: root.path().to_path_buf(),
        catalog_sha256: "a".repeat(64),
        docs_manifest_sha256: "b".repeat(64),
        engine_kind: "psa_helics".into(),
        engine_contract: "psa-helics-parquet-v1".into(),
        cases: vec![HelicsCase {
            case_id: "case".into(),
            study: "qsts".into(),
            manifest_sha256: "c".repeat(64),
            required_capabilities: vec![],
            platforms: vec![],
            status: "published".into(),
            variant: None,
            networks: vec![],
            microgrids: vec![],
            tick_count: Some(2),
            step_s: Some(60.0),
            pcc_defaults: vec![],
            root: template,
        }],
        sections: vec![],
    });
    let artifacts = ArtifactService::new(
        ArtifactStore::new(root.path().to_path_buf()).unwrap(),
        ArtifactRepo::new(pool.clone()),
        StorageScopeRepo::new(pool.clone(), Default::default()),
    );
    let engine = Arc::new(ProbeEngine::default());
    let scheduler = RunScheduler::new(1, 1, 1);
    let cancellations = SessionCancellationRegistry::default();
    let service = CosimExecutionService::new(CosimExecutionDependencies {
        runs: CosimRunRepo::new(pool.clone()),
        studies: CosimStudyRepo::new(pool.clone()),
        versions: VersionRepo::new(pool.clone()),
        resources: DataResourceRepo::new(pool.clone()),
        artifacts: artifacts.clone(),
        engine: engine.clone(),
        snapshot,
        data_dir: root.path().to_path_buf(),
        scheduler: scheduler.clone(),
        session_cancellations: cancellations.clone(),
    });
    let user = CurrentUser {
        id: UserId("u1".into()),
        name: "One".into(),
        storage_scope_id: 1,
        auth_session_hash: String::new(),
    };
    Fixture {
        root,
        pool,
        user,
        engine,
        service,
        artifacts,
        scheduler,
        cancellations,
    }
}

async fn finish(f: &Fixture, id: i32) -> zjudss::application::CosimRunView {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let run = f.service.get(&f.user.id, id).await.unwrap();
            if matches!(run.status.as_str(), "succeeded" | "failed" | "cancelled") {
                return run;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn selected_results_are_passed_as_boolean_parquet_and_stored_in_cas() {
    let f = fixture("snap");
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "selection".into(),
            },
        )
        .await
        .unwrap();
    let done = finish(&f, run.id).await;
    assert_eq!(done.status, "succeeded", "{:?}", done.error);
    assert_eq!(done.datasets.len(), 4);
    assert!(!done.datasets.iter().any(|dataset| dataset.name == "event"));
    assert!(done.started_at_ms.is_some());
    assert_eq!(
        f.engine.selections.lock().unwrap()[0]
            .iter()
            .find(|(name, _)| name == "event")
            .map(|(_, selected)| *selected),
        Some(false)
    );
    assert!(
        f.service
            .dataset_path(&f.user.id, run.id, "bus_voltage")
            .await
            .unwrap()
            .starts_with(f.root.path().join("objects"))
    );
    assert!(f.artifacts.get_usage(1).await.unwrap().used_artifacts > 0);
    assert_eq!(
        f.service
            .dataset_page(&f.user.id, run.id, "bus_voltage", 1, 1)
            .await
            .unwrap()
            .rows
            .len(),
        1
    );
    assert!(
        done.datasets
            .iter()
            .all(|dataset| dataset.dataset_id.is_some())
    );
    #[derive(diesel::QueryableByName)]
    struct Count {
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        count: i64,
    }
    let count = diesel::sql_query("SELECT count(*) count FROM result_datasets WHERE cosim_run_id=?1 AND artifact_id IS NOT NULL")
        .bind::<diesel::sql_types::Integer,_>(run.id)
        .get_result::<Count>(&mut f.pool.get().unwrap()).unwrap().count;
    assert_eq!(count, 4);
}

#[tokio::test]
async fn deleted_result_dataset_is_collected_and_remaining_cosim_results_stay_readable() {
    let f = fixture("snap");
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "delete-result".into(),
            },
        )
        .await
        .unwrap();
    let done = finish(&f, run.id).await;
    assert_eq!(done.status, "succeeded", "{:?}", done.error);
    let bus = done
        .datasets
        .iter()
        .find(|dataset| dataset.name == "bus_voltage")
        .unwrap();
    let dataset_id = bus.dataset_id.as_ref().unwrap().parse::<i32>().unwrap();
    let deleted_path = f
        .service
        .dataset_path(&f.user.id, run.id, "bus_voltage")
        .await
        .unwrap();
    let datasets = DatasetService::new(
        ResultRepo::new(f.pool.clone()),
        f.artifacts.clone(),
        MessageRepo::new(f.pool.clone()),
        EventBus::new(),
    );
    datasets
        .delete(&f.user, dataset_id)
        .await
        .expect("删除单个联仿结果必须完成实际 GC，不能被审计外键阻塞");
    assert!(!deleted_path.exists());
    assert_eq!(
        f.artifacts
            .collect_unreferenced()
            .await
            .unwrap()
            .removed_artifacts,
        0,
        "后续启动 GC 仍可安全重放"
    );

    let after = f.service.get(&f.user.id, run.id).await.unwrap();
    assert_eq!(after.datasets.len(), 3);
    assert!(
        after
            .datasets
            .iter()
            .all(|dataset| dataset.name != "bus_voltage")
    );
    assert!(
        f.service
            .dataset_path(&f.user.id, run.id, "bus_voltage")
            .await
            .is_err()
    );
    for dataset in &after.datasets {
        assert_eq!(
            f.service
                .dataset_page(&f.user.id, run.id, &dataset.name, 1, 1)
                .await
                .unwrap()
                .rows
                .len(),
            1
        );
    }
    use zjudss::db::schema::cosim_result_datasets as audit;
    let (artifact_id, sha256, result_dataset_id, deleted_at_ms) = audit::table
        .filter(audit::run_id.eq(run.id))
        .filter(audit::result_dataset_id.eq(dataset_id))
        .select((
            audit::artifact_id,
            audit::sha256,
            audit::result_dataset_id,
            audit::deleted_at_ms,
        ))
        .first::<(Option<i32>, String, Option<i32>, Option<i64>)>(&mut f.pool.get().unwrap())
        .unwrap();
    assert_eq!(artifact_id, None);
    assert_eq!(sha256, bus.sha256);
    assert_eq!(result_dataset_id, Some(dataset_id));
    assert!(deleted_at_ms.is_some());
}

#[tokio::test]
async fn stale_confirmed_snapshot_cannot_start() {
    let f = fixture("new-snapshot");
    let result = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "stale".into(),
            },
        )
        .await;
    assert_eq!(result.unwrap_err().code(), "cosim_snapshot_stale");
    assert!(
        CosimRunRepo::new(f.pool.clone())
            .list_for_study(&f.user.id, 1)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn scheduler_queue_limit_cancel_and_idempotent_replay_are_shared() {
    let f = fixture("snap");
    let blocker = f.scheduler.try_admit(&f.user.id, 1).unwrap();
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "queued".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(f.scheduler.waiting_count(), 1);
    let full = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "full".into(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(full.code(), "run_queue_full");
    assert_eq!(
        f.service
            .start(
                &f.user,
                1,
                StartCosimRunRequest {
                    client_run_id: "queued".into()
                }
            )
            .await
            .unwrap()
            .id,
        run.id
    );
    f.service.cancel(&f.user.id, run.id).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while f.scheduler.waiting_count() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(f.engine.input_trees.lock().unwrap().is_empty());
    assert_eq!(finish(&f, run.id).await.status, "cancelled");
    drop(blocker);
}

#[tokio::test]
async fn session_cancellation_is_terminal_before_scheduler_permit() {
    let f = fixture("snap");
    let _blocker = f.scheduler.try_admit(&f.user.id, 1).unwrap();
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "session-cancel".into(),
            },
        )
        .await
        .unwrap();
    f.cancellations.cancel(&f.user.id, 1);
    assert_eq!(finish(&f, run.id).await.status, "cancelled");
    assert!(f.engine.input_trees.lock().unwrap().is_empty());
}

#[tokio::test]
async fn storage_quota_rejects_the_whole_result_batch_and_blobs() {
    let f = fixture("snap");
    f.artifacts
        .set_limits(
            1,
            zjudss::application::StorageLimits {
                artifact_limit: 2,
                byte_limit: i64::MAX,
                warning_ratio: 0.8,
            },
        )
        .await
        .unwrap();
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "quota".into(),
            },
        )
        .await
        .unwrap();
    let done = finish(&f, run.id).await;
    assert_eq!(done.status, "failed");
    assert_eq!(done.error.unwrap()["code"], "storage_quota_exceeded");
    assert!(done.datasets.is_empty());
    let usage = f.artifacts.get_usage(1).await.unwrap();
    assert_eq!((usage.used_artifacts, usage.used_bytes), (0, 0));
    assert!(object_files(&f.root.path().join("objects")) == 0);
}

#[tokio::test]
async fn concurrent_requests_have_distinct_exclusive_work_directories() {
    let f = fixture("snap");
    let (left, right) = tokio::join!(
        f.service.start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "left".into()
            }
        ),
        f.service.start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "right".into()
            }
        )
    );
    let left = left.unwrap();
    let right = right.unwrap();
    let repo = CosimRunRepo::new(f.pool.clone());
    assert_ne!(
        repo.find(&f.user.id, left.id).await.unwrap().run.work_dir,
        repo.find(&f.user.id, right.id).await.unwrap().run.work_dir
    );
    assert_eq!(finish(&f, left.id).await.status, "succeeded");
    assert_eq!(finish(&f, right.id).await.status, "succeeded");
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn terminal_run_deletion_previews_releases_results_and_hides_run() {
    let f = fixture("snap");
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "delete-me".into(),
            },
        )
        .await
        .unwrap();
    let done = finish(&f, run.id).await;
    assert_eq!(done.status, "succeeded", "{:?}", done.error);
    let before = f.artifacts.get_usage(1).await.unwrap();
    let preview = f
        .service
        .preview_deletion(&f.user.id, run.id)
        .await
        .unwrap();
    assert_eq!(preview.impact.status, "succeeded");
    assert_eq!(preview.impact.result_count, done.datasets.len() as i64);
    assert_eq!(preview.impact.result_ids.len(), done.datasets.len());
    f.service
        .delete(&f.user.id, run.id, &preview.impact_token)
        .await
        .unwrap();
    let missing = f.service.get(&f.user.id, run.id).await.unwrap_err();
    assert_eq!(missing.code(), "not_found");
    assert!(
        f.service
            .list_for_study(&f.user.id, 1)
            .await
            .unwrap()
            .is_empty()
    );
    let after = f.artifacts.get_usage(1).await.unwrap();
    assert!(after.used_artifacts < before.used_artifacts);
    assert!(after.used_bytes < before.used_bytes);
    let report = f
        .artifacts
        .collect_unreferenced()
        .await
        .expect("删除整次联仿运行后 GC 不得被审计 artifact 外键阻塞");
    assert_eq!(report.removed_artifacts, done.datasets.len());
    assert_eq!(report.failed_blobs, 0);
    assert_eq!(object_files(&f.root.path().join("objects")), 0);
    use zjudss::db::schema::cosim_result_datasets as audit;
    let rows = audit::table
        .filter(audit::run_id.eq(run.id))
        .load::<zjudss::db::models::CosimResultDatasetRecord>(&mut f.pool.get().unwrap())
        .unwrap();
    assert_eq!(rows.len(), done.datasets.len());
    for row in rows {
        let original = done
            .datasets
            .iter()
            .find(|dataset| dataset.name == row.dataset)
            .unwrap();
        assert_eq!(row.sha256, original.sha256);
        assert_eq!(
            row.result_dataset_id,
            original.dataset_id.as_ref().map(|id| id.parse().unwrap())
        );
        assert_eq!(row.artifact_id, None);
        assert!(row.deleted_at_ms.is_some());
    }
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn deleting_cosim_results_preserves_shared_blobs_until_remaining_session_is_deleted() {
    let f = fixture("snap");
    let first = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "shared-first".into(),
            },
        )
        .await
        .unwrap();
    let first = finish(&f, first.id).await;
    assert_eq!(first.status, "succeeded", "{:?}", first.error);
    let second = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "shared-second".into(),
            },
        )
        .await
        .unwrap();
    let second = finish(&f, second.id).await;
    assert_eq!(second.status, "succeeded", "{:?}", second.error);
    let before = f.artifacts.get_usage(1).await.unwrap();
    assert_eq!(before.used_artifacts, 4, "两个运行按内容共享四个 blob");
    let datasets = DatasetService::new(
        ResultRepo::new(f.pool.clone()),
        f.artifacts.clone(),
        MessageRepo::new(f.pool.clone()),
        EventBus::new(),
    );
    let bus = first
        .datasets
        .iter()
        .find(|dataset| dataset.name == "bus_voltage")
        .unwrap();
    datasets
        .delete(&f.user, bus.dataset_id.as_ref().unwrap().parse().unwrap())
        .await
        .unwrap();
    let preview = f
        .service
        .preview_deletion(&f.user.id, first.id)
        .await
        .unwrap();
    assert_eq!(preview.impact.result_count, 3);
    f.service
        .delete(&f.user.id, first.id, &preview.impact_token)
        .await
        .unwrap();
    let report = f.artifacts.collect_unreferenced().await.unwrap();
    assert_eq!(report.removed_artifacts, 0);
    let after = f.artifacts.get_usage(1).await.unwrap();
    assert_eq!(after.used_artifacts, before.used_artifacts);
    assert_eq!(after.used_bytes, before.used_bytes);
    for dataset in &second.datasets {
        let path = f
            .service
            .dataset_path(&f.user.id, second.id, &dataset.name)
            .await
            .unwrap();
        assert_eq!(ParquetInspector::metadata(&path).unwrap().row_count, 2);
    }

    let sessions = SessionRepo::new(f.pool.clone());
    let impact = sessions
        .preview_deletion(&f.user.id, 1, "e".repeat(64), 100, 20)
        .await
        .unwrap();
    assert_eq!(impact.run_count, 1, "已删除运行不应再次释放引用");
    assert_eq!(impact.result_count, 4);
    sessions.delete(&f.user.id, 1).await.unwrap();
    let report = f.artifacts.collect_unreferenced().await.unwrap();
    assert_eq!(report.removed_artifacts, 4);
    assert_eq!(report.failed_blobs, 0);
    let usage = f.artifacts.get_usage(1).await.unwrap();
    assert_eq!(usage.used_artifacts, 0);
    assert_eq!(usage.used_bytes, 0);
    assert_eq!(object_files(&f.root.path().join("objects")), 0);
    assert_eq!(
        f.artifacts
            .collect_unreferenced()
            .await
            .unwrap()
            .removed_artifacts,
        0
    );
}

#[tokio::test]
async fn cancelled_publication_rolls_back_artifacts_and_datasets() {
    let f = fixture("snap");
    let gate = zjudss::testing::RunControlGate::result_publication(f.root.path(), 1);
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "publish-cancel".into(),
            },
        )
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), gate.wait_until_entered())
        .await
        .expect("必须能控制真实结果发布事务之前的取消窗口");
    f.service.cancel(&f.user.id, run.id).await.unwrap();
    gate.release();
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        gate.wait_until_finished(),
    )
    .await
    .unwrap();
    let done = finish(&f, run.id).await;
    assert_eq!(done.status, "cancelled");
    assert!(done.datasets.is_empty());
    assert_eq!(f.artifacts.get_usage(1).await.unwrap().used_artifacts, 0);
    assert!(object_files(&f.root.path().join("objects")) == 0);
}

#[tokio::test]
async fn pre_migration_successful_result_is_validated_and_adopted_into_cas() {
    let f = fixture("snap");
    let run = f
        .service
        .start(
            &f.user,
            1,
            StartCosimRunRequest {
                client_run_id: "legacy".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(finish(&f, run.id).await.status, "succeeded");
    let repo = CosimRunRepo::new(f.pool.clone());
    let stored = repo.find(&f.user.id, run.id).await.unwrap();
    let dataset = stored
        .datasets
        .iter()
        .find(|dataset| dataset.dataset == "bus_voltage")
        .unwrap();
    let original = f
        .service
        .dataset_path(&f.user.id, run.id, "bus_voltage")
        .await
        .unwrap();
    let bytes = std::fs::read(original).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while Path::new(&stored.run.work_dir).exists() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    std::fs::create_dir_all(&stored.run.result_dir).unwrap();
    std::fs::write(
        Path::new(&stored.run.result_dir).join(&dataset.file_name),
        bytes,
    )
    .unwrap();
    diesel::sql_query("UPDATE cosim_result_datasets SET artifact_id=NULL WHERE id=?1")
        .bind::<diesel::sql_types::Integer, _>(dataset.id)
        .execute(&mut f.pool.get().unwrap())
        .unwrap();
    f.artifacts
        .release(1, dataset.artifact_id.unwrap())
        .await
        .unwrap();
    let before = f.artifacts.get_usage(1).await.unwrap();
    let imported = f
        .service
        .dataset_path(&f.user.id, run.id, "bus_voltage")
        .await
        .expect("升级前已成功结果必须可读并计量导入CAS");
    assert!(imported.starts_with(f.root.path().join("objects")));
    assert_eq!(
        std::fs::read(imported).unwrap().len() as i64,
        dataset.size_bytes
    );
    assert_eq!(
        f.artifacts.get_usage(1).await.unwrap().used_artifacts,
        before.used_artifacts + 1
    );
    assert_eq!(
        repo.find(&f.user.id, run.id).await.unwrap().run.status,
        "succeeded"
    );
}

fn object_files(path: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .map(|entry| {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                object_files(&entry.path())
            } else {
                1
            }
        })
        .sum()
}

// 使用真正没有 artifact/result_dataset 字段的旧 schema，避免把 V5 新运行误当作迁移数据。
fn legacy_success_fixture() -> (Fixture, PathBuf) {
    use diesel_migrations::MigrationHarness;
    use sha2::{Digest, Sha256};
    let f = fixture("snap");
    let work = f.root.path().join("cosim-runs/1-r1-1700000000-42");
    let result = work.join("result");
    std::fs::create_dir_all(&result).unwrap();
    let path = result.join("bus_voltage.parquet");
    let batch = RecordBatch::try_from_iter(vec![(
        "voltage",
        Arc::new(arrow_array::Float64Array::from(vec![1.0, 2.0])) as arrow_array::ArrayRef,
    )])
    .unwrap();
    let properties = parquet::file::properties::WriterProperties::builder()
        .set_compression(parquet::basic::Compression::SNAPPY)
        .build();
    let mut writer = parquet::arrow::ArrowWriter::try_new(
        std::fs::File::create(&path).unwrap(),
        batch.schema(),
        Some(properties),
    )
    .unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let metadata = ParquetInspector::metadata(&path).unwrap();
    let (schema, schema_hash) = zjudss::application::datasets::schema_json_and_hash(&metadata);
    let sha = hex::encode(Sha256::digest(std::fs::read(&path).unwrap()));
    let mut connection = f.pool.get().unwrap();
    while connection
        .applied_migrations()
        .unwrap()
        .iter()
        .any(|version| version.to_string().as_str() > "00000000000003")
    {
        connection
            .revert_last_migration(zjudss::db::MIGRATIONS)
            .unwrap();
    }
    diesel::sql_query("INSERT INTO cosim_runs(id,session_id,study_id,study_revision,client_run_id,status,stage,helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,created_at_ms,finished_at_ms) VALUES(1,1,1,1,'old-success','succeeded','succeeded','snap',?1,?2,?3,?4,1,2)")
        .bind::<diesel::sql_types::Text,_>("a".repeat(64))
        .bind::<diesel::sql_types::Text,_>(work.to_str().unwrap())
        .bind::<diesel::sql_types::Text,_>(result.to_str().unwrap())
        .bind::<diesel::sql_types::Text,_>(work.join("report").to_str().unwrap())
        .execute(&mut connection).unwrap();
    diesel::sql_query("INSERT INTO cosim_result_datasets(id,run_id,dataset,file_name,schema_json,schema_hash,row_count,size_bytes,sha256,created_at_ms) VALUES(1,1,'bus_voltage','bus_voltage.parquet',?1,?2,2,?3,?4,2)")
        .bind::<diesel::sql_types::Text,_>(schema)
        .bind::<diesel::sql_types::Text,_>(schema_hash)
        .bind::<diesel::sql_types::BigInt,_>(metadata.size_bytes as i64)
        .bind::<diesel::sql_types::Text,_>(sha)
        .execute(&mut connection).unwrap();
    connection
        .run_pending_migrations(zjudss::db::MIGRATIONS)
        .unwrap();
    drop(connection);
    (f, path)
}

#[tokio::test]
async fn pre_cas_schema_success_adopts_a_unified_dataset_without_duplicate_refs() {
    let (f, old_path) = legacy_success_fixture();
    let bytes = std::fs::read(&old_path).unwrap();
    assert!(
        f.service.get(&f.user.id, 1).await.unwrap().datasets[0]
            .dataset_id
            .is_none()
    );
    let path = f
        .service
        .dataset_path(&f.user.id, 1, "bus_voltage")
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let view = f.service.get(&f.user.id, 1).await.unwrap();
    let dataset_id = view.datasets[0]
        .dataset_id
        .as_ref()
        .expect("真正旧 schema 迁入后也必须有统一 datasetId")
        .parse()
        .unwrap();
    let datasets = DatasetService::new(
        ResultRepo::new(f.pool.clone()),
        f.artifacts.clone(),
        MessageRepo::new(f.pool.clone()),
        EventBus::new(),
    );
    assert_eq!(
        datasets
            .page(&f.user, dataset_id, Some(10), None, &[])
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
    assert_eq!(f.artifacts.get_usage(1).await.unwrap().used_artifacts, 1);
    assert_eq!(
        f.service
            .dataset_path(&f.user.id, 1, "bus_voltage")
            .await
            .unwrap(),
        path
    );
    assert_eq!(f.artifacts.get_usage(1).await.unwrap().used_artifacts, 1);
    datasets.delete(&f.user, dataset_id).await.unwrap();
    assert!(
        !path.exists(),
        "审计桥接不得额外 retain，否则单结果删除不能回收 blob"
    );
    assert!(old_path.exists(), "迁入不得提前删除旧目录");
    let preview = f.service.preview_deletion(&f.user.id, 1).await.unwrap();
    f.service
        .delete(&f.user.id, 1, &preview.impact_token)
        .await
        .unwrap();
    assert!(!old_path.exists());
    SessionRepo::new(f.pool.clone())
        .delete(&f.user.id, 1)
        .await
        .unwrap();
    assert_eq!(f.artifacts.get_usage(1).await.unwrap().used_artifacts, 0);
}

fn insert_shared_legacy_run(f: &Fixture, status: &str) {
    diesel::sql_query("INSERT INTO cosim_runs(id,session_id,study_id,study_revision,client_run_id,status,stage,helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,created_at_ms) SELECT 2,session_id,study_id,study_revision,'old-collision',?1,?1,helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,3 FROM cosim_runs WHERE id=1")
        .bind::<diesel::sql_types::Text,_>(status)
        .execute(&mut f.pool.get().unwrap()).unwrap();
}

#[tokio::test]
async fn restart_preserves_successful_result_shared_with_interrupted_legacy_run() {
    let (f, old_path) = legacy_success_fixture();
    insert_shared_legacy_run(&f, "queued");
    zjudss::db::recover_interrupted_runs(&mut f.pool.get().unwrap(), 10).unwrap();
    assert!(
        old_path.exists(),
        "恢复同目录旧 queued 运行不得删除成功结果"
    );
    assert_eq!(f.service.get(&f.user.id, 2).await.unwrap().status, "failed");
    assert_eq!(
        f.service
            .dataset_page(&f.user.id, 1, "bus_voltage", 0, 10)
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
}

#[tokio::test]
async fn deleting_failed_legacy_run_preserves_shared_success_until_last_owner_deleted() {
    let (f, old_path) = legacy_success_fixture();
    insert_shared_legacy_run(&f, "failed");
    let preview = f.service.preview_deletion(&f.user.id, 2).await.unwrap();
    f.service
        .delete(&f.user.id, 2, &preview.impact_token)
        .await
        .unwrap();
    assert!(
        old_path.exists(),
        "删除失败旧运行不得删除另一成功运行的共享目录"
    );
    assert_eq!(
        f.service
            .dataset_page(&f.user.id, 1, "bus_voltage", 0, 10)
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
    let preview = f.service.preview_deletion(&f.user.id, 1).await.unwrap();
    f.service
        .delete(&f.user.id, 1, &preview.impact_token)
        .await
        .unwrap();
    assert!(!old_path.exists(), "最后一个目录持有者删除后应回收旧文件");
    f.artifacts.collect_unreferenced().await.unwrap();
    assert_eq!(f.artifacts.get_usage(1).await.unwrap().used_artifacts, 0);
}

#[tokio::test]
async fn upgrade_bridges_previously_adopted_legacy_result_without_another_retain() {
    use diesel_migrations::MigrationHarness;
    let (f, old_path) = legacy_success_fixture();
    {
        let mut connection = f.pool.get().unwrap();
        while connection
            .applied_migrations()
            .unwrap()
            .iter()
            .any(|version| version.to_string().as_str() > "00000000000010")
        {
            connection
                .revert_last_migration(zjudss::db::MIGRATIONS)
                .unwrap();
        }
    }
    let staged = f
        .artifacts
        .store()
        .stage(std::fs::File::open(&old_path).unwrap(), Default::default())
        .unwrap();
    let artifact = f
        .artifacts
        .commit(
            1,
            staged,
            zjudss::application::ArtifactMetadata {
                format: "parquet".into(),
                media_type: Some("application/vnd.apache.parquet".into()),
            },
        )
        .await
        .unwrap();
    diesel::sql_query("UPDATE cosim_result_datasets SET artifact_id=?1 WHERE id=1")
        .bind::<diesel::sql_types::Integer, _>(artifact.id)
        .execute(&mut f.pool.get().unwrap())
        .unwrap();
    zjudss::db::run_migrations(&mut f.pool.get().unwrap()).unwrap();
    let view = f.service.get(&f.user.id, 1).await.unwrap();
    let dataset_id = view.datasets[0]
        .dataset_id
        .as_ref()
        .expect("已被旧代码收养的结果也必须在升级时补齐 datasetId")
        .parse()
        .unwrap();
    let datasets = DatasetService::new(
        ResultRepo::new(f.pool.clone()),
        f.artifacts.clone(),
        MessageRepo::new(f.pool.clone()),
        EventBus::new(),
    );
    assert_eq!(
        datasets
            .page(&f.user, dataset_id, Some(10), None, &[])
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
    assert_eq!(f.artifacts.get_usage(1).await.unwrap().used_artifacts, 1);
    let path = f
        .service
        .dataset_path(&f.user.id, 1, "bus_voltage")
        .await
        .unwrap();
    datasets.delete(&f.user, dataset_id).await.unwrap();
    assert!(!path.exists(), "数据修复迁移不能增加第二份 artifact 引用");
    assert_eq!(f.artifacts.get_usage(1).await.unwrap().used_artifacts, 0);
}

fn share_legacy_directory_with_another_user(f: &Fixture) {
    f.pool.get().unwrap().batch_execute("INSERT INTO storage_scopes(id,kind,scope_key,created_at_ms) VALUES(2,'user','u2',1); INSERT INTO users(id,name,password_hash,storage_scope_id,created_at_ms) VALUES('u2','Two','x',2,1); INSERT INTO sessions(id,title,created_at_ms,updated_at_ms,user_id) VALUES(2,'其他会话',1,1,'u2'); INSERT INTO cosim_studies(id,session_id,template_case_id,helics_snapshot_id,status,revision,intent_json,config_json,created_at_ms,updated_at_ms) VALUES(2,2,'case','snap','confirmed',1,'{}','{}',1,1); INSERT INTO cosim_runs(id,session_id,study_id,study_revision,client_run_id,status,stage,helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,created_at_ms) SELECT 2,2,2,study_revision,'other-user','succeeded','succeeded',helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,3 FROM cosim_runs WHERE id=1; INSERT INTO cosim_result_datasets(run_id,dataset,file_name,schema_json,schema_hash,row_count,size_bytes,sha256,created_at_ms) SELECT 2,dataset,file_name,schema_json,schema_hash,row_count,size_bytes,sha256,created_at_ms FROM cosim_result_datasets WHERE run_id=1;").unwrap();
}

#[tokio::test]
async fn session_deletion_preserves_legacy_directory_owned_by_another_user() {
    let (f, old_path) = legacy_success_fixture();
    share_legacy_directory_with_another_user(&f);
    let sessions = SessionRepo::new(f.pool.clone());
    sessions.delete(&f.user.id, 1).await.unwrap();
    assert!(
        old_path.exists(),
        "会话删除必须保护其他用户仍持有的历史目录"
    );
    assert_eq!(
        f.service
            .dataset_page(&UserId("u2".into()), 2, "bus_voltage", 0, 10)
            .await
            .unwrap()
            .rows
            .len(),
        2
    );
    sessions.delete(&UserId("u2".into()), 2).await.unwrap();
    assert!(!old_path.exists());
    f.artifacts.collect_unreferenced().await.unwrap();
    assert_eq!(f.artifacts.get_usage(2).await.unwrap().used_artifacts, 0);
}

// Both deletions reach BEGIN before either obtains SQLite's write lock. A holder
// check before that lock would make both callers leave the shared directory.
#[tokio::test]
async fn concurrent_session_deletions_reclaim_the_last_shared_legacy_directory() {
    use diesel::{Connection, connection::InstrumentationEvent};
    use std::sync::Condvar;
    use std::time::Duration;

    let (f, old_path) = legacy_success_fixture();
    share_legacy_directory_with_another_user(&f);
    let gate = Arc::new((Mutex::new(0usize), Condvar::new()));
    let mut connections = Vec::new();
    for _ in 0..8 {
        let mut connection = f.pool.get().unwrap();
        let gate = gate.clone();
        let mut first_transaction = true;
        connection.set_instrumentation(move |event: InstrumentationEvent<'_>| {
            if matches!(event, InstrumentationEvent::BeginTransaction { depth, .. } if depth.get() == 1)
                && first_transaction
            {
                first_transaction = false;
                let (mutex, ready) = &*gate;
                let mut arrived = mutex.lock().unwrap();
                *arrived += 1;
                ready.notify_all();
                let (arrived, _) = ready
                    .wait_timeout_while(arrived, Duration::from_secs(5), |count| *count < 2)
                    .unwrap();
                assert_eq!(*arrived, 2, "both deletions must reach the write lock");
            }
        });
        connections.push(connection);
    }
    drop(connections);

    let sessions = SessionRepo::new(f.pool.clone());
    let other = UserId("u2".into());
    let (first, second) = tokio::join!(sessions.delete(&f.user.id, 1), sessions.delete(&other, 2));
    first.unwrap();
    second.unwrap();
    assert!(
        !old_path.exists(),
        "最后持有者并发删除后必须回收共享历史目录"
    );
}
