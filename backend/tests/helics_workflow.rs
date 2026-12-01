#![cfg(feature = "release-test")]
//! Z6：确认配置→模型表组合→真实 HELICS 联邦→结果 dataset 的端到端回归。
//!
//! 需要 `PSA_HELICS_BIN` 与 `SPARROWZZ_DIR`；使用已发布 one-MG partition 表作为
//! 两个网络的模型版本，验证私有 case 组合、运行、结果发布和分页读取。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use diesel::RunQueryDsl;
use zjudss::adapters::helics::HelicsProcessEngine;
use zjudss::application::{
    ConfirmCosimStudyRequest, CosimExecutionService, CosimStudyService, CreateCosimStudyRequest,
    StartCosimRunRequest, UpdateCosimStudyRequest,
};
use zjudss::db::repositories::{CosimRunRepo, CosimStudyRepo, DataResourceRepo, VersionRepo};
use zjudss::engine_resources::{HelicsCase, HelicsPccDefault, HelicsResourceSnapshot};

mod common;

fn required_path(name: &str) -> PathBuf {
    let value = std::env::var_os(name).unwrap_or_else(|| panic!("release_helics_missing:{name}"));
    PathBuf::from(value).canonicalize().unwrap()
}

fn published_case(sparrowzz: &Path) -> PathBuf {
    sparrowzz.join("dss/helics/ieee34_one_microgrid")
}

fn snapshot(case_root: &Path) -> Arc<HelicsResourceSnapshot> {
    Arc::new(HelicsResourceSnapshot {
        id: "snap-workflow".into(),
        root: case_root.parent().unwrap().to_path_buf(),
        docs_root: case_root.parent().unwrap().join("docs"),
        catalog_sha256: "0".repeat(64),
        docs_manifest_sha256: "1".repeat(64),
        engine_kind: "psa_helics".into(),
        engine_contract: "psa-helics-parquet-v1".into(),
        cases: vec![HelicsCase {
            case_id: "ieee34_one_microgrid".into(),
            study: "qsts".into(),
            manifest_sha256: "2".repeat(64),
            required_capabilities: vec!["qsts".into(), "native_helics".into(), "parquet".into()],
            platforms: vec![format!(
                "{}-{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            )],
            status: "published".into(),
            variant: Some("one_mg".into()),
            networks: vec!["dn".into(), "mg1".into()],
            microgrids: vec!["mg1".into()],
            tick_count: Some(61),
            step_s: Some(60.0),
            pcc_defaults: vec![HelicsPccDefault {
                microgrid: "mg1".into(),
                distribution_bus: "824".into(),
                microgrid_bus: "pcc_mg1".into(),
                zb_r: 0.01,
                zb_x: 0.03,
            }],
            root: case_root.to_path_buf(),
        }],
        sections: Vec::new(),
    })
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
        let artifact = publish_parquet(app, user, std::fs::read(entry.path()).unwrap()).await;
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
    let snapshot = snapshot(&case_root);
    let engine = Arc::new(HelicsProcessEngine::from_bin(binary.clone(), &sparrowzz).unwrap());
    let study_service = CosimStudyService::new(
        CosimStudyRepo::new(app.pool.clone()),
        VersionRepo::new(app.pool.clone()),
        DataResourceRepo::new(app.pool.clone()),
        snapshot.clone(),
        app.state.artifact_service.clone(),
    );
    let execution = CosimExecutionService::new(
        CosimRunRepo::new(app.pool.clone()),
        CosimStudyRepo::new(app.pool.clone()),
        VersionRepo::new(app.pool.clone()),
        DataResourceRepo::new(app.pool.clone()),
        app.state.artifact_service.clone(),
        engine,
        snapshot.clone(),
        app.state.data_dir.clone(),
    );
    let one_mg = case_root.join("assets/variants/one_mg/partition");
    seed_network_version(&app, &user, session, 201, &one_mg.join("dn")).await;
    seed_network_version(&app, &user, session, 202, &one_mg.join("mg1")).await;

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
    config.pccs[0].distribution_bus = "dn/824".into();
    config.pccs[0].microgrid_bus = "mg1/650".into();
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
    assert_eq!(current.datasets.len(), 5);
    let names: Vec<_> = current
        .datasets
        .iter()
        .map(|dataset| dataset.name.as_str())
        .collect();
    for expected in [
        "bus_voltage",
        "pcc_exchange",
        "coupling_status",
        "event",
        "summary",
    ] {
        assert!(names.contains(&expected), "缺少结果 {expected}: {names:?}");
    }
    let page = execution
        .dataset_page(&user.id, current.id, "bus_voltage", 0, 10)
        .await
        .unwrap();
    assert!(!page.rows.is_empty());
    assert!(page.columns.contains(&"federate_id".to_string()));
}
