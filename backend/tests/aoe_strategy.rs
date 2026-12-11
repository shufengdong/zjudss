//! V5 AOE 策略包上传、确认、不可变资源与表格读取隔离回归。

mod common;

use std::io::{Cursor, Write};
use std::sync::Arc;

use arrow_array::Array;
use diesel::prelude::*;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use sha2::{Digest, Sha256};
use zjudss::application::{
    ActivateVersionRequest, AnalysisInput, AnalysisInputSource, AnalysisRequest,
    BindStudyResourceRequest, CandidateDecision, CandidatePurpose, ConfirmStudyRequest,
    CreateRunRequest, CreateScriptRequest, PrepareStudyRequest, PublishDraftRequest, ScriptSource,
    StudyConfigurationState, UploadFile, UploadSourceKind,
};
use zjudss::storage::StageLimits;
use zjudss::testing::{AuthorTurn, E2eCatalogMode, EngineScenario, ScenarioEngine, ScriptedAuthor};

use common::{TestApp, publish_model_bytes};

const MODEL: &[u8] = b"AOE ID,Enabled,AOE name,Trigger Type,Trigger Parameter,Variable Definition,\n70001,TRUE,cap,Event_Drive,,,\n,,,,,,\nAOE ID,event ID,Name,Type,Timeout(ms),Expression,\n70001,1,low,Condition,0,load_v < 228,\n70001,2,done,Condition,0,1,\n,,,,,,\nAOE ID,Source and Target Node,Name,Fail Mode,Type,Action Parameters1,Action Parameters2\n70001,1;2,close,DEFAULT,SET_POINTS,cap:1,\n";
const POINTS: &[u8] = b"alias,kind,element,phase,command,delay_s\ncap,capacitor_states,Capacitor.cap,,true,60\nload_v,bus_vmag,load,avg,false,\n";
const CASE: &[u8] = br#"{"case_id":"zjudss-test"}"#;

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn strategy_zip() -> Vec<u8> {
    let manifest = serde_json::json!({
        "schema": "psa.aoe.strategy.bundle",
        "schema_version": 1,
        "policy_version": 1,
        "points": {"path": "points.csv", "sha256": sha(POINTS)},
        "case": {"path": "case.json", "sha256": sha(CASE)},
        "control_models": [{"path": "models/01.csv", "sha256": sha(MODEL)}],
    });
    let mut bytes = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut bytes);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in [
            ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
            ("models/01.csv", MODEL.to_vec()),
            ("points.csv", POINTS.to_vec()),
            ("case.json", CASE.to_vec()),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(&body).unwrap();
        }
        zip.finish().unwrap();
    }
    bytes.into_inner()
}

fn file(app: &TestApp, bytes: Vec<u8>) -> UploadFile {
    UploadFile {
        client_file_id: "strategy".into(),
        file_name: "voltage_cap_strategy.zip".into(),
        relative_path: Some("voltage_cap_strategy.zip".into()),
        media_type: Some("application/zip".into()),
        staged: app
            .state
            .artifact_service
            .store()
            .stage(Cursor::new(bytes), StageLimits::default())
            .unwrap(),
    }
}

#[tokio::test]
async fn strategy_zip_becomes_an_immutable_bundle_resource() {
    let app = TestApp::spawn().await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "aoe strategy", 1)
        .await
        .unwrap();
    let batch = app
        .state
        .upload_batch_service
        .accept(
            &user,
            session.id,
            "aoe-strategy-upload".into(),
            UploadSourceKind::Upload,
            vec![file(&app, strategy_zip())],
        )
        .await
        .unwrap();

    assert_eq!(batch.candidates.len(), 1);
    let candidate = &batch.candidates[0];
    assert_eq!(candidate.purpose, Some(CandidatePurpose::DataResource));
    assert_eq!(
        candidate.inferred_schema_ref.as_deref(),
        Some("frames.strategy")
    );
    assert_eq!(
        candidate.evidence["source"].as_str(),
        Some("aoe_strategy_bundle")
    );

    let decisions = vec![CandidateDecision {
        candidate_id: candidate.id.clone(),
        purpose: CandidatePurpose::DataResource,
        selected: true,
        table_name: None,
        display_name: None,
        alias: Some("voltage_cap_strategy".into()),
    }];
    let confirmed = app
        .state
        .upload_confirmation_service
        .confirm(
            &user,
            batch.id.parse().unwrap(),
            decisions,
            None,
            None,
            "aoe-strategy-confirm",
        )
        .await
        .unwrap();
    assert_eq!(confirmed.resources.len(), 1);
    let resource = &confirmed.resources[0];
    assert_eq!(resource.resource_kind, "aoe_strategy_bundle");
    assert_eq!(
        resource.declared_schema_ref.as_deref(),
        Some("frames.strategy")
    );
    assert_eq!(resource.row_count, 0);
    assert!(resource.schema.get("models").is_some());

    let download = app
        .state
        .data_resource_service
        .download(&user, &resource.id, false)
        .await
        .unwrap();
    assert_eq!(download.media_type, "application/zip");
    let mut bundle = Vec::new();
    std::io::Read::read_to_end(&mut &download.file, &mut bundle).unwrap();
    assert!(!bundle.is_empty());

    let rows = app
        .state
        .data_resource_service
        .rows(&user, &resource.id, Some(10), None, Vec::new())
        .await
        .unwrap_err();
    assert_eq!(rows.code(), "data_resource_not_tabular");

    let analysis = app
        .state
        .analysis_service
        .run(AnalysisRequest {
            principal: user.clone(),
            session_id: session.id,
            request_message_id: None,
            intent: serde_json::json!({"goal":"读取策略包"}),
            script: "result = limit(1, source);".into(),
            inputs: vec![AnalysisInput {
                source: AnalysisInputSource::DataResourceId(resource.id.clone()),
                alias: "source".into(),
            }],
            expected_outputs: vec!["result".into()],
            skill_refs: Vec::new(),
        })
        .await
        .unwrap_err();
    assert_eq!(analysis.code, "analysis_input_not_tabular");

    let foreign = common::test_user("bob@example.com");
    assert!(
        app.state
            .data_resource_service
            .download(&foreign, &resource.id, false)
            .await
            .is_err()
    );
}

async fn publish_fault_resource(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
    alias: &str,
    client_id: &str,
    rows: &str,
) -> zjudss::application::DataResourceView {
    let csv = format!("bus,kind\n{rows}");
    let staged = app
        .state
        .artifact_service
        .store()
        .stage(Cursor::new(csv.into_bytes()), StageLimits::default())
        .unwrap();
    let batch = app
        .state
        .upload_batch_service
        .accept(
            user,
            session_id,
            format!("{client_id}-batch"),
            UploadSourceKind::Upload,
            vec![UploadFile {
                client_file_id: client_id.into(),
                file_name: "fault.csv".into(),
                relative_path: Some("fault.csv".into()),
                media_type: Some("text/csv".into()),
                staged,
            }],
        )
        .await
        .unwrap();
    let candidate = &batch.candidates[0];
    assert_eq!(
        candidate.inferred_schema_ref.as_deref(),
        Some("frames.fault")
    );
    app.state
        .upload_confirmation_service
        .publish_candidates(
            user,
            batch.id.parse().unwrap(),
            vec![CandidateDecision {
                candidate_id: candidate.id.clone(),
                purpose: CandidatePurpose::DataResource,
                selected: true,
                table_name: None,
                display_name: None,
                alias: Some(alias.into()),
            }],
        )
        .await
        .unwrap()
        .resources
        .into_iter()
        .next()
        .expect("fault resource published")
}

async fn publish_strategy_resource(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
    alias: &str,
    client_id: &str,
) -> zjudss::application::DataResourceView {
    let batch = app
        .state
        .upload_batch_service
        .accept(
            user,
            session_id,
            format!("{client_id}-batch"),
            UploadSourceKind::Upload,
            vec![file(app, strategy_zip())],
        )
        .await
        .unwrap();
    let decisions = vec![CandidateDecision {
        candidate_id: batch.candidates[0].id.clone(),
        purpose: CandidatePurpose::DataResource,
        selected: true,
        table_name: None,
        display_name: None,
        alias: Some(alias.into()),
    }];
    app.state
        .upload_confirmation_service
        .confirm(
            user,
            batch.id.parse().unwrap(),
            decisions,
            None,
            None,
            client_id,
        )
        .await
        .unwrap()
        .resources
        .into_iter()
        .next()
        .expect("strategy resource published")
}

async fn publish_plain_resource(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
    alias: &str,
    client_id: &str,
) -> zjudss::application::DataResourceView {
    let staged = app
        .state
        .artifact_service
        .store()
        .stage(
            Cursor::new(b"profile,seconds,multiplier\ndaily,0,1.0\n".to_vec()),
            StageLimits::default(),
        )
        .unwrap();
    let batch = app
        .state
        .upload_batch_service
        .accept(
            user,
            session_id,
            format!("{client_id}-batch"),
            UploadSourceKind::Upload,
            vec![UploadFile {
                client_file_id: client_id.into(),
                file_name: "plain.csv".into(),
                relative_path: Some("plain.csv".into()),
                media_type: Some("text/csv".into()),
                staged,
            }],
        )
        .await
        .unwrap();
    let candidate = &batch.candidates[0];
    app.state
        .upload_confirmation_service
        .publish_candidates(
            user,
            batch.id.parse().unwrap(),
            vec![CandidateDecision {
                candidate_id: candidate.id.clone(),
                purpose: CandidatePurpose::DataResource,
                selected: true,
                table_name: None,
                display_name: None,
                alias: Some(alias.into()),
            }],
        )
        .await
        .unwrap()
        .resources
        .into_iter()
        .next()
        .expect("plain resource published")
}

async fn prepare_strategy_study(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
    client_id: &str,
) -> zjudss::application::StudyConfigurationView {
    let draft = publish_model_bytes(
        app,
        user,
        session_id,
        &format!("{client_id}-model-upload"),
        "table.csv",
        b"id\nrow-1\n",
        None,
        Some("table"),
    )
    .await;
    let published = app
        .state
        .version_service
        .publish(
            user,
            session_id,
            PublishDraftRequest {
                expected_draft_id: draft.id,
                expected_draft_revision: draft.revision,
                client_publish_id: format!("{client_id}-model-publish"),
                description: Some("AOE strategy fixture".into()),
            },
        )
        .await
        .unwrap();
    app.state
        .version_service
        .activate(
            user,
            published.version.version.id,
            ActivateVersionRequest {
                discard_draft: false,
                expected_draft: None,
            },
        )
        .await
        .unwrap();
    app.state
        .study_configuration_service
        .prepare(
            user,
            session_id,
            PrepareStudyRequest {
                facade_id: "test".into(),
                intent: serde_json::json!({"request":"AOE 策略时序研究"}),
                derived_from_workflow_id: None,
            },
        )
        .await
        .unwrap()
}

async fn set_time_mode(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    configuration_id: i32,
    expected_revision: i64,
) -> zjudss::application::StudyConfigurationView {
    app.state
        .study_configuration_service
        .update_struct(
            user,
            configuration_id,
            "solution",
            zjudss::application::UpdateStudyStructRequest {
                expected_revision,
                values: serde_json::json!({"control_mode":"TIME"}),
            },
        )
        .await
        .unwrap()
}

#[derive(Debug, diesel::QueryableByName)]
struct FrozenInputRow {
    #[diesel(sql_type = diesel::sql_types::Text)]
    input_kind: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    input_alias: String,
    #[diesel(sql_type = diesel::sql_types::Text)]
    content_hash: String,
    #[diesel(sql_type = diesel::sql_types::Integer)]
    artifact_id: i32,
}

fn frozen_inputs(app: &TestApp, workflow_id: i32) -> Vec<FrozenInputRow> {
    diesel::sql_query(
        "SELECT input_kind,input_alias,content_hash,artifact_id FROM workflow_input_snapshots WHERE workflow_id=?1 ORDER BY id",
    )
    .bind::<diesel::sql_types::Integer, _>(workflow_id)
    .load::<FrozenInputRow>(&mut app.pool.get().unwrap())
    .unwrap()
}

fn result_names(app: &TestApp, run_id: i32) -> Vec<String> {
    zjudss::db::schema::result_datasets::table
        .filter(zjudss::db::schema::result_datasets::run_id.eq(run_id))
        .order(zjudss::db::schema::result_datasets::id.asc())
        .select(zjudss::db::schema::result_datasets::result_name)
        .load::<String>(&mut app.pool.get().unwrap())
        .unwrap()
}

async fn assert_run_succeeds(app: &TestApp, user: &zjudss::auth::CurrentUser, id: i32) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let run = app.state.run_service.find(user, id).await.unwrap();
            if matches!(run.status.as_str(), "succeeded" | "failed" | "cancelled") {
                assert_eq!(run.status, "succeeded", "{:?}", run.error_json);
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("run reaches terminal state");
}

fn assert_strategy_input(capture: &std::path::Path, bundle: &[u8]) {
    let extracted = capture.join("strategies/strategy");
    let mut archive = zip::ZipArchive::new(Cursor::new(bundle)).unwrap();
    for name in ["manifest.json", "case.json", "points.csv", "models/01.csv"] {
        let mut expected = Vec::new();
        std::io::Read::read_to_end(&mut archive.by_name(name).unwrap(), &mut expected).unwrap();
        assert_eq!(
            std::fs::read(extracted.join(name)).unwrap(),
            expected,
            "{name}"
        );
    }
    assert!(capture.join("inputs/para.parquet").is_file());
    assert!(extracted.join("manifest.json").is_file());
    assert!(extracted.join("models/01.csv").is_file());
    assert!(extracted.join("points.csv").is_file());
    let strategy_parquet = capture.join("inputs/strategy.parquet");
    assert!(strategy_parquet.is_file());
    let reader =
        ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(&strategy_parquet).unwrap())
            .unwrap()
            .build()
            .unwrap();
    let batches: Vec<_> = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].num_rows(), 1);
    let strategy_dir = batches[0]
        .column_by_name("strategy_dir")
        .unwrap()
        .as_any()
        .downcast_ref::<arrow_array::StringArray>()
        .unwrap();
    assert_eq!(strategy_dir.value(0), "strategies/strategy");
    let enabled = batches[0]
        .column_by_name("enabled")
        .unwrap()
        .as_any()
        .downcast_ref::<arrow_array::BooleanArray>()
        .unwrap();
    assert!(enabled.value(0));
}

#[tokio::test]
async fn ordinary_script_ignores_unbound_strategy_zip_resources() {
    let engine = Arc::new(ScenarioEngine::default());
    let app = TestApp::builder()
        .engine(engine.clone())
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "ordinary script", 1)
        .await
        .unwrap();
    publish_strategy_resource(&app, &user, session.id, "para", "ordinary-bundle").await;
    publish_plain_resource(&app, &user, session.id, "plain_data", "ordinary-data").await;
    let script = app
        .state
        .script_service
        .create(
            &user,
            session.id,
            CreateScriptRequest {
                name: "ordinary.rss".into(),
                content: "result = limit(1, plain_data);".into(),
                source: ScriptSource::Upload,
                agent_bundle_version: None,
                agent_skill_refs: vec![],
                study_plan: None,
            },
        )
        .await
        .unwrap();
    let capture = app.data_dir.join("captured-ordinary-input");
    engine.enqueue(EngineScenario::StrategySuccess {
        names: vec!["result".into()],
        capture_input: Some(capture.clone()),
    });
    let run = app
        .state
        .run_service
        .create(
            &user,
            script.id.parse().unwrap(),
            CreateRunRequest {
                client_run_id: "ordinary-script-with-strategy-resource".into(),
            },
        )
        .await
        .unwrap();
    assert_run_succeeds(&app, &user, run.run.id).await;
    assert!(capture.join("inputs/plain_data.parquet").is_file());
    assert!(!capture.join("inputs/para.parquet").exists());
    assert!(!capture.join("model/para.parquet").exists());
    assert!(!capture.join("strategies").exists());
}

#[tokio::test]
async fn bound_strategy_freezes_bundle_and_executes_a_34th_input() {
    let author = Arc::new(ScriptedAuthor::default());
    let engine = Arc::new(ScenarioEngine::default());
    let app = TestApp::builder()
        .engine(engine.clone())
        .script_author(author.clone())
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "aoe strategy study", 1)
        .await
        .unwrap();
    let configuration = prepare_strategy_study(&app, &user, session.id, "aoe-strategy-study").await;
    assert_eq!(
        configuration.status,
        StudyConfigurationState::ReadyToConfirm
    );
    let strategy_input = configuration
        .inputs
        .iter()
        .find(|input| input.input_id == "strategy")
        .unwrap();
    assert!(!strategy_input.required);
    let strategy =
        publish_strategy_resource(&app, &user, session.id, "voltage_cap", "aoe-bundle").await;
    let fault =
        publish_fault_resource(&app, &user, session.id, "empty_fault", "empty-fault", "").await;
    let fault_bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "fault",
            BindStudyResourceRequest {
                expected_revision: configuration.revision,
                resource_id: Some(fault.id),
            },
        )
        .await
        .unwrap();

    let bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: fault_bound.revision,
                resource_id: Some(strategy.id.clone()),
            },
        )
        .await
        .unwrap();
    let binding = bound
        .inputs
        .iter()
        .find(|input| input.input_id == "strategy")
        .unwrap()
        .binding
        .resource_id
        .clone();
    assert_eq!(binding.as_deref(), Some(strategy.id.as_str()));

    let time_config = set_time_mode(&app, &user, configuration.id, bound.revision).await;
    let workflow = app
        .state
        .managed_workflow_service
        .confirm_configuration_and_start(
            &user,
            configuration.id,
            ConfirmStudyRequest {
                expected_revision: time_config.revision,
                client_operation_id: "aoe-strategy-confirm".into(),
            },
        )
        .await
        .unwrap();
    let frozen = frozen_inputs(&app, workflow.id);
    let strategy_row = frozen
        .iter()
        .find(|row| row.input_kind == "strategy")
        .expect("strategy snapshot frozen");
    assert_eq!(strategy_row.input_alias, "strategy");
    assert!(strategy_row.artifact_id > 0);
    assert_eq!(strategy_row.content_hash, strategy.content_hash);
    assert_ne!(
        strategy_row.content_hash,
        strategy.schema["contentHash"].as_str().unwrap(),
        "资源内容身份是 canonical ZIP artifact 哈希，而不是逻辑 manifest 哈希"
    );
    assert!(
        frozen
            .iter()
            .any(|row| row.input_kind == "struct" && row.input_alias == "solution")
    );

    author.enqueue(AuthorTurn::Script(
        "result = test(table, para, strategy, solution, fault);".into(),
    ));
    let capture = app.data_dir.join("captured-input");
    engine.enqueue(EngineScenario::StrategySuccess {
        names: vec!["result".into()],
        capture_input: Some(capture.clone()),
    });
    app.state
        .managed_workflow_service
        .execute_confirmed(&user, workflow.id)
        .await
        .unwrap();
    let view = app
        .state
        .managed_workflow_service
        .get(&user, workflow.id)
        .await
        .unwrap();
    assert_eq!(view.status, "succeeded");
    assert_eq!(view.output_dataset_ids.len(), 1);
    assert_eq!(result_names(&app, view.run_id), vec!["result".to_string()]);

    let requests = author.generation_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].argument_signature,
        "table, para, strategy, solution, fault"
    );
    assert_eq!(requests[0].result_binding, "result");
    assert_eq!(
        requests[0].locked.input_aliases,
        vec!["table", "para", "strategy", "solution", "fault"]
    );

    let download = app
        .state
        .data_resource_service
        .download(&user, &strategy.id, false)
        .await
        .unwrap();
    let mut bundle = Vec::new();
    std::io::Read::read_to_end(&mut &download.file, &mut bundle).unwrap();
    assert_eq!(sha(&bundle), strategy.content_hash);
    assert_strategy_input(&capture, &bundle);

    let rerun_capture = app.data_dir.join("captured-rerun-input");
    engine.enqueue(EngineScenario::StrategySuccess {
        names: vec!["result".into()],
        capture_input: Some(rerun_capture.clone()),
    });
    let rerun = app
        .state
        .run_service
        .create(
            &user,
            view.final_script_resource_id.unwrap(),
            CreateRunRequest {
                client_run_id: "aoe-strategy-rerun".into(),
            },
        )
        .await
        .unwrap();
    let frozen: serde_json::Value = serde_json::from_str(&rerun.run.input_snapshot_json).unwrap();
    let frozen_strategy = frozen["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|resource| resource["inputKind"] == "strategy")
        .unwrap();
    assert_eq!(frozen_strategy["contentHash"], sha(&bundle));
    assert_run_succeeds(&app, &user, rerun.run.id).await;
    assert_eq!(result_names(&app, rerun.run.id), vec!["result".to_string()]);
    assert_strategy_input(&rerun_capture, &bundle);
}

#[tokio::test]
async fn unbound_strategy_keeps_native_call_and_rejects_sidecar_results() {
    let author = Arc::new(ScriptedAuthor::default());
    let engine = Arc::new(ScenarioEngine::default());
    let app = TestApp::builder()
        .engine(engine.clone())
        .script_author(author.clone())
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "native strategy study", 1)
        .await
        .unwrap();
    let configuration = prepare_strategy_study(&app, &user, session.id, "native-study").await;
    let fault =
        publish_fault_resource(&app, &user, session.id, "native_fault", "native-fault", "").await;
    let with_fault = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "fault",
            BindStudyResourceRequest {
                expected_revision: configuration.revision,
                resource_id: Some(fault.id),
            },
        )
        .await
        .unwrap();
    let revision = with_fault.revision;

    for name in ["strategy_summary", "strategy_step", "strategy_audit"] {
        let error = app
            .state
            .study_configuration_service
            .select_results(
                &user,
                configuration.id,
                zjudss::application::SelectStudyResultsRequest {
                    expected_revision: revision,
                    results: vec![name.into()],
                },
            )
            .await
            .unwrap_err();
        assert_eq!(error.code(), "strategy_not_enabled", "{name}");
    }

    let strategy =
        publish_strategy_resource(&app, &user, session.id, "native_bundle", "native-bundle").await;
    let plain = publish_plain_resource(&app, &user, session.id, "plain_data", "plain-data").await;
    let error = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: revision,
                resource_id: Some(plain.id.clone()),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "study_binding_incompatible");
    let error = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "para",
            BindStudyResourceRequest {
                expected_revision: revision,
                resource_id: Some(strategy.id.clone()),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "study_binding_incompatible");
    let error = app
        .state
        .study_configuration_service
        .map_resource(
            &user,
            configuration.id,
            "strategy",
            zjudss::application::MapStudyResourceRequest {
                expected_revision: revision,
                source_resource_id: plain.id,
                display_name: "策略映射".into(),
                alias: "mapped_strategy".into(),
                mappings: Vec::new(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "study_binding_invalid");

    let selected = app
        .state
        .study_configuration_service
        .select_results(
            &user,
            configuration.id,
            zjudss::application::SelectStudyResultsRequest {
                expected_revision: revision,
                results: vec!["result".into(), "strategy_source".into()],
            },
        )
        .await
        .unwrap();
    let revision = selected.revision;
    let workflow = app
        .state
        .managed_workflow_service
        .confirm_configuration_and_start(
            &user,
            configuration.id,
            ConfirmStudyRequest {
                expected_revision: revision,
                client_operation_id: "native-confirm".into(),
            },
        )
        .await
        .unwrap();
    assert!(
        frozen_inputs(&app, workflow.id)
            .iter()
            .all(|row| row.input_kind != "strategy")
    );
    author.enqueue(AuthorTurn::Script(
        "[result, strategy_source] = test(table, para, solution, fault);".into(),
    ));
    let capture = app.data_dir.join("captured-native-input");
    engine.enqueue(EngineScenario::StrategySuccess {
        names: vec!["result".into(), "strategy_source".into()],
        capture_input: Some(capture.clone()),
    });
    app.state
        .managed_workflow_service
        .execute_confirmed(&user, workflow.id)
        .await
        .unwrap();
    let view = app
        .state
        .managed_workflow_service
        .get(&user, workflow.id)
        .await
        .unwrap();
    assert_eq!(view.status, "succeeded", "{:?}", view.error);
    let (row_count, schema_json) = zjudss::db::schema::result_datasets::table
        .filter(zjudss::db::schema::result_datasets::run_id.eq(view.run_id))
        .filter(zjudss::db::schema::result_datasets::result_name.eq("strategy_source"))
        .select((
            zjudss::db::schema::result_datasets::row_count,
            zjudss::db::schema::result_datasets::schema_json,
        ))
        .first::<(i64, String)>(&mut app.pool.get().unwrap())
        .unwrap();
    assert_eq!(row_count, 0);
    let schema: serde_json::Value = serde_json::from_str(&schema_json).unwrap();
    assert_eq!(schema.as_array().unwrap().len(), 8);
    assert_eq!(schema[0]["name"], "strategy_index");
    assert_eq!(schema[7]["name"], "policy_version");
    let requests = author.generation_requests();
    assert_eq!(
        requests[0].argument_signature,
        "table, para, solution, fault"
    );
    assert_eq!(
        requests[0].locked.input_aliases,
        vec!["table", "para", "solution", "fault"]
    );
    assert!(capture.join("inputs/para.parquet").is_file());
    assert!(!capture.join("inputs/strategy.parquet").exists());
    assert!(!capture.join("strategies").exists());

    let rerun_capture = app.data_dir.join("captured-native-rerun-input");
    engine.enqueue(EngineScenario::StrategySuccess {
        names: vec!["result".into(), "strategy_source".into()],
        capture_input: Some(rerun_capture.clone()),
    });
    let rerun = app
        .state
        .run_service
        .create(
            &user,
            view.final_script_resource_id.unwrap(),
            CreateRunRequest {
                client_run_id: "native-strategy-rerun".into(),
            },
        )
        .await
        .unwrap();
    assert_run_succeeds(&app, &user, rerun.run.id).await;
    assert!(rerun_capture.join("inputs/para.parquet").is_file());
    assert!(!rerun_capture.join("inputs/strategy.parquet").exists());
    assert!(!rerun_capture.join("strategies").exists());
}

#[tokio::test]
async fn aoe_engine_errors_are_terminal_and_not_repaired() {
    let author = Arc::new(ScriptedAuthor::default());
    let engine = Arc::new(ScenarioEngine::default());
    let app = TestApp::builder()
        .engine(engine.clone())
        .script_author(author.clone())
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "aoe engine failure", 1)
        .await
        .unwrap();
    let configuration = prepare_strategy_study(&app, &user, session.id, "aoe-failure").await;
    let fault = publish_fault_resource(
        &app,
        &user,
        session.id,
        "failure_fault",
        "failure-fault",
        "",
    )
    .await;
    let with_fault = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "fault",
            BindStudyResourceRequest {
                expected_revision: configuration.revision,
                resource_id: Some(fault.id),
            },
        )
        .await
        .unwrap();
    let workflow = app
        .state
        .managed_workflow_service
        .confirm_configuration_and_start(
            &user,
            configuration.id,
            ConfirmStudyRequest {
                expected_revision: with_fault.revision,
                client_operation_id: "aoe-failure-confirm".into(),
            },
        )
        .await
        .unwrap();
    author.enqueue(AuthorTurn::Script(
        "result = test(table, para, solution, fault);".into(),
    ));
    engine.enqueue(EngineScenario::Failure {
        code: "engine_exit_nonzero".into(),
        stderr: b"aoe_strategy_invalid_input: strategy table has unknown columns".to_vec(),
        exit_code: 2,
    });
    app.state
        .managed_workflow_service
        .execute_confirmed(&user, workflow.id)
        .await
        .unwrap();
    let view = app
        .state
        .managed_workflow_service
        .get(&user, workflow.id)
        .await
        .unwrap();
    assert_eq!(view.status, "failed");
    assert_eq!(
        view.error.as_ref().unwrap()["code"],
        "aoe_strategy_invalid_input"
    );
    assert_eq!(view.corrections_used, 0);
    assert!(author.repair_requests().is_empty());
    assert_eq!(view.attempts.len(), 1);
    assert_eq!(view.attempts[0].status, "engine_failed");
    assert_eq!(
        view.attempts[0].diagnostic.as_ref().unwrap()["engineCode"],
        "engine_exit_nonzero"
    );
}

#[tokio::test]
async fn clearing_strategy_drops_sidecar_selection() {
    let app = TestApp::builder()
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "clear strategy", 1)
        .await
        .unwrap();
    let configuration = prepare_strategy_study(&app, &user, session.id, "clear-study").await;
    let strategy =
        publish_strategy_resource(&app, &user, session.id, "clear_bundle", "clear-bundle").await;
    let bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: configuration.revision,
                resource_id: Some(strategy.id),
            },
        )
        .await
        .unwrap();
    let selected = app
        .state
        .study_configuration_service
        .select_results(
            &user,
            configuration.id,
            zjudss::application::SelectStudyResultsRequest {
                expected_revision: bound.revision,
                results: vec![
                    "result".into(),
                    "strategy_summary".into(),
                    "strategy_step".into(),
                    "strategy_audit".into(),
                    "strategy_source".into(),
                ],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        selected.results.selected,
        [
            "result",
            "strategy_summary",
            "strategy_step",
            "strategy_audit",
            "strategy_source"
        ]
    );
    let cleared = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: selected.revision,
                resource_id: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(cleared.results.selected, ["result", "strategy_source"]);
}

#[tokio::test]
async fn non_empty_fault_and_execution_trace_allow_strategy_confirmation() {
    let app = TestApp::builder()
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "strategy fault", 1)
        .await
        .unwrap();
    let configuration = prepare_strategy_study(&app, &user, session.id, "fault-study").await;
    let strategy =
        publish_strategy_resource(&app, &user, session.id, "fault_bundle", "fault-bundle").await;
    let fault = publish_fault_resource(
        &app,
        &user,
        session.id,
        "active_fault",
        "active-fault",
        "bus-1,three_phase\n",
    )
    .await;
    let fault_bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "fault",
            BindStudyResourceRequest {
                expected_revision: configuration.revision,
                resource_id: Some(fault.id),
            },
        )
        .await
        .unwrap();
    let bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: fault_bound.revision,
                resource_id: Some(strategy.id),
            },
        )
        .await
        .unwrap();
    let time_config = set_time_mode(&app, &user, configuration.id, bound.revision).await;
    let selected = app
        .state
        .study_configuration_service
        .select_results(
            &user,
            configuration.id,
            zjudss::application::SelectStudyResultsRequest {
                expected_revision: time_config.revision,
                results: vec!["execution_trace".into(), "strategy_audit".into()],
            },
        )
        .await
        .unwrap();
    let prepared = app
        .state
        .study_configuration_service
        .prepare_confirmation(&user, configuration.id, selected.revision)
        .await
        .unwrap();
    assert_eq!(prepared.locked.results.len(), 2);
    let native = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: selected.revision,
                resource_id: None,
            },
        )
        .await
        .unwrap();
    let error = app
        .state
        .study_configuration_service
        .prepare_confirmation(&user, configuration.id, native.revision)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "result_selection_invalid");
}

#[tokio::test]
async fn strategy_sidecars_allow_static_mode_and_publish_multiple_results() {
    let author = Arc::new(ScriptedAuthor::default());
    let engine = Arc::new(ScenarioEngine::default());
    let app = TestApp::builder()
        .engine(engine.clone())
        .script_author(author.clone())
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "strategy sidecars", 1)
        .await
        .unwrap();
    let configuration = prepare_strategy_study(&app, &user, session.id, "sidecar-study").await;
    let strategy =
        publish_strategy_resource(&app, &user, session.id, "sidecar_bundle", "sidecar-bundle")
            .await;
    let fault = publish_fault_resource(
        &app,
        &user,
        session.id,
        "sidecar_fault",
        "sidecar-fault",
        "",
    )
    .await;
    let fault_bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "fault",
            BindStudyResourceRequest {
                expected_revision: configuration.revision,
                resource_id: Some(fault.id),
            },
        )
        .await
        .unwrap();
    let bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: fault_bound.revision,
                resource_id: Some(strategy.id),
            },
        )
        .await
        .unwrap();

    app.state
        .study_configuration_service
        .prepare_confirmation(&user, configuration.id, bound.revision)
        .await
        .unwrap();

    let selected = app
        .state
        .study_configuration_service
        .select_results(
            &user,
            configuration.id,
            zjudss::application::SelectStudyResultsRequest {
                expected_revision: bound.revision,
                results: vec![
                    "result".into(),
                    "strategy_summary".into(),
                    "strategy_step".into(),
                    "strategy_audit".into(),
                    "strategy_source".into(),
                ],
            },
        )
        .await
        .unwrap();
    let workflow = app
        .state
        .managed_workflow_service
        .confirm_configuration_and_start(
            &user,
            configuration.id,
            ConfirmStudyRequest {
                expected_revision: selected.revision,
                client_operation_id: "sidecar-confirm".into(),
            },
        )
        .await
        .unwrap();
    author.enqueue(AuthorTurn::Script(
        "[result, strategy_summary, strategy_step, strategy_audit, strategy_source] = test(table, para, strategy, solution, fault);"
            .into(),
    ));
    engine.enqueue(EngineScenario::StrategySuccess {
        names: vec![
            "result".into(),
            "strategy_summary".into(),
            "strategy_step".into(),
            "strategy_audit".into(),
            "strategy_source".into(),
        ],
        capture_input: None,
    });
    app.state
        .managed_workflow_service
        .execute_confirmed(&user, workflow.id)
        .await
        .unwrap();
    let view = app
        .state
        .managed_workflow_service
        .get(&user, workflow.id)
        .await
        .unwrap();
    assert_eq!(
        view.status, "succeeded",
        "error={:?} attempts={:?}",
        view.error, view.attempts
    );
    assert_eq!(view.output_dataset_ids.len(), 5);
    assert_eq!(
        result_names(&app, view.run_id),
        vec![
            "result".to_string(),
            "strategy_summary".to_string(),
            "strategy_step".to_string(),
            "strategy_audit".to_string(),
            "strategy_source".to_string()
        ]
    );
    let source_rows = zjudss::db::schema::result_datasets::table
        .filter(zjudss::db::schema::result_datasets::run_id.eq(view.run_id))
        .filter(zjudss::db::schema::result_datasets::result_name.eq("strategy_source"))
        .select(zjudss::db::schema::result_datasets::row_count)
        .first::<i64>(&mut app.pool.get().unwrap())
        .unwrap();
    assert_eq!(source_rows, 1);
    let requests = author.generation_requests();
    assert_eq!(
        requests[0].result_binding,
        "[result, strategy_summary, strategy_step, strategy_audit, strategy_source]"
    );
}

#[tokio::test]
async fn enabled_strategy_rejects_off_and_missing_control_modes_but_accepts_event() {
    let app = TestApp::builder()
        .catalog_mode(E2eCatalogMode::Strategy)
        .spawn()
        .await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "strategy modes", 1)
        .await
        .unwrap();
    let configuration = prepare_strategy_study(&app, &user, session.id, "modes-study").await;
    let strategy =
        publish_strategy_resource(&app, &user, session.id, "modes_bundle", "modes-bundle").await;
    let fault =
        publish_fault_resource(&app, &user, session.id, "modes_fault", "modes-fault", "").await;
    let with_fault = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "fault",
            BindStudyResourceRequest {
                expected_revision: configuration.revision,
                resource_id: Some(fault.id),
            },
        )
        .await
        .unwrap();
    let bound = app
        .state
        .study_configuration_service
        .bind_resource(
            &user,
            configuration.id,
            "strategy",
            BindStudyResourceRequest {
                expected_revision: with_fault.revision,
                resource_id: Some(strategy.id),
            },
        )
        .await
        .unwrap();
    let mut revision = bound.revision;
    for values in [
        serde_json::json!({"control_mode":"OFF"}),
        serde_json::json!({}),
    ] {
        let updated = app
            .state
            .study_configuration_service
            .update_struct(
                &user,
                configuration.id,
                "solution",
                zjudss::application::UpdateStudyStructRequest {
                    expected_revision: revision,
                    values,
                },
            )
            .await
            .unwrap();
        revision = updated.revision;
        let error = app
            .state
            .study_configuration_service
            .prepare_confirmation(&user, configuration.id, revision)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "aoe_strategy_unsupported_mode");
    }
    let event = app
        .state
        .study_configuration_service
        .update_struct(
            &user,
            configuration.id,
            "solution",
            zjudss::application::UpdateStudyStructRequest {
                expected_revision: revision,
                values: serde_json::json!({"control_mode":"EVENT"}),
            },
        )
        .await
        .unwrap();
    let prepared = app
        .state
        .study_configuration_service
        .prepare_confirmation(&user, configuration.id, event.revision)
        .await
        .unwrap();
    assert_eq!(
        prepared
            .locked
            .structs
            .iter()
            .find(|value| value.input_id == "solution")
            .unwrap()
            .fields["control_mode"],
        "EVENT"
    );
}
