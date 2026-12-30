#![cfg(feature = "release-test")]
//! Z6：确认配置→模型表组合→真实 HELICS 联邦→结果 dataset 的端到端回归。
//!
//! 需要 `PSA_HELICS_BIN` 与 `SPARROWZZ_DIR`；使用已发布 one-MG partition 表作为
//! 两个网络的模型版本，验证私有 case 组合、运行、结果发布和分页读取。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use diesel::RunQueryDsl;
use zjudss::adapters::AdapterError;
use zjudss::adapters::helics::{
    CosimComposeSpec, CosimComposed, CosimEngine, CosimProjectSpec, CosimProjected, CosimRunOutput,
    CosimRunSpec, CosimValidateSpec, HelicsProcessEngine,
};
use zjudss::application::{
    ConfirmCosimStudyRequest, CosimExecutionDependencies, CosimExecutionService, CosimStudyService,
    CreateCosimStudyRequest, StartCosimRunRequest, UpdateCosimStudyRequest,
};
use zjudss::db::repositories::{CosimRunRepo, CosimStudyRepo, DataResourceRepo, VersionRepo};
use zjudss::engine_resources::HelicsResourceSnapshot;

mod common;

/// 在真实 engine 清理私有工作树前捕获 compose 输出，供测试检查组合案例。
struct CapturingEngine {
    inner: HelicsProcessEngine,
    capture: PathBuf,
}

#[async_trait]
impl CosimEngine for CapturingEngine {
    fn capabilities(&self) -> &zjudss::adapters::helics::HelicsCapabilities {
        self.inner.capabilities()
    }

    fn binary_sha256(&self) -> &str {
        self.inner.binary_sha256()
    }

    async fn project(&self, spec: CosimProjectSpec) -> Result<CosimProjected, AdapterError> {
        self.inner.project(spec).await
    }

    async fn validate(
        &self,
        spec: CosimValidateSpec,
    ) -> Result<zjudss::adapters::InspectOutcome, AdapterError> {
        self.inner.validate(spec).await
    }

    async fn compose(&self, spec: CosimComposeSpec) -> Result<CosimComposed, AdapterError> {
        let input_tree = spec.input_tree.clone();
        let composed = self.inner.compose(spec).await.inspect_err(|error| {
            eprintln!("HELICS_COMPOSE_ERROR: {error}");
        })?;
        copy_tree(&input_tree.join(&composed.case_relative), &self.capture);
        Ok(composed)
    }

    async fn run(&self, spec: CosimRunSpec) -> Result<CosimRunOutput, AdapterError> {
        self.inner.run(spec).await.inspect_err(|error| {
            eprintln!("HELICS_RUN_ERROR: {error}");
        })
    }

    async fn replay(&self, report_dir: &Path) -> Result<serde_json::Value, AdapterError> {
        self.inner.replay(report_dir).await
    }
}

fn copy_tree(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let destination = target.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &destination);
        } else {
            std::fs::copy(path, destination).unwrap();
        }
    }
}

fn required_path(name: &str) -> PathBuf {
    let value = std::env::var_os(name).unwrap_or_else(|| panic!("release_helics_missing:{name}"));
    PathBuf::from(value).canonicalize().unwrap()
}

fn published_case(sparrowzz: &Path) -> PathBuf {
    sparrowzz.join("dss/helics/ieee34_one_microgrid")
}

async fn publish_parquet(
    app: &common::TestApp,
    user: &zjudss::auth::CurrentUser,
    bytes: Vec<u8>,
) -> zjudss::application::ArtifactRef {
    let staged = app
        .state
        .artifact_service
        .store()
        .stage(
            std::io::Cursor::new(bytes),
            zjudss::storage::StageLimits::default(),
        )
        .unwrap();
    app.state
        .artifact_service
        .commit(
            user.storage_scope_id,
            staged,
            zjudss::application::ArtifactMetadata {
                format: "parquet".into(),
                media_type: None,
            },
        )
        .await
        .unwrap()
}

async fn seed_network_version(
    app: &common::TestApp,
    user: &zjudss::auth::CurrentUser,
    session: i32,
    version_id: i32,
    partition: &Path,
    uppercase_bus_ids: bool,
) {
    diesel::sql_query("INSERT INTO workspaces(id,session_id,created_at_ms,updated_at_ms) VALUES(?1,?2,1,1) ON CONFLICT(session_id) DO NOTHING")
        .bind::<diesel::sql_types::Integer, _>(version_id - 100)
        .bind::<diesel::sql_types::Integer, _>(session)
        .execute(&mut app.pool.get().unwrap())
        .unwrap();
    #[derive(diesel::QueryableByName)]
    struct WorkspaceId {
        #[diesel(sql_type = diesel::sql_types::Integer)]
        id: i32,
    }
    let workspace = diesel::sql_query("SELECT id FROM workspaces WHERE session_id=?1")
        .bind::<diesel::sql_types::Integer, _>(session)
        .get_result::<WorkspaceId>(&mut app.pool.get().unwrap())
        .unwrap()
        .id;
    diesel::sql_query("INSERT INTO model_versions(id,workspace_id,description,content_hash,source_summary_json,engine_contract_version,created_at_ms) VALUES(?1,?2,'network fixture',?3,'{}','v1',1)")
        .bind::<diesel::sql_types::Integer, _>(version_id)
        .bind::<diesel::sql_types::Integer, _>(workspace)
        .bind::<diesel::sql_types::Text, _>(format!("{version_id:064}"))
        .execute(&mut app.pool.get().unwrap())
        .unwrap();
    for entry in std::fs::read_dir(partition).unwrap() {
        let entry = entry.unwrap();
        let table = entry
            .path()
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let bytes = if uppercase_bus_ids && table == "bus" {
            uppercase_bus_parquet(&entry.path())
        } else {
            std::fs::read(entry.path()).unwrap()
        };
        let artifact = publish_parquet(app, user, bytes).await;
        diesel::sql_query("INSERT INTO model_dataframes(version_id,table_name,artifact_id,schema_json,row_count,content_hash,created_at_ms) VALUES(?1,?2,?3,'[]',1,?4,1)")
            .bind::<diesel::sql_types::Integer, _>(version_id)
            .bind::<diesel::sql_types::Text, _>(table)
            .bind::<diesel::sql_types::Integer, _>(artifact.id)
            .bind::<diesel::sql_types::Text, _>(&artifact.sha256)
            .execute(&mut app.pool.get().unwrap())
            .unwrap();
    }
}

#[tokio::test]
async fn confirmed_models_compose_run_and_publish_results() {
    run_confirmed_models_workflow(false).await;
}

#[tokio::test]
async fn uppercase_model_bus_ids_compose_run_and_publish_results() {
    run_confirmed_models_workflow(true).await;
}

async fn run_confirmed_models_workflow(uppercase_bus_ids: bool) {
    let binary = required_path("PSA_HELICS_BIN");
    let sparrowzz = required_path("SPARROWZZ_DIR");
    let case_root = published_case(&sparrowzz);
    let app = common::TestApp::spawn().await;
    let user = common::test_user("alice");
    let session = app
        .state
        .session_repo
        .create(&user.id, "HELICS workflow", 1)
        .await
        .unwrap()
        .id;
    let capture = tempfile::tempdir().unwrap();
    let composed_capture = capture.path().join("composed");
    let engine = Arc::new(CapturingEngine {
        inner: HelicsProcessEngine::from_bin(binary.clone(), &sparrowzz).unwrap(),
        capture: composed_capture.clone(),
    });
    let mut loaded = HelicsResourceSnapshot::load(&sparrowzz, engine.capabilities()).unwrap();
    loaded.publish(&app.state.data_dir).unwrap();
    let snapshot = Arc::new(loaded);
    let study_service = CosimStudyService::new(
        CosimStudyRepo::new(app.pool.clone()),
        VersionRepo::new(app.pool.clone()),
        DataResourceRepo::new(app.pool.clone()),
        snapshot.clone(),
        app.state.artifact_service.clone(),
    );
    let execution = CosimExecutionService::new(CosimExecutionDependencies {
        runs: CosimRunRepo::new(app.pool.clone()),
        studies: CosimStudyRepo::new(app.pool.clone()),
        versions: VersionRepo::new(app.pool.clone()),
        resources: DataResourceRepo::new(app.pool.clone()),
        artifacts: app.state.artifact_service.clone(),
        engine,
        snapshot: snapshot.clone(),
        data_dir: app.state.data_dir.clone(),
        scheduler: app.state.scheduler.clone(),
        session_cancellations: app.state.session_cancellations.clone(),
    });
    let one_mg = case_root.join("assets/variants/one_mg/partition");
    seed_network_version(
        &app,
        &user,
        session,
        201,
        &one_mg.join("dn"),
        uppercase_bus_ids,
    )
    .await;
    seed_network_version(
        &app,
        &user,
        session,
        202,
        &one_mg.join("mg1"),
        uppercase_bus_ids,
    )
    .await;

    let created = study_service
        .create(
            &user.id,
            CreateCosimStudyRequest {
                session_id: session,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: serde_json::json!({"text":"真实联合仿真"}),
            },
        )
        .await
        .unwrap();
    let mut config = created.config.clone();
    for (federate, version) in config.federates.iter_mut().zip([201, 202]) {
        federate.model_version_id = Some(version);
    }
    config.pccs[0].distribution_bus = "dn/834".into();
    config.pccs[0].microgrid_bus = "mg1/650".into();
    config.pccs[0].zb_r = 0.2;
    config.pccs[0].zb_x = 0.6;
    config.result_selection.retain(|name| name != "event");
    let curve = seed_microgrid_curve(&app, &user, session).await;
    config
        .data_bindings
        .push(zjudss::application::CosimDataBinding {
            input_name: "scenario.microgrid_load_multiplier".into(),
            resource_id: "mg1-curve".into(),
            content_hash: Some(curve.sha256),
        });
    let ready = study_service
        .update(
            &user.id,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: created.revision,
                config,
            },
        )
        .await
        .unwrap();
    assert_eq!(ready.status, "ready_to_confirm");
    let confirmed = study_service
        .confirm(
            &user.id,
            ready.id,
            ConfirmCosimStudyRequest {
                expected_revision: ready.revision,
            }
            .expected_revision,
        )
        .await
        .unwrap();
    assert_eq!(confirmed.status, "confirmed");

    let run = execution
        .start(
            &user,
            confirmed.id,
            StartCosimRunRequest {
                client_run_id: "client-1".into(),
            },
        )
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut current = run;
    while !matches!(
        current.status.as_str(),
        "succeeded" | "failed" | "cancelled"
    ) {
        assert!(
            Instant::now() < deadline,
            "联合仿真未在期限内完成：{current:?}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
        current = execution.get(&user.id, current.id).await.unwrap();
    }
    assert_eq!(current.status, "succeeded", "{current:?}");
    assert!(current.started_at_ms.is_some());
    assert_eq!(current.datasets.len(), 4);
    let private = composed_capture.join("assets");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(private.join("manifest.json")).unwrap()).unwrap();
    let grids = manifest["scenario"]["microgrids"].as_array().unwrap();
    assert_eq!(grids.len(), 1, "私有案例仅应包含已选微网");
    assert_eq!(grids[0]["pcc_bus"], "834");
    assert_eq!(grids[0]["microgrid_bus"], "650");
    assert_eq!(grids[0]["interface_zb_r"], 0.2);
    assert_eq!(grids[0]["interface_zb_x"], 0.6);
    assert_eq!(
        parquet_string_cell(
            &private.join("variants/one_mg/partition/dn/transformer.parquet"),
            "name",
            "dn/tx_mg1",
            "bus_from"
        ),
        "dn/834"
    );
    assert_eq!(
        parquet_string_cell(
            &private.join("variants/one_mg/monolithic/line.parquet"),
            "name",
            "dn/interface_mg1",
            "linecode"
        ),
        "dn/interface_zb_mg1"
    );
    let names: Vec<_> = current
        .datasets
        .iter()
        .map(|dataset| dataset.name.as_str())
        .collect();
    for expected in ["bus_voltage", "pcc_exchange", "coupling_status", "summary"] {
        assert!(names.contains(&expected), "缺少结果 {expected}: {names:?}");
    }
    assert!(!names.contains(&"event"), "未选择结果不得发布");
    let page = execution
        .dataset_page(&user.id, current.id, "bus_voltage", 0, 10)
        .await
        .unwrap();
    assert!(!page.rows.is_empty());
    assert!(page.columns.contains(&"federate_id".to_string()));
}

async fn seed_microgrid_curve(
    app: &common::TestApp,
    user: &zjudss::auth::CurrentUser,
    session: i32,
) -> zjudss::application::ArtifactRef {
    use arrow_array::{Float64Array, RecordBatch, StringArray, UInt64Array};
    use arrow_schema::{DataType, Field, Schema};
    use parquet::arrow::ArrowWriter;
    let schema = Arc::new(Schema::new(vec![
        Field::new("microgrid", DataType::Utf8, false),
        Field::new("tick", DataType::UInt64, false),
        Field::new("multiplier", DataType::Float64, false),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(vec!["mg1"; 61])),
            Arc::new(UInt64Array::from_iter_values(0..61)),
            Arc::new(Float64Array::from(vec![1.0; 61])),
        ],
    )
    .unwrap();
    let mut bytes = Vec::new();
    let properties = parquet::file::properties::WriterProperties::builder()
        .set_compression(parquet::basic::Compression::SNAPPY)
        .build();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let artifact = publish_parquet(app, user, bytes).await;
    diesel::sql_query("INSERT INTO data_resources(id,session_id,display_name,alias,normalized_alias,status,declared_schema_ref,source_kind,normalized_artifact_id,schema_json,schema_hash,row_count,lineage_json,created_at_ms,updated_at_ms) VALUES('mg1-curve',?1,'微网倍率','mg1-curve','mg1-curve','live','psa-helics.input.microgrid_load_multiplier/1','upload',?2,'[]',?3,61,'{}',1,1)")
        .bind::<diesel::sql_types::Integer, _>(session).bind::<diesel::sql_types::Integer, _>(artifact.id)
        .bind::<diesel::sql_types::Text, _>("b".repeat(64)).execute(&mut app.pool.get().unwrap()).unwrap();
    artifact
}

fn parquet_string_cell(path: &Path, key: &str, identity: &str, column: &str) -> String {
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
    let reader = ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(path).unwrap())
        .unwrap()
        .build()
        .unwrap();
    for batch in reader {
        let batch = batch.unwrap();
        let keys = batch.column_by_name(key).unwrap();
        for row in 0..batch.num_rows() {
            if arrow_string(keys.as_ref(), row) == identity {
                return arrow_string(batch.column_by_name(column).unwrap().as_ref(), row);
            }
        }
    }
    panic!("{path:?} 缺少 {identity}");
}

fn uppercase_bus_parquet(path: &Path) -> Vec<u8> {
    use arrow_array::{ArrayRef, RecordBatch, StringArray};
    use arrow_schema::{DataType, Schema};
    use parquet::arrow::{ArrowWriter, arrow_reader::ParquetRecordBatchReaderBuilder};
    let builder =
        ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(path).unwrap()).unwrap();
    let schema = builder.schema().clone();
    let id = schema.index_of("id").unwrap();
    let fields: Vec<_> = schema
        .fields()
        .iter()
        .enumerate()
        .map(|(index, field)| {
            if index == id {
                Arc::new(field.as_ref().clone().with_data_type(DataType::Utf8))
            } else {
                field.clone()
            }
        })
        .collect();
    let schema = Arc::new(Schema::new_with_metadata(fields, schema.metadata().clone()));
    let mut bytes = Vec::new();
    let properties = parquet::file::properties::WriterProperties::builder()
        .set_compression(parquet::basic::Compression::SNAPPY)
        .build();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema.clone(), Some(properties)).unwrap();
    for batch in builder.build().unwrap() {
        let batch = batch.unwrap();
        let ids: Vec<_> = (0..batch.num_rows())
            .map(|row| arrow_string(batch.column(id).as_ref(), row).to_ascii_uppercase())
            .collect();
        let mut columns = batch.columns().to_vec();
        columns[id] = Arc::new(StringArray::from(ids)) as ArrayRef;
        writer
            .write(&RecordBatch::try_new(schema.clone(), columns).unwrap())
            .unwrap();
    }
    writer.close().unwrap();
    bytes
}

fn arrow_string(array: &dyn arrow_array::Array, row: usize) -> String {
    use arrow_array::{LargeStringArray, StringArray, StringViewArray};
    if let Some(values) = array.as_any().downcast_ref::<StringArray>() {
        return values.value(row).into();
    }
    if let Some(values) = array.as_any().downcast_ref::<LargeStringArray>() {
        return values.value(row).into();
    }
    if let Some(values) = array.as_any().downcast_ref::<StringViewArray>() {
        return values.value(row).into();
    }
    panic!("预期字符串列，实际 {:?}", array.data_type());
}
