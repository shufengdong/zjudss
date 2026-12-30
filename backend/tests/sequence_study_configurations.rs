mod common;

use common::TestApp;
use diesel::prelude::*;
use serde_json::json;
use std::io::Cursor;
use zjudss::application::{
    CandidateDecision, CandidatePurpose, PrepareStudyRequest, SelectStudyResultsRequest,
    UpdateStudyStructRequest, UploadFile, UploadSourceKind,
};
use zjudss::storage::StageLimits;

async fn session(app: &TestApp, title: &str) -> (zjudss::auth::CurrentUser, i32) {
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, title, 1)
        .await
        .unwrap();
    (user, session.id)
}

async fn sequence_resource(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
    alias: &str,
    csv: &[u8],
) -> String {
    use arrow_array::{ArrayRef, BooleanArray, RecordBatch, StringArray, UInt32Array, UInt64Array};
    use arrow_schema::{DataType, Field, Schema};
    use parquet::arrow::ArrowWriter;
    use std::sync::Arc;
    let schema_ref = format!("sequence_inputs.{alias}");
    let contract = app
        .state
        .engine_snapshot
        .schemas
        .resolve(&schema_ref)
        .unwrap();
    let mut reader = csv::Reader::from_reader(csv);
    let headers = reader.headers().unwrap().clone();
    let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
    let mut fields = Vec::new();
    let mut arrays = Vec::<ArrayRef>::new();
    for field in &contract.fields {
        let column = headers.iter().position(|name| name == field.name).unwrap();
        let values = rows
            .iter()
            .map(|row| row.get(column).unwrap())
            .collect::<Vec<_>>();
        let zjudss::catalog::DataTypeContract::Primitive { name } = &field.dtype else {
            panic!("fixture expects scalar fields");
        };
        let (dtype, array): (DataType, ArrayRef) = match name.as_str() {
            "u32" => (
                DataType::UInt32,
                Arc::new(UInt32Array::from(
                    values
                        .iter()
                        .map(|v| v.parse::<u32>().unwrap())
                        .collect::<Vec<_>>(),
                )),
            ),
            "u64" => (
                DataType::UInt64,
                Arc::new(UInt64Array::from(
                    values
                        .iter()
                        .map(|v| v.parse::<u64>().unwrap())
                        .collect::<Vec<_>>(),
                )),
            ),
            "bool" => (
                DataType::Boolean,
                Arc::new(BooleanArray::from(
                    values
                        .iter()
                        .map(|v| v.parse::<bool>().unwrap())
                        .collect::<Vec<_>>(),
                )),
            ),
            "str" => (DataType::Utf8, Arc::new(StringArray::from(values))),
            _ => panic!("fixture expects sequence scalar fields"),
        };
        fields.push(Field::new(&field.name, dtype, field.nullable));
        arrays.push(array);
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new(schema.clone(), arrays).unwrap();
    let mut bytes = Vec::new();
    let properties = parquet::file::properties::WriterProperties::builder()
        .set_compression(parquet::basic::Compression::SNAPPY)
        .build();
    let mut writer = ArrowWriter::try_new(&mut bytes, schema, Some(properties)).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    publish_sequence_parquet(app, user, session_id, alias, bytes).await
}

async fn publish_sequence_parquet(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
    alias: &str,
    bytes: Vec<u8>,
) -> String {
    let schema_ref = format!("sequence_inputs.{alias}");
    let staged = app
        .state
        .artifact_service
        .store()
        .stage(Cursor::new(bytes), StageLimits::default())
        .unwrap();
    let batch = app
        .state
        .upload_batch_service
        .accept(
            user,
            session_id,
            alias.into(),
            UploadSourceKind::Upload,
            vec![UploadFile {
                client_file_id: alias.into(),
                file_name: format!("{alias}.parquet"),
                relative_path: None,
                media_type: Some("application/vnd.apache.parquet".into()),
                staged,
            }],
        )
        .await
        .unwrap();
    zjudss::db::repositories::UploadRepo::new(app.pool.clone())
        .set_controlled_mapping_schema(
            &user.id,
            batch.id.parse().unwrap(),
            &batch.candidates[0].id,
            &schema_ref,
            json!({"source":"controlled_mapping","targetSchemaValidated":true}).to_string(),
            1,
        )
        .await
        .unwrap();
    let receipt = app
        .state
        .upload_confirmation_service
        .publish_candidates(
            user,
            batch.id.parse().unwrap(),
            vec![CandidateDecision {
                candidate_id: batch.candidates[0].id.clone(),
                purpose: CandidatePurpose::DataResource,
                selected: true,
                table_name: None,
                display_name: Some(alias.into()),
                alias: Some(alias.into()),
            }],
        )
        .await
        .unwrap();
    assert_eq!(receipt.resources.len(), 1, "{receipt:?}");
    receipt.resources[0].id.clone()
}

async fn sequence_configuration(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
    request: &[u8],
) -> zjudss::application::StudyConfigurationView {
    sequence_resource(app, user, session_id, "sequence_plan", b"abi_version,study_index,stage_id,kind,native_mode,start_event_sequence,solve_event_sequences_json,end_event_sequence,result_bearing,state_effect,payload_family\n1,0,init,snapshot,snapshot,0,[0],0,false,materialize,execution\n1,1,harmonic_1,harmonic,harmonic,1,[1],1,true,mutate,harmonic\n1,2,harmonic_2,harmonic,harmonic,2,[2],2,true,mutate,harmonic\n").await;
    sequence_resource(app, user, session_id, "sequence_request", request).await;
    let configuration = app
        .state
        .study_configuration_service
        .prepare(
            user,
            session_id,
            PrepareStudyRequest {
                facade_id: "study_sequence".into(),
                intent: json!({"request":"谐波序列"}),
                derived_from_workflow_id: None,
            },
        )
        .await
        .unwrap();
    app.state
        .study_configuration_service
        .update_struct(
            user,
            configuration.id,
            "para",
            UpdateStudyStructRequest {
                expected_revision: configuration.revision,
                values: json!({"line_model":"exact"}),
            },
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn sequence_results_expand_actual_stages_and_preserve_explicit_request_order() {
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-result-contract").await;
    let configuration = sequence_configuration(&app, &user, session_id,
        b"study_index,result\n1,bus_voltage\n1,branch_flow\n1,conductor_flow\n1,bus_sequence\n1,branch_sequence\n1,monitor\n2,bus_voltage\n").await;
    assert_eq!(
        configuration.results.selected,
        vec![
            "1.bus_voltage",
            "1.branch_flow",
            "1.conductor_flow",
            "1.bus_sequence",
            "1.branch_sequence",
            "1.monitor",
            "2.bus_voltage"
        ]
    );
    let available = configuration
        .results
        .available
        .iter()
        .map(|result| result.name.as_str())
        .collect::<Vec<_>>();
    assert!(available.contains(&"1.branch_sequence"));
    assert!(available.contains(&"2.branch_sequence"));
    assert!(!available.contains(&"0.bus_voltage"));
    assert!(!available.contains(&"execution.bus_voltage"));
}

#[tokio::test]
async fn sequence_results_default_to_each_result_bearing_stage_and_validate_stage_identity() {
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-stage-defaults").await;
    let configuration = sequence_configuration(
        &app,
        &user,
        session_id,
        b"study_index,result\n1,harmonic_1\n2,harmonic_2\n",
    )
    .await;
    assert_eq!(
        configuration.results.selected,
        vec!["1.bus_voltage", "2.bus_voltage"]
    );
    let selected = app
        .state
        .study_configuration_service
        .select_results(
            &user,
            configuration.id,
            SelectStudyResultsRequest {
                expected_revision: configuration.revision,
                results: vec!["1.monitor".into(), "2.bus_voltage".into()],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        selected.results.selected,
        vec!["1.monitor", "2.bus_voltage"]
    );
    for results in [
        vec!["0.bus_voltage"],
        vec!["3.bus_voltage"],
        vec!["harmonic.bus_voltage"],
        vec!["2.bus_voltage", "1.monitor"],
        vec!["1.monitor", "1.monitor"],
    ] {
        let error = app
            .state
            .study_configuration_service
            .select_results(
                &user,
                selected.id,
                SelectStudyResultsRequest {
                    expected_revision: selected.revision,
                    results: results.into_iter().map(str::to_owned).collect(),
                },
            )
            .await
            .unwrap_err();
        assert_eq!(error.code(), "result_selection_invalid");
    }
}

#[tokio::test]
async fn sequence_confirmation_freezes_selected_rows_without_changing_source_resource() {
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-private-selector").await;
    let configuration = sequence_configuration(
        &app,
        &user,
        session_id,
        b"study_index,result\n1,harmonic_1\n2,harmonic_2\n",
    )
    .await;
    let configuration = app
        .state
        .study_configuration_service
        .select_results(
            &user,
            configuration.id,
            SelectStudyResultsRequest {
                expected_revision: configuration.revision,
                results: vec![
                    "1.monitor".into(),
                    "2.bus_sequence".into(),
                    "study_status".into(),
                ],
            },
        )
        .await
        .unwrap();
    // Isolate confirmation/result freezing from the unrelated 48-frame completeness gate.
    let mut connection = app.pool.get().unwrap();
    diesel::sql_query("UPDATE study_configurations SET status='ready_to_confirm' WHERE id=?1")
        .bind::<diesel::sql_types::Integer, _>(configuration.id)
        .execute(&mut connection)
        .unwrap();
    drop(connection);
    let prepared = app
        .state
        .study_configuration_service
        .prepare_confirmation(&user, configuration.id, configuration.revision)
        .await
        .unwrap();
    assert_eq!(
        prepared
            .locked
            .results
            .iter()
            .map(|result| result.name.as_str())
            .collect::<Vec<_>>(),
        vec!["stage_1_monitor", "stage_2_bus_sequence", "study_status"]
    );
    assert_eq!(
        prepared.locked.results[0].schema_ref,
        "result_frames.harmonic_execution_monitor"
    );
    let overlay = prepared
        .struct_overlays
        .iter()
        .find(|overlay| overlay.input_id == "sequence_request")
        .unwrap();
    assert_eq!(overlay.user_overrides, json!({}));
    assert_eq!(
        overlay.effective_values,
        json!([{"study_index":1,"result":"monitor"},{"study_index":2,"result":"bus_sequence"},{"study_index":0,"result":"study_status"}])
    );
    let resource_id = overlay.source_resource_id.as_ref().unwrap();
    let source = app
        .state
        .data_resource_service
        .rows(&user, resource_id, Some(10), None, Vec::new())
        .await
        .unwrap();
    assert_eq!(
        source.rows,
        vec![
            vec![json!(1), json!("harmonic_1")],
            vec![json!(2), json!("harmonic_2")]
        ]
    );
    let (inputs, _, mut staged) = app
        .state
        .stage_struct_overlays_for_test(&user, &prepared.struct_overlays)
        .await
        .unwrap();
    let effective = inputs
        .iter()
        .find(|input| input.input_id == "sequence_request")
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&effective.effective_values_json).unwrap(),
        overlay.effective_values
    );
    assert!(effective.source_resource_id.as_deref() == Some(resource_id));
    let _ = &mut staged;
}

async fn sequence_retry_and_rerun_case(replace_source: bool) {
    use zjudss::application::{ConfirmStudyRequest, CreateRunRequest, RetryStudyRequest};
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-frozen-lifecycle").await;
    let configuration = sequence_configuration(
        &app,
        &user,
        session_id,
        b"study_index,result\n1,harmonic_1\n2,harmonic_2\n",
    )
    .await;
    let configuration = app
        .state
        .study_configuration_service
        .select_results(
            &user,
            configuration.id,
            SelectStudyResultsRequest {
                expected_revision: configuration.revision,
                results: vec!["1.monitor".into(), "2.bus_sequence".into()],
            },
        )
        .await
        .unwrap();
    diesel::sql_query("UPDATE study_configurations SET status='ready_to_confirm' WHERE id=?1")
        .bind::<diesel::sql_types::Integer, _>(configuration.id)
        .execute(&mut app.pool.get().unwrap())
        .unwrap();
    let prepared = app
        .state
        .study_configuration_service
        .prepare_confirmation(&user, configuration.id, configuration.revision)
        .await
        .unwrap();
    let source_id = prepared
        .struct_overlays
        .iter()
        .find(|overlay| overlay.input_id == "sequence_request")
        .unwrap()
        .source_resource_id
        .clone()
        .unwrap();
    let source = format!(
        "{} = {}({});",
        zjudss::agent::build_result_binding(
            &prepared
                .locked
                .results
                .iter()
                .map(|result| result.name.clone())
                .collect::<Vec<_>>()
        ),
        prepared.locked.function,
        prepared.locked.input_aliases.join(", ")
    );
    zjudss::application::script_contract::ScriptContractInspector::inspect_candidate(
        &source,
        &prepared.locked,
    )
    .unwrap();
    let workflow = app
        .state
        .managed_workflow_service
        .confirm_configuration_and_start(
            &user,
            configuration.id,
            ConfirmStudyRequest {
                expected_revision: configuration.revision,
                client_operation_id: "sequence-freeze".into(),
            },
        )
        .await
        .unwrap();
    let candidate = app
        .state
        .managed_workflow_service
        .record_candidate_script(
            &user,
            workflow.id,
            "generation",
            None,
            &source,
            Some("test".into()),
        )
        .await
        .unwrap();
    let terminal = app
        .state
        .managed_workflow_service
        .finalize_with_script(
            &user,
            workflow.id,
            candidate.attempts[0].id,
            false,
            Some(json!({"code":"solver_failed"})),
        )
        .await
        .unwrap();
    let script_id = terminal.final_script_resource_id.unwrap();
    let frozen = zjudss::db::schema::workflow_input_snapshots::table
        .filter(zjudss::db::schema::workflow_input_snapshots::workflow_id.eq(workflow.id))
        .filter(zjudss::db::schema::workflow_input_snapshots::input_name.eq("sequence_request"))
        .first::<zjudss::db::models::WorkflowInputSnapshotRecord>(&mut app.pool.get().unwrap())
        .unwrap();
    if replace_source {
        let mut connection = app.pool.get().unwrap();
        let mut successor = zjudss::db::schema::data_resources::table
            .find(&source_id)
            .first::<zjudss::db::models::DataResourceRecord>(&mut connection)
            .unwrap();
        diesel::update(zjudss::db::schema::data_resources::table.find(&source_id))
            .set((
                zjudss::db::schema::data_resources::status.eq("replaced"),
                zjudss::db::schema::data_resources::alias.eq("old_request"),
                zjudss::db::schema::data_resources::normalized_alias.eq("old_request"),
            ))
            .execute(&mut connection)
            .unwrap();
        successor.id = "dr_sequence_request_successor".into();
        successor.lineage_json = json!({"replacesResourceId":source_id}).to_string();
        diesel::insert_into(zjudss::db::schema::data_resources::table)
            .values(successor)
            .execute(&mut connection)
            .unwrap();
        diesel::update(zjudss::db::schema::data_resources::table.find(&source_id))
            .set(
                zjudss::db::schema::data_resources::replaced_by_resource_id
                    .eq(Some("dr_sequence_request_successor")),
            )
            .execute(&mut connection)
            .unwrap();
    }
    let rerun = app
        .state
        .run_service
        .create(
            &user,
            script_id,
            CreateRunRequest {
                client_run_id: "sequence-rerun".into(),
            },
        )
        .await
        .unwrap();
    let snapshot: serde_json::Value = serde_json::from_str(&rerun.run.input_snapshot_json).unwrap();
    let request = snapshot["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|input| input["alias"] == "sequence_request")
        .unwrap();
    assert_eq!(request["artifactId"], json!(frozen.artifact_id));
    assert_eq!(request["contentHash"], json!(frozen.content_hash));
    let retry = app
        .state
        .managed_workflow_service
        .preview_retry(
            &user,
            script_id,
            RetryStudyRequest {
                client_retry_id: "sequence-retry".into(),
            },
        )
        .await
        .unwrap();
    let retry = if let Some(workflow) = retry.workflow {
        workflow
    } else {
        app.state
            .managed_workflow_service
            .confirm_retry(
                &user,
                retry.retry_preview_id.as_ref().unwrap(),
                zjudss::application::ConfirmRetryRequest { confirmed: true },
            )
            .await
            .unwrap()
    };
    let retry_request = zjudss::db::schema::workflow_input_snapshots::table
        .filter(zjudss::db::schema::workflow_input_snapshots::workflow_id.eq(retry.id))
        .filter(zjudss::db::schema::workflow_input_snapshots::input_name.eq("sequence_request"))
        .first::<zjudss::db::models::WorkflowInputSnapshotRecord>(&mut app.pool.get().unwrap())
        .unwrap();
    assert_eq!(retry_request.artifact_id, frozen.artifact_id);
    let retry_snapshot: serde_json::Value =
        serde_json::from_str(&retry_request.snapshot_json).unwrap();
    assert_eq!(
        retry_snapshot["effective"]["values"],
        json!([{"study_index":1,"result":"monitor"},{"study_index":2,"result":"bus_sequence"}])
    );
    if replace_source {
        assert_eq!(
            retry_request.resource_id.as_deref(),
            Some("dr_sequence_request_successor")
        );
    }
}

#[tokio::test]
async fn sequence_retry_and_rerun_preserve_private_selector_artifact() {
    sequence_retry_and_rerun_case(false).await;
}

#[tokio::test]
async fn sequence_retry_and_rerun_reapply_selection_to_lineage_successor() {
    sequence_retry_and_rerun_case(true).await;
}

async fn real_sequence_selector_case() {
    use zjudss::adapters::{EngineConfig, NamedInput, ProcessEngine, RunMode, RunSpec, SimEngine};
    use zjudss::db::repositories::OverlayArtifactSource;
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "real-sequence-selector").await;
    let engine = ProcessEngine::new(
        EngineConfig::probe(std::env::var_os("TENSOREVAL_BIN").unwrap().into()).unwrap(),
    );
    let engine_root = std::path::PathBuf::from(
        std::env::var_os("SPARROWZZ_DIR")
            .expect("set SPARROWZZ_DIR to the read-only engine resource root"),
    );
    let temp = tempfile::tempdir().unwrap();
    let source_tree = temp.path().join("source");
    let bundle = engine_root.join("dss/rssbundle/Examples/HarmonicsTMode/IEEE_519.rssbundle");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(bundle.join("manifest.json")).unwrap()).unwrap();
    for file in manifest["files"].as_array().unwrap() {
        let path = file["path"].as_str().unwrap();
        let target = source_tree.join(path);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::copy(bundle.join(path), target).unwrap();
    }
    let projected = engine
        .project_case(sequence_projection_spec(
            &engine_root,
            source_tree,
            manifest["source"]["entry"].as_str().unwrap().into(),
            temp.path().join("projected"),
        ))
        .await
        .unwrap();
    let plan = projected
        .dataframes
        .iter()
        .find(|frame| frame.name == "sequence_plan")
        .unwrap();
    let plan_id = publish_sequence_parquet(
        &app,
        &user,
        session_id,
        "sequence_plan",
        std::fs::read(&plan.path).unwrap(),
    )
    .await;
    let plan_rows = app
        .state
        .data_resource_service
        .rows(&user, &plan_id, Some(100), None, Vec::new())
        .await
        .unwrap();
    assert!(plan_rows.next_cursor.is_none());
    let kind_column = plan_rows
        .columns
        .iter()
        .position(|column| column == "kind")
        .unwrap();
    let index_column = plan_rows
        .columns
        .iter()
        .position(|column| column == "study_index")
        .unwrap();
    let harmonic_indices = plan_rows
        .rows
        .iter()
        .filter(|row| row[kind_column] == "harmonic")
        .map(|row| row[index_column].as_u64().unwrap())
        .collect::<Vec<_>>();
    let public_names = manifest["projection"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|result| {
            result["source"]
                .as_str()
                .unwrap()
                .split_once('.')
                .unwrap()
                .1
        })
        .collect::<Vec<_>>();
    let mut request = String::from("study_index,result\n");
    let mut selectors = Vec::new();
    for index in harmonic_indices {
        for result in &public_names {
            selectors.push(format!("{index}.{result}"));
            request.push_str(&format!("{index},{result}\n"));
        }
    }
    sequence_resource(
        &app,
        &user,
        session_id,
        "sequence_request",
        request.as_bytes(),
    )
    .await;
    let configuration = app
        .state
        .study_configuration_service
        .prepare(
            &user,
            session_id,
            PrepareStudyRequest {
                facade_id: "study_sequence".into(),
                intent: json!({"request":"IEEE 519真实六结果"}),
                derived_from_workflow_id: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(configuration.results.selected, selectors);
    let configuration = app
        .state
        .study_configuration_service
        .update_struct(
            &user,
            configuration.id,
            "para",
            UpdateStudyStructRequest {
                expected_revision: configuration.revision,
                values: json!({"line_model":"exact"}),
            },
        )
        .await
        .unwrap();
    diesel::sql_query("UPDATE study_configurations SET status='ready_to_confirm' WHERE id=?1")
        .bind::<diesel::sql_types::Integer, _>(configuration.id)
        .execute(&mut app.pool.get().unwrap())
        .unwrap();
    let prepared = app
        .state
        .study_configuration_service
        .prepare_confirmation(&user, configuration.id, configuration.revision)
        .await
        .unwrap();
    let output_names = prepared
        .locked
        .results
        .iter()
        .map(|result| result.name.clone())
        .collect::<Vec<_>>();
    let source = format!(
        "{} = {}({});",
        zjudss::agent::build_result_binding(&output_names),
        prepared.locked.function,
        prepared.locked.input_aliases.join(", ")
    );
    zjudss::application::script_contract::ScriptContractInspector::inspect_candidate(
        &source,
        &prepared.locked,
    )
    .unwrap();
    let input_tree = temp.path().join("run-input");
    std::fs::create_dir_all(&input_tree).unwrap();
    std::fs::write(input_tree.join("main.rss"), source).unwrap();
    let mut named_inputs = Vec::new();
    for input in &prepared.locked.input_aliases {
        let frame = projected
            .dataframes
            .iter()
            .find(|frame| &frame.name == input)
            .unwrap();
        let path = format!("{input}.parquet");
        std::fs::copy(&frame.path, input_tree.join(&path)).unwrap();
        named_inputs.push(NamedInput {
            alias: input.clone(),
            relative_path: path.into(),
        });
    }
    let (overlays, _, mut staged) = app
        .state
        .stage_struct_overlays_for_test(&user, &prepared.struct_overlays)
        .await
        .unwrap();
    for overlay in overlays {
        let hash = match overlay.artifact {
            OverlayArtifactSource::Batch {
                draft_index,
                content_hash,
            } => {
                let path = zjudss::storage::ArtifactStore::relative_path(&content_hash);
                app.state
                    .artifact_service
                    .store()
                    .publish_for_test(&mut staged[draft_index], &path)
                    .unwrap();
                content_hash
            }
            OverlayArtifactSource::Existing { content_hash, .. } => content_hash,
        };
        let path = app
            .state
            .artifact_service
            .store()
            .resolve(&zjudss::storage::ArtifactStore::relative_path(&hash))
            .unwrap();
        std::fs::copy(
            path,
            input_tree.join(format!("{}.parquet", overlay.input_id)),
        )
        .unwrap();
    }
    let output = engine
        .run_dataframe(RunSpec {
            mode: RunMode::Dataframe,
            input_tree,
            script_path: "main.rss".into(),
            named_inputs,
            result_dir: temp.path().join("results"),
        })
        .await
        .unwrap();
    assert_eq!(output.datasets.len(), prepared.locked.results.len());
    for expected in &prepared.locked.results {
        let actual = output
            .datasets
            .iter()
            .find(|actual| actual.name == expected.name)
            .unwrap();
        let schema = app
            .state
            .engine_snapshot
            .schemas
            .resolve(&expected.schema_ref)
            .unwrap();
        assert!(actual.metadata.snappy);
        assert_eq!(
            actual
                .metadata
                .columns
                .iter()
                .map(|column| column.name.as_str())
                .collect::<Vec<_>>(),
            schema
                .fields
                .iter()
                .map(|field| field.name.as_str())
                .collect::<Vec<_>>()
        );
        let non_null = schema
            .fields
            .iter()
            .filter(|field| !field.nullable)
            .map(|field| field.name.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            zjudss::storage::ParquetInspector::first_column_with_nulls(&actual.path, &non_null)
                .unwrap(),
            None
        );
    }
}

#[tokio::test]
async fn empty_sequence_request_selects_one_catalog_default_per_result_bearing_stage() {
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-empty-request").await;
    let configuration =
        sequence_configuration(&app, &user, session_id, b"study_index,result\n").await;
    assert_eq!(
        configuration.results.selected,
        vec!["1.bus_voltage", "2.bus_voltage"]
    );
}

#[tokio::test]
#[cfg_attr(
    not(feature = "release-test"),
    ignore = "requires TENSOREVAL_BIN and SPARROWZZ_DIR"
)]
async fn real_sequence_selector_artifacts_match_process_engine_outputs() {
    real_sequence_selector_case().await;
}

#[tokio::test]
#[cfg_attr(
    not(feature = "release-test"),
    ignore = "requires TENSOREVAL_BIN and SPARROWZZ_DIR"
)]
async fn real_sequence_rejects_unregistered_harmonic_to_snapshot_transition() {
    use zjudss::adapters::{EngineConfig, ProcessEngine, SimEngine};
    let engine = ProcessEngine::new(
        EngineConfig::probe(std::env::var_os("TENSOREVAL_BIN").unwrap().into()).unwrap(),
    );
    let engine_root = std::path::PathBuf::from(
        std::env::var_os("SPARROWZZ_DIR")
            .expect("set SPARROWZZ_DIR to the read-only engine resource root"),
    );
    let temp = tempfile::tempdir().unwrap();
    let source_tree = temp.path().join("source");
    std::fs::create_dir_all(&source_tree).unwrap();
    // HarmonicT 已登记到 Snapshot 的续接；单次 Harmonic 保持未注册。
    // 使用独立最小模型，避免活动端子等其他合同先行拒绝而掩盖目标诊断。
    let source_entry = std::path::PathBuf::from("transition.dss");
    std::fs::write(source_tree.join(&source_entry), concat!(
        "New Circuit.transition basekv=12.47 phases=3 bus1=sourcebus\n",
        "New Line.l bus1=sourcebus bus2=loadbus phases=3 length=1 r1=0.1 x1=0.2 r0=0.3 x0=0.4\n",
        "New Load.ld bus1=loadbus phases=3 kv=12.47 kw=10 pf=0.95\n",
        "Solve\nSet mode=Harmonic\nSolve\nSolve mode=Snapshot\n",
    )).unwrap();
    let result_dir = temp.path().join("projected");
    let error = engine
        .project_case(sequence_projection_spec(
            &engine_root,
            source_tree,
            source_entry,
            result_dir.clone(),
        ))
        .await
        .unwrap_err();
    assert!(
        error
            .message
            .contains("PSA.DSS.STUDY_SEQUENCE.TRANSITION_UNSUPPORTED"),
        "unexpected projection rejection: {}",
        error.message
    );
    assert!(!result_dir.exists(), "失败投影不能留下结果目录");
}

/// 真实发布用例共用当前目录的投影输出合同，保留实际源模型各自的入口。
fn sequence_projection_spec(
    engine_root: &std::path::Path,
    input_tree: std::path::PathBuf,
    source_entry: std::path::PathBuf,
    result_dir: std::path::PathBuf,
) -> zjudss::adapters::CaseProjectionSpec {
    use zjudss::adapters::{CaseProjectionSpec, ProjectionOutputSpec};
    let catalog: serde_json::Value = serde_json::from_slice(
        &std::fs::read(engine_root.join("dss/docs/catalog/case_projections.json")).unwrap(),
    )
    .unwrap();
    let profile = catalog["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|profile| profile["id"] == "dss_study_sequence_v1")
        .unwrap();
    CaseProjectionSpec {
        input_tree,
        source_entry,
        projector: profile["projector"].as_str().unwrap().into(),
        outputs: profile["projectorOutputs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|output| ProjectionOutputSpec {
                alias: output["alias"].as_str().unwrap().into(),
                diagnostic: output["disposition"] == "diagnostic",
            })
            .collect(),
        result_dir,
    }
}

fn sequence_plan_csv(rows: usize, stage_id_bytes: usize, ignored_text_bytes: usize) -> String {
    let mut csv = String::from(
        "abi_version,study_index,stage_id,kind,native_mode,start_event_sequence,solve_event_sequences_json,end_event_sequence,result_bearing,state_effect,payload_family\n",
    );
    csv.push_str("1,0,init,snapshot,snapshot,0,[0],0,false,materialize,execution\n");
    for index in 1..rows {
        csv.push_str(&format!("1,{index},stage_{index}_{},harmonic,harmonic,{index},{},{index},true,mutate,harmonic\n", "s".repeat(stage_id_bytes), if ignored_text_bytes == 0 { format!("[{index}]") } else { "z".repeat(ignored_text_bytes) }));
    }
    csv
}

fn sequence_row_count_fixture(app: &TestApp, resource_id: &str, declared_rows: i64) {
    let mut connection = app.pool.get().unwrap();
    let mut record = zjudss::db::schema::data_resources::table
        .find(resource_id)
        .first::<zjudss::db::models::DataResourceRecord>(&mut connection)
        .unwrap();
    diesel::update(zjudss::db::schema::data_resources::table.find(resource_id))
        .set((
            zjudss::db::schema::data_resources::status.eq("replaced"),
            zjudss::db::schema::data_resources::alias.eq(format!("old_{}", record.alias)),
            zjudss::db::schema::data_resources::normalized_alias
                .eq(format!("old_{}", record.normalized_alias)),
        ))
        .execute(&mut connection)
        .unwrap();
    record.id.push_str("_declared_rows");
    record.row_count = declared_rows;
    diesel::insert_into(zjudss::db::schema::data_resources::table)
        .values(record)
        .execute(&mut connection)
        .unwrap();
}

async fn prepare_sequence(
    app: &TestApp,
    user: &zjudss::auth::CurrentUser,
    session_id: i32,
) -> Result<zjudss::application::StudyConfigurationView, zjudss::application::StudyConfigurationError>
{
    app.state
        .study_configuration_service
        .prepare(
            user,
            session_id,
            PrepareStudyRequest {
                facade_id: "study_sequence".into(),
                intent: json!({"request":"序列预算"}),
                derived_from_workflow_id: None,
            },
        )
        .await
}

#[tokio::test]
async fn sequence_metadata_row_budget_rejects_before_opening_the_artifact() {
    let app = TestApp::spawn().await;
    for (alias, declared_rows) in [("sequence_plan", 1001), ("sequence_request", 10001)] {
        let (user, session_id) = session(&app, alias).await;
        let configuration = sequence_configuration(
            &app,
            &user,
            session_id,
            b"study_index,result\n1,harmonic_1\n2,harmonic_2\n",
        )
        .await;
        let resource = configuration
            .inputs
            .iter()
            .find(|input| input.input_id == alias)
            .unwrap()
            .binding
            .resource_id
            .as_ref()
            .unwrap();
        let data = app
            .state
            .data_resource_service
            .get(&user, resource)
            .await
            .unwrap();
        sequence_row_count_fixture(&app, resource, declared_rows);
        let path = app
            .state
            .artifact_service
            .store()
            .resolve(&zjudss::storage::ArtifactStore::relative_path(
                &data.content_hash,
            ))
            .unwrap();
        std::fs::remove_file(path).unwrap();
        let error = prepare_sequence(&app, &user, session_id)
            .await
            .map(|_| ())
            .expect_err("must reject sequence metadata exceeding its contract");
        assert_eq!(error.code(), "result_selection_invalid", "{error:?}");
        assert!(error.to_string().contains("预算"), "{error:?}");
    }
}

#[tokio::test]
async fn sequence_physical_rows_cannot_bypass_a_low_declared_row_count() {
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-underreported-rows").await;
    let csv = sequence_plan_csv(1001, 0, 0);
    let resource =
        sequence_resource(&app, &user, session_id, "sequence_plan", csv.as_bytes()).await;
    sequence_row_count_fixture(&app, &resource, 1);
    let error = prepare_sequence(&app, &user, session_id)
        .await
        .map(|_| ())
        .expect_err("must reject sequence metadata exceeding its contract");
    assert_eq!(error.code(), "result_selection_invalid");
    assert!(error.to_string().contains("预算"), "{error:?}");
}

#[tokio::test]
async fn sequence_stage_text_and_expanded_result_options_have_separate_byte_budgets() {
    let app = TestApp::spawn().await;
    for bytes in [1024 * 1024 + 1, 200_000] {
        let (user, session_id) = session(&app, "sequence-byte-budget").await;
        let csv = sequence_plan_csv(2, bytes, 0);
        sequence_resource(&app, &user, session_id, "sequence_plan", csv.as_bytes()).await;
        let error = prepare_sequence(&app, &user, session_id)
            .await
            .map(|_| ())
            .expect_err("must reject sequence metadata exceeding its contract");
        assert_eq!(error.code(), "result_selection_invalid");
        assert!(error.to_string().contains("预算"), "{error:?}");
    }
}

#[tokio::test]
async fn sequence_metadata_budget_only_reads_fields_needed_for_result_selection() {
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-projected-metadata").await;
    let csv = sequence_plan_csv(2, 0, 1024 * 1024 + 1);
    sequence_resource(&app, &user, session_id, "sequence_plan", csv.as_bytes()).await;
    let configuration = prepare_sequence(&app, &user, session_id).await.unwrap();
    assert_eq!(configuration.results.selected, vec!["1.bus_voltage"]);
}

#[tokio::test]
async fn sequence_raw_result_metadata_rejects_invalid_symbols_and_inconsistent_mappings() {
    use std::sync::Arc;
    use zjudss::db::repositories::{DataResourceRepo, StudyConfigurationRepo, VersionRepo};
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-raw-catalog").await;
    let configuration = sequence_configuration(
        &app,
        &user,
        session_id,
        b"study_index,result\n1,harmonic_1\n2,harmonic_2\n",
    )
    .await;
    for corruption in ["symbol", "family", "template", "duplicate"] {
        let mut snapshot = app.state.engine_snapshot.as_ref().clone();
        let raw = snapshot.study_facades_json["facades"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|facade| facade["id"] == "study_sequence")
            .unwrap();
        let results = raw["results"].as_array_mut().unwrap();
        let index = results
            .iter()
            .position(|result| result["name"] == "harmonic.bus_voltage")
            .unwrap();
        match corruption {
            "symbol" => {
                results[index]["publicName"] = json!("bus-voltage");
                results[index]["selectorTemplate"] = json!("<index>.bus-voltage");
            }
            "family" => results[index]["stageFamily"] = json!("execution"),
            "template" => results[index]["selectorTemplate"] = json!("<index>.monitor"),
            "duplicate" => {
                let duplicate = results[index].clone();
                results.push(duplicate);
            }
            _ => unreachable!(),
        }
        let service = zjudss::application::StudyConfigurationService::new(
            StudyConfigurationRepo::new(app.pool.clone()),
            VersionRepo::new(app.pool.clone()),
            DataResourceRepo::new(app.pool.clone()),
            app.state.data_resource_service.clone(),
            app.state.data_mapping_service.clone(),
            Arc::new(snapshot),
        );
        let error = service
            .get(&user, configuration.id)
            .await
            .map(|_| ())
            .expect_err("must reject sequence metadata exceeding its contract");
        assert_eq!(
            error.code(),
            "configuration_stale",
            "{corruption}: {error:?}"
        );
    }
}

#[tokio::test]
async fn sequence_request_json_budget_counts_repeated_dictionary_encoded_text() {
    let app = TestApp::spawn().await;
    let (user, session_id) = session(&app, "sequence-json-budget").await;
    sequence_resource(
        &app,
        &user,
        session_id,
        "sequence_plan",
        sequence_plan_csv(2, 0, 0).as_bytes(),
    )
    .await;
    let repeated_result = "x".repeat(200_000);
    let mut csv = String::from("study_index,result\n");
    for _ in 0..6 {
        csv.push_str(&format!("1,{repeated_result}\n"));
    }
    let request_id =
        sequence_resource(&app, &user, session_id, "sequence_request", csv.as_bytes()).await;
    let download = app
        .state
        .data_resource_service
        .download(&user, &request_id, false)
        .await
        .unwrap();
    let builder =
        parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(download.file)
            .unwrap();
    let uncompressed = builder
        .metadata()
        .row_groups()
        .iter()
        .flat_map(|group| group.columns())
        .map(|column| column.uncompressed_size())
        .sum::<i64>();
    assert!(
        uncompressed < 1024 * 1024,
        "fixture must fit the projected column decode budget"
    );
    let error = prepare_sequence(&app, &user, session_id)
        .await
        .map(|_| ())
        .expect_err("must reject cumulative JSON bytes before interpreting selector text");
    assert_eq!(error.code(), "result_selection_invalid");
    assert!(error.to_string().contains("预算"), "{error:?}");
}
