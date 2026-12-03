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

#[cfg(feature = "e2e-test")]
mod common;

#[cfg(feature = "e2e-test")]
async fn published_fixture() -> (
    common::TestApp,
    CosimStudyService,
    zjudss::auth::CurrentUser,
    i32,
) {
    use diesel::RunQueryDsl;
    let app = common::TestApp::spawn().await;
    let user = common::test_user("alice");
    let session = app
        .state
        .session_repo
        .create(&user.id, "联合仿真", 1)
        .await
        .unwrap()
        .id;
    let service = CosimStudyService::new(
        CosimStudyRepo::new(app.pool.clone()),
        VersionRepo::new(app.pool.clone()),
        DataResourceRepo::new(app.pool.clone()),
        snapshot(),
        app.state.artifact_service.clone(),
    );
    diesel::sql_query(
        "INSERT INTO workspaces(id,session_id,created_at_ms,updated_at_ms) VALUES(101,?1,1,1)",
    )
    .bind::<diesel::sql_types::Integer, _>(session)
    .execute(&mut app.pool.get().unwrap())
    .unwrap();
    for (version, bus) in [(101, "824"), (102, "pcc_mg1")] {
        let batch = arrow_array::RecordBatch::try_from_iter(vec![(
            "id",
            Arc::new(arrow_array::StringArray::from(vec![bus])) as arrow_array::ArrayRef,
        )])
        .unwrap();
        let artifact = publish_batch(&app, &user, &batch).await;
        diesel::sql_query("INSERT INTO model_versions(id,workspace_id,description,content_hash,source_summary_json,engine_contract_version,created_at_ms) VALUES(?1,101,'fixture',?2,'{}','v1',1)")
            .bind::<diesel::sql_types::Integer,_>(version).bind::<diesel::sql_types::Text,_>(format!("{version:064}"))
            .execute(&mut app.pool.get().unwrap()).unwrap();
        for table in [
            "bus",
            "line",
            "linecode",
            "load",
            if version == 101 {
                "voltage_source"
            } else {
                "current_source"
            },
        ] {
            diesel::sql_query("INSERT INTO model_dataframes(version_id,table_name,artifact_id,schema_json,row_count,content_hash,created_at_ms) VALUES(?1,?2,?3,'[]',1,?4,1)")
                .bind::<diesel::sql_types::Integer,_>(version).bind::<diesel::sql_types::Text,_>(table)
                .bind::<diesel::sql_types::Integer,_>(artifact.id).bind::<diesel::sql_types::Text,_>(&artifact.sha256)
                .execute(&mut app.pool.get().unwrap()).unwrap();
        }
    }
    (app, service, user, session)
}

#[cfg(feature = "e2e-test")]
async fn publish_batch(
    app: &common::TestApp,
    user: &zjudss::auth::CurrentUser,
    batch: &arrow_array::RecordBatch,
) -> zjudss::application::ArtifactRef {
    let mut bytes = Vec::new();
    let mut writer = parquet::arrow::ArrowWriter::try_new(
        &mut bytes,
        batch.schema(),
        Some(
            parquet::file::properties::WriterProperties::builder()
                .set_compression(parquet::basic::Compression::SNAPPY)
                .build(),
        ),
    )
    .unwrap();
    writer.write(batch).unwrap();
    writer.close().unwrap();
    publish_parquet(app, user, bytes).await
}

#[cfg(feature = "e2e-test")]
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

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn real_data_resource_view_content_identity_and_input_closure() {
    use diesel::RunQueryDsl;
    let (app, service, user, session) = published_fixture().await;
    // 真实 project 输出：Arrow 字段 nullable=true，单位由注册表解释，文件没有 unit metadata。
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/cosim-distribution-load.json")).unwrap();
    let bytes = hex::decode(fixture["parquetHex"].as_str().unwrap()).unwrap();
    use sha2::{Digest, Sha256};
    assert_eq!(
        hex::encode(Sha256::digest(&bytes)),
        fixture["sha256"].as_str().unwrap()
    );
    let artifact = publish_parquet(&app, &user, bytes).await;
    diesel::sql_query("INSERT INTO data_resources(id,session_id,display_name,alias,normalized_alias,status,declared_schema_ref,source_kind,normalized_artifact_id,schema_json,schema_hash,row_count,lineage_json,created_at_ms,updated_at_ms) VALUES('curve',?1,'倍率','curve','curve','live','psa-helics.input.distribution_load_multiplier/1','upload',?2,'[]',?3,61,'{}',1,1)")
        .bind::<diesel::sql_types::Integer,_>(session).bind::<diesel::sql_types::Integer,_>(artifact.id)
        .bind::<diesel::sql_types::Text,_>("b".repeat(64)).execute(&mut app.pool.get().unwrap()).unwrap();
    let resource = app
        .state
        .data_resource_service
        .list(&user, session, None, 100)
        .await
        .unwrap()
        .resources
        .remove(0);
    assert_eq!(resource.content_hash, artifact.sha256);
    assert_ne!(resource.content_hash, resource.schema_hash);
    let created = service
        .create(
            &user.id,
            CreateCosimStudyRequest {
                session_id: session,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: json!({}),
            },
        )
        .await
        .unwrap();
    let mut config = created.config;
    for (federate, version) in config.federates.iter_mut().zip([101, 102]) {
        federate.model_version_id = Some(version);
    }
    config
        .data_bindings
        .push(zjudss::application::CosimDataBinding {
            input_name: "scenario.distribution_load_multiplier".into(),
            resource_id: resource.id,
            content_hash: Some(resource.content_hash),
        });
    let updated = service
        .update(
            &user.id,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 1,
                config: config.clone(),
            },
        )
        .await
        .expect("真实 DataResourceView 内容 hash 必须可绑定");
    assert_eq!(updated.status, "ready_to_confirm");
    config.data_bindings[0].input_name = "scenario.microgrid_load_multiplier".into();
    assert_eq!(
        service
            .update(
                &user.id,
                created.id,
                UpdateCosimStudyRequest {
                    expected_revision: 2,
                    config: config.clone()
                }
            )
            .await
            .expect_err("错误输入类型必须拒绝")
            .code(),
        "cosim_study_invalid"
    );
    config.data_bindings[0].input_name = "scenario.distribution_load_multiplier".into();
    diesel::sql_query("UPDATE data_resources SET declared_schema_ref=NULL WHERE id='curve'")
        .execute(&mut app.pool.get().unwrap())
        .unwrap();
    assert_eq!(
        service
            .update(
                &user.id,
                created.id,
                UpdateCosimStudyRequest {
                    expected_revision: 2,
                    config
                }
            )
            .await
            .expect("未声明schemaRef但实际物理合同完全匹配的普通Data仍可绑定")
            .status,
        "ready_to_confirm"
    );
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn pcc_buses_must_belong_to_selected_models() {
    let (_app, service, user, session) = published_fixture().await;
    let created = service
        .create(
            &user.id,
            CreateCosimStudyRequest {
                session_id: session,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: json!({}),
            },
        )
        .await
        .unwrap();
    let mut config = created.config;
    for (federate, version) in config.federates.iter_mut().zip([101, 102]) {
        federate.model_version_id = Some(version);
    }
    config.pccs[0].distribution_bus = "other-network-bus".into();
    assert_eq!(
        service
            .update(
                &user.id,
                created.id,
                UpdateCosimStudyRequest {
                    expected_revision: 1,
                    config
                }
            )
            .await
            .expect_err("非空但不属于所选模型的母线必须拒绝")
            .code(),
        "cosim_study_invalid"
    );
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn data_schema_units_ticks_and_microgrid_foreign_keys_are_checked() {
    use diesel::RunQueryDsl;
    let (app, service, user, session) = published_fixture().await;
    let created = service
        .create(
            &user.id,
            CreateCosimStudyRequest {
                session_id: session,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: json!({}),
            },
        )
        .await
        .unwrap();
    let mut base = created.config;
    for (federate, version) in base.federates.iter_mut().zip([101, 102]) {
        federate.model_version_id = Some(version);
    }
    for case in [
        "unit",
        "ticks",
        "duplicate",
        "foreign",
        "negative",
        "dtype",
        "null",
    ] {
        let microgrid = case == "foreign";
        let count = if case == "ticks" { 60 } else { 61 };
        let mut fields = Vec::new();
        let mut columns: Vec<arrow_array::ArrayRef> = Vec::new();
        if microgrid {
            fields.push(arrow_schema::Field::new(
                "microgrid",
                arrow_schema::DataType::Utf8,
                false,
            ));
            columns.push(Arc::new(arrow_array::StringArray::from(vec!["mg2"; count])));
        }
        fields.push(arrow_schema::Field::new(
            "tick",
            if case == "dtype" {
                arrow_schema::DataType::Int64
            } else {
                arrow_schema::DataType::UInt64
            },
            false,
        ));
        if case == "dtype" {
            columns.push(Arc::new(arrow_array::Int64Array::from_iter_values(
                0..count as i64,
            )));
        } else {
            columns.push(Arc::new(arrow_array::UInt64Array::from_iter_values(
                (0..count as u64).map(|tick| {
                    if case == "duplicate" && tick == 60 {
                        59
                    } else {
                        tick
                    }
                }),
            )));
        }
        fields.push(
            arrow_schema::Field::new(
                "multiplier",
                arrow_schema::DataType::Float64,
                case == "null",
            )
            .with_metadata(std::collections::HashMap::from([(
                "unit".into(),
                if case == "unit" { "kW" } else { "pu" }.into(),
            )])),
        );
        let mut multipliers = vec![Some(if case == "negative" { -1.0 } else { 1.0 }); count];
        if case == "null" {
            multipliers[0] = None;
        }
        columns.push(Arc::new(arrow_array::Float64Array::from(multipliers)));
        let batch =
            arrow_array::RecordBatch::try_new(Arc::new(arrow_schema::Schema::new(fields)), columns)
                .unwrap();
        let artifact = publish_batch(&app, &user, &batch).await;
        let input = if microgrid {
            "microgrid_load_multiplier"
        } else {
            "distribution_load_multiplier"
        };
        diesel::sql_query("INSERT INTO data_resources(id,session_id,display_name,alias,normalized_alias,status,declared_schema_ref,source_kind,normalized_artifact_id,schema_json,schema_hash,row_count,lineage_json,created_at_ms,updated_at_ms) VALUES(?1,?2,'反例',?1,?1,'live',?3,'upload',?4,'[]',?5,?6,'{}',1,1)")
            .bind::<diesel::sql_types::Text,_>(case).bind::<diesel::sql_types::Integer,_>(session)
            .bind::<diesel::sql_types::Text,_>(format!("psa-helics.input.{input}/1"))
            .bind::<diesel::sql_types::Integer,_>(artifact.id).bind::<diesel::sql_types::Text,_>("b".repeat(64))
            .bind::<diesel::sql_types::BigInt,_>(count as i64).execute(&mut app.pool.get().unwrap()).unwrap();
        let mut config = base.clone();
        config
            .data_bindings
            .push(zjudss::application::CosimDataBinding {
                input_name: format!("scenario.{input}"),
                resource_id: case.into(),
                content_hash: Some(artifact.sha256),
            });
        let error = service
            .update(
                &user.id,
                created.id,
                UpdateCosimStudyRequest {
                    expected_revision: 1,
                    config,
                },
            )
            .await
            .expect_err(case);
        assert_eq!(error.code(), "cosim_study_invalid", "{case}");
    }
}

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
    let artifacts = zjudss::application::ArtifactService::new(
        zjudss::storage::ArtifactStore::new(root.path().join("artifacts")).unwrap(),
        zjudss::db::repositories::ArtifactRepo::new(pool.clone()),
        zjudss::db::repositories::StorageScopeRepo::new(pool.clone(), Default::default()),
    );
    let service = CosimStudyService::new(
        CosimStudyRepo::new(pool.clone()),
        VersionRepo::new(pool.clone()),
        DataResourceRepo::new(pool),
        snapshot(),
        artifacts,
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
    assert_eq!(created.config.result_selection.len(), 5);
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

#[tokio::test]
async fn missing_time_and_wrong_time_schema_are_rejected() {
    let (_root, service) = setup().await;
    let user = UserId("u1".into());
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
        .unwrap();
    for change in ["missing", "schema", "study", "extra"] {
        let mut config = created.config.clone();
        match change {
            "missing" => config.structs.clear(),
            "schema" => config.structs[0].schema_ref = "other/1".into(),
            "study" => config.structs[0].values["study"] = json!("dynamic"),
            _ => config.structs[0].values["extra"] = json!(1),
        }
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
            .expect_err(change);
        assert_eq!(error.code(), "cosim_study_invalid", "{change}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_cannot_overwrite_a_concurrent_revision() {
    let (root, service) = setup().await;
    let user = UserId("u1".into());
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
        .unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("cosim.db").display()
    ))
    .unwrap();
    let mut writer = pool.get().unwrap();
    writer.batch_execute("BEGIN IMMEDIATE").unwrap();
    let task = tokio::spawn(async move { service.cancel(&user, created.id, 1).await });
    // 让旧取消请求先读取 revision；写锁使其更新等待竞争事务提交。
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    writer
        .batch_execute("UPDATE cosim_studies SET revision=2 WHERE id=1; COMMIT")
        .unwrap();
    let error = task.await.unwrap().expect_err("旧取消不能覆盖新 revision");
    assert_eq!(error.code(), "cosim_revision_stale");
    #[derive(diesel::QueryableByName)]
    struct Status {
        #[diesel(sql_type = diesel::sql_types::Text)]
        status: String,
    }
    use diesel::RunQueryDsl;
    let status = diesel::sql_query("SELECT status FROM cosim_studies WHERE id=1")
        .get_result::<Status>(&mut writer)
        .unwrap();
    assert_eq!(status.status, "draft");
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn latest_http_restores_saved_and_frozen_configuration_with_owner_scope() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;
    let (mut app, service, user, session) = published_fixture().await;
    app.state.cosim_study_service = Some(service.clone());
    let router = zjudss::build_router(app.state.clone());
    let cookie = app.login_cookie("alice").await;
    let foreign_cookie = app.login_cookie("bob").await;
    let created = service
        .create(
            &user.id,
            CreateCosimStudyRequest {
                session_id: session,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: json!({}),
            },
        )
        .await
        .unwrap();
    let mut config = created.config;
    for (federate, version) in config.federates.iter_mut().zip([101, 102]) {
        federate.model_version_id = Some(version);
    }
    let saved = service
        .update(
            &user.id,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 1,
                config,
            },
        )
        .await
        .unwrap();
    for frozen in [false, true] {
        if frozen {
            service
                .confirm(&user.id, saved.id, saved.revision)
                .await
                .unwrap();
        }
        let response = router
            .clone()
            .oneshot(
                Request::get(format!("/api/cosim-studies?sessionId={session}"))
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["id"], saved.id);
        assert_eq!(body["revision"], 2);
        assert_eq!(
            body["status"],
            if frozen {
                "confirmed"
            } else {
                "ready_to_confirm"
            }
        );
        assert_eq!(body["config"]["federates"][0]["modelVersionId"], 101);
        assert!(!String::from_utf8(bytes.to_vec()).unwrap().contains("/tmp/"));
    }
    let response = router
        .oneshot(
            Request::get(format!("/api/cosim-studies?sessionId={session}"))
                .header("cookie", foreign_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_cannot_overwrite_a_concurrent_confirmation() {
    let (root, service) = setup().await;
    let user = UserId("u1".into());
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
        .unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("cosim.db").display()
    ))
    .unwrap();
    let mut writer = pool.get().unwrap();
    writer.batch_execute("BEGIN IMMEDIATE").unwrap();
    let cancellation = service.clone();
    let owner = user.clone();
    let task = tokio::spawn(async move { cancellation.cancel(&owner, created.id, 1).await });
    // 保持相同 revision，模拟竞争确认事务的终态提交。
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    writer
        .batch_execute(
            "UPDATE cosim_studies SET status='confirmed',confirmed_at_ms=2 WHERE id=1; COMMIT",
        )
        .unwrap();
    assert_eq!(
        task.await
            .unwrap()
            .expect_err("取消不得覆盖已确认终态")
            .code(),
        "cosim_study_state"
    );
    assert_eq!(service.get(&user, 1).await.unwrap().status, "confirmed");
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn history_pages_preserve_older_studies_and_user_isolation() {
    let (app, service, user, session) = published_fixture().await;
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(
            service
                .create(
                    &user.id,
                    CreateCosimStudyRequest {
                        session_id: session,
                        template_case_id: "ieee34_one_microgrid".into(),
                        intent: json!({}),
                    },
                )
                .await
                .unwrap()
                .id,
        );
    }
    let (first, next) = service.history(&user.id, session, 0, 2).await.unwrap();
    assert_eq!(
        first.iter().map(|study| study.id).collect::<Vec<_>>(),
        vec![ids[2], ids[1]]
    );
    assert_eq!(next, Some(2));
    let (last, next) = service.history(&user.id, session, 2, 2).await.unwrap();
    assert_eq!(last[0].id, ids[0]);
    assert_eq!(next, None);
    assert_eq!(
        service
            .history(&common::test_user("bob").id, session, 0, 2)
            .await
            .unwrap_err()
            .code(),
        "not_found"
    );
    drop(app);
}

#[cfg(feature = "e2e-test")]
async fn seed_bus_case_version(
    app: &common::TestApp,
    user: &zjudss::auth::CurrentUser,
    version: i32,
    ids: &[&str],
) -> i32 {
    use diesel::RunQueryDsl;
    let batch = arrow_array::RecordBatch::try_from_iter(vec![(
        "id",
        Arc::new(arrow_array::StringArray::from(ids.to_vec())) as arrow_array::ArrayRef,
    )])
    .unwrap();
    let artifact = publish_batch(app, user, &batch).await;
    let next = version + 1000;
    let mut conn = app.pool.get().unwrap();
    diesel::sql_query("INSERT INTO model_versions(id,workspace_id,description,content_hash,source_summary_json,engine_contract_version,created_at_ms) SELECT ?1,workspace_id,'bus case fixture',?2,source_summary_json,engine_contract_version,2 FROM model_versions WHERE id=?3")
        .bind::<diesel::sql_types::Integer,_>(next)
        .bind::<diesel::sql_types::Text,_>(format!("{next:064}"))
        .bind::<diesel::sql_types::Integer,_>(version).execute(&mut conn).unwrap();
    diesel::sql_query("INSERT INTO model_dataframes(version_id,table_name,artifact_id,schema_json,row_count,content_hash,created_at_ms) SELECT ?1,table_name,artifact_id,schema_json,row_count,content_hash,2 FROM model_dataframes WHERE version_id=?2 AND table_name<>'bus'")
        .bind::<diesel::sql_types::Integer,_>(next)
        .bind::<diesel::sql_types::Integer,_>(version).execute(&mut conn).unwrap();
    diesel::sql_query("INSERT INTO model_dataframes(version_id,table_name,artifact_id,schema_json,row_count,content_hash,created_at_ms) VALUES(?1,'bus',?2,'[]',?3,?4,2)")
        .bind::<diesel::sql_types::Integer,_>(next)
        .bind::<diesel::sql_types::Integer,_>(artifact.id)
        .bind::<diesel::sql_types::BigInt,_>(ids.len() as i64)
        .bind::<diesel::sql_types::Text,_>(artifact.sha256).execute(&mut conn).unwrap();
    next
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn pcc_model_bus_identity_accepts_ascii_case_variants_without_rewriting_configuration() {
    let (app, service, user, session) = published_fixture().await;
    let dn = seed_bus_case_version(&app, &user, 101, &["DN/824"]).await;
    let mg = seed_bus_case_version(&app, &user, 102, &["MG1/650"]).await;
    let created = service
        .create(
            &user.id,
            CreateCosimStudyRequest {
                session_id: session,
                template_case_id: "ieee34_one_microgrid".into(),
                intent: json!({}),
            },
        )
        .await
        .unwrap();
    let mut config = created.config;
    for (federate, version) in config.federates.iter_mut().zip([dn, mg]) {
        federate.model_version_id = Some(version);
    }
    config.pccs[0].distribution_bus = "dn/824".into();
    config.pccs[0].microgrid_bus = "mg1/650".into();
    let ready = service
        .update(
            &user.id,
            created.id,
            UpdateCosimStudyRequest {
                expected_revision: 1,
                config,
            },
        )
        .await
        .expect("模型主键大小写不影响已声明 PCC 的母线身份");
    assert_eq!(ready.status, "ready_to_confirm");
    let confirmed = service
        .confirm(&user.id, ready.id, ready.revision)
        .await
        .unwrap();
    assert_eq!(confirmed.status, "confirmed");
    assert_eq!(confirmed.config.pccs[0].distribution_bus, "dn/824");
    assert_eq!(confirmed.config.pccs[0].microgrid_bus, "mg1/650");
}

#[cfg(feature = "e2e-test")]
#[tokio::test]
async fn pcc_model_bus_identity_rejects_ascii_case_collisions_on_either_network() {
    for (version, ids) in [
        (101, vec!["824", "DN/824", "dn/824"]),
        (102, vec!["pcc_mg1", "MG1/650", "mg1/650"]),
    ] {
        let (app, service, user, session) = published_fixture().await;
        let next = seed_bus_case_version(&app, &user, version, &ids).await;
        let dn = if version == 101 { next } else { 101 };
        let mg = if version == 102 { next } else { 102 };
        let created = service
            .create(
                &user.id,
                CreateCosimStudyRequest {
                    session_id: session,
                    template_case_id: "ieee34_one_microgrid".into(),
                    intent: json!({}),
                },
            )
            .await
            .unwrap();
        let mut config = created.config;
        for (federate, version) in config.federates.iter_mut().zip([dn, mg]) {
            federate.model_version_id = Some(version);
        }
        assert_eq!(
            service
                .update(
                    &user.id,
                    created.id,
                    UpdateCosimStudyRequest {
                        expected_revision: 1,
                        config,
                    }
                )
                .await
                .expect_err("大小写等价的母线 ID 必须视为重复")
                .code(),
            "cosim_study_invalid"
        );
        assert_eq!(service.get(&user.id, created.id).await.unwrap().revision, 1);
    }
}
