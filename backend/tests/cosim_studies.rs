//! Z5：多网络 HELICS 研究配置的 revision、确认与隔离回归。

use std::path::PathBuf;
use std::sync::Arc;

use diesel::connection::SimpleConnection;
use serde_json::json;
use zjudss::application::{
    ConfirmCosimStudyRequest, CosimStudyService, CreateCosimStudyRequest, UpdateCosimStudyRequest,
};
use zjudss::auth::UserId;
use zjudss::db::repositories::{CosimStudyRepo, DataResourceRepo, VersionRepo};
use zjudss::engine_resources::{HelicsCase, HelicsPccDefault, HelicsResourceSnapshot};

fn snapshot() -> Arc<HelicsResourceSnapshot> {
    Arc::new(HelicsResourceSnapshot {
        id: "snap-1".into(),
        root: PathBuf::from("/tmp/helics"),
        docs_root: PathBuf::from("/tmp/helics/docs"),
        catalog_sha256: "0".repeat(64),
        docs_manifest_sha256: "1".repeat(64),
        engine_kind: "psa_helics".into(),
        engine_contract: "psa-helics-parquet-v1".into(),
        cases: vec![HelicsCase {
            case_id: "ieee34_one_microgrid".into(),
            study: "qsts".into(),
            manifest_sha256: "2".repeat(64),
            required_capabilities: vec!["qsts".into(), "native_helics".into(), "parquet".into()],
            platforms: vec!["linux-x86_64".into()],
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
            root: PathBuf::from("/tmp/helics/ieee34_one_microgrid"),
        }],
        sections: Vec::new(),
    })
}

async fn setup() -> (tempfile::TempDir, CosimStudyService) {
    let root = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", root.path().join("cosim.db").display());
    let pool = zjudss::db::establish_pool(&url).unwrap();
    zjudss::db::run_migrations(&mut pool.get().unwrap()).unwrap();
    pool.get()
        .unwrap()
        .batch_execute(
            r#"
            INSERT INTO storage_scopes(id,kind,scope_key,used_artifacts,used_bytes,created_at_ms,updated_at_ms)
              VALUES(1,'user','u1',0,0,1,1),(2,'user','u2',0,0,1,1);
            INSERT INTO users(id,name,password_hash,storage_scope_id,created_at_ms)
              VALUES('u1','One','x',1,1),('u2','Two','x',2,1);
            INSERT INTO sessions(id,title,created_at_ms,updated_at_ms,user_id,title_source)
              VALUES(1,'one',1,1,'u1','default');
            "#,
        )
        .unwrap();
    let service = CosimStudyService::new(
        CosimStudyRepo::new(pool.clone()),
        VersionRepo::new(pool.clone()),
        DataResourceRepo::new(pool),
        snapshot(),
    );
    (root, service)
}

#[tokio::test]
async fn create_update_confirm_and_isolation() {
    let (_root, service) = setup().await;
    let user = UserId("u1".into());
    let created = service
        .create(
            &user,
            CreateCosimStudyRequest {
                session_id: 1,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: json!({"text":"IEEE34 接一个微电网"}),
            },
        )
        .await
        .expect("create");
    assert_eq!(created.status, "draft");
    assert_eq!(created.revision, 1);
    assert_eq!(created.config.federates.len(), 2);
    assert_eq!(created.config.pccs.len(), 1);
    assert_eq!(created.config.result_selection.len(), 7);
    assert!(
        created
            .config
            .federates
            .iter()
            .all(|f| f.model_version_id.is_none())
    );

    let updated = service
        .update(
            &user,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 1,
                config: created.config.clone(),
            },
        )
        .await
        .expect("update");
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.status, "draft");

    let stale = service
        .update(
            &user,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 1,
                config: created.config.clone(),
            },
        )
        .await
        .expect_err("过期 revision 必须失败");
    assert_eq!(stale.code(), "cosim_revision_stale");

    let confirm = service
        .confirm(
            &user,
            created.id,
            ConfirmCosimStudyRequest {
                expected_revision: 2,
            }
            .expected_revision,
        )
        .await
        .expect_err("未绑定模型版本不能确认");
    assert_eq!(confirm.code(), "cosim_study_invalid");

    let foreign = service
        .get(&UserId("u2".into()), created.id)
        .await
        .expect_err("跨用户必须 404");
    assert_eq!(foreign.code(), "not_found");

    let mut invalid = updated.config.clone();
    invalid.federates[0].role = "microgrid".into();
    let error = service
        .update(
            &user,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 2,
                config: invalid,
            },
        )
        .await
        .expect_err("角色错误必须失败");
    assert_eq!(error.code(), "cosim_study_invalid");

    let mut missing_result = updated.config.clone();
    missing_result.result_selection = vec!["event".into()];
    let error = service
        .update(
            &user,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 2,
                config: missing_result,
            },
        )
        .await
        .expect_err("缺少必需结果必须失败");
    assert_eq!(error.code(), "cosim_study_invalid");

    service.cancel(&user, created.id, 2).await.expect("cancel");
    let cancelled = service.get(&user, created.id).await.expect("get");
    assert_eq!(cancelled.status, "cancelled");
    assert_eq!(cancelled.revision, 2);
}

#[tokio::test]
async fn template_missing_and_pcc_errors_fail() {
    let (_root, service) = setup().await;
    let user = UserId("u1".into());
    let error = service
        .create(
            &user,
            CreateCosimStudyRequest {
                session_id: 1,
                template_case_id: "missing".into(),
                intent: json!({}),
            },
        )
        .await
        .expect_err("模板缺失必须失败");
    assert_eq!(error.code(), "cosim_template_missing");

    let created = service
        .create(
            &user,
            CreateCosimStudyRequest {
                session_id: 1,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: json!({}),
            },
        )
        .await
        .expect("create");
    let mut config = created.config.clone();
    config.pccs[0].distribution_bus.clear();
    let error = service
        .update(
            &user,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 1,
                config,
            },
        )
        .await
        .expect_err("空母线必须失败");
    assert_eq!(error.code(), "cosim_study_invalid");
}
