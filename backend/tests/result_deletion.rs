mod common;

use std::io::Cursor;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use common::TestApp;
use diesel::prelude::*;
use serde_json::{Value, json};
use tower::ServiceExt;
use zjudss::application::{
    AnalysisInput, AnalysisRequest, CandidateDecision, CandidatePurpose, CreateRunRequest,
    CreateScriptRequest, PublishDraftRequest, ScriptSource, UploadFile, UploadSourceKind,
};
use zjudss::db::repositories::{ArtifactDraft, ChartViewDraft, ChartViewRepo};
use zjudss::storage::StageLimits;

async fn create_completed_run(app: &TestApp) -> (zjudss::auth::CurrentUser, String, i32, i32) {
    let user = common::test_user("alice@example.com");
    let cookie = app.login_cookie("alice@example.com").await;
    let session = app
        .state
        .session_repo
        .create(&user.id, "results", 1)
        .await
        .unwrap();
    let staged = app
        .state
        .artifact_service
        .store()
        .stage(Cursor::new(b"id,name\n1,bus\n"), StageLimits::default())
        .unwrap();
    let accepted = app
        .state
        .upload_batch_service
        .accept(
            &user,
            session.id,
            "result-model".into(),
            UploadSourceKind::Upload,
            vec![UploadFile {
                client_file_id: "bus".into(),
                file_name: "bus.csv".into(),
                relative_path: None,
                media_type: Some("text/csv".into()),
                staged,
            }],
        )
        .await
        .unwrap();
    let candidate = &accepted.candidates[0];
    app.state
        .upload_confirmation_service
        .publish_candidates(
            &user,
            accepted.id.parse().unwrap(),
            vec![CandidateDecision {
                candidate_id: candidate.id.clone(),
                purpose: CandidatePurpose::ModelTable,
                selected: true,
                table_name: Some("bus".into()),
                display_name: None,
                alias: None,
            }],
        )
        .await
        .unwrap();
    let draft = app
        .state
        .version_service
        .workspace(&user, session.id)
        .await
        .unwrap()
        .draft
        .unwrap()
        .draft;
    let _version = app
        .state
        .version_service
        .publish(
            &user,
            session.id,
            PublishDraftRequest {
                expected_draft_id: draft.id,
                expected_draft_revision: draft.revision,
                client_publish_id: "result-version".into(),
                description: None,
            },
        )
        .await
        .unwrap();
    let script = app
        .state
        .script_service
        .create(
            &user,
            session.id,
            CreateScriptRequest {
                name: "result.rss".into(),
                content: "result = bus".into(),
                source: ScriptSource::Upload,
                agent_bundle_version: None,
                agent_skill_refs: vec![],
                study_plan: None,
            },
        )
        .await
        .unwrap();
    let response = app
        .router
        .clone()
        .oneshot(
            Request::post(format!("/api/scripts/{}/runs", script.id))
                .header("cookie", &cookie)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "clientRunId": "result-run"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    let run_id = body["run"]["id"].as_str().unwrap().parse::<i32>().unwrap();
    let dataset_id = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let datasets = app.state.run_service.datasets(&user, run_id).await.unwrap();
            if let Some(dataset) = datasets.first() {
                break dataset.id;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    (user, cookie, run_id, dataset_id)
}

async fn request(
    app: &TestApp,
    cookie: &str,
    method: &str,
    path: String,
) -> axum::response::Response {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("cookie", cookie)
        .body(Body::empty())
        .unwrap();
    app.router.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn deleting_one_result_hides_content_releases_quota_and_keeps_run() {
    let app = TestApp::spawn().await;
    let (user, cookie, run_id, dataset_id) = create_completed_run(&app).await;
    let foreign_cookie = app.login_cookie("bob@example.com").await;
    for suffix in ["", "/rows"] {
        assert_eq!(
            request(
                &app,
                &foreign_cookie,
                "GET",
                format!("/api/datasets/{dataset_id}{suffix}"),
            )
            .await
            .status(),
            StatusCode::NOT_FOUND,
        );
    }
    let before = app
        .state
        .artifact_service
        .get_usage(user.storage_scope_id)
        .await
        .unwrap();

    let deleted = request(
        &app,
        &cookie,
        "DELETE",
        format!("/api/datasets/{dataset_id}"),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let payload: Value =
        serde_json::from_slice(&to_bytes(deleted.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(payload["datasetId"], dataset_id.to_string());
    assert!(payload["tombstone"]["deletedAt"].is_string());

    for suffix in ["", "/rows", "/download"] {
        let response = request(
            &app,
            &cookie,
            "GET",
            format!("/api/datasets/{dataset_id}{suffix}"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    assert!(
        app.state
            .run_service
            .datasets(&user, run_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        app.state.run_service.find(&user, run_id).await.unwrap().id,
        run_id
    );
    let after = app
        .state
        .artifact_service
        .get_usage(user.storage_scope_id)
        .await
        .unwrap();
    assert!(after.used_artifacts < before.used_artifacts);
    assert!(after.used_bytes < before.used_bytes);

    let messages = app
        .state
        .message_repo
        .list_by_session(
            &user.id,
            app.state
                .run_service
                .find(&user, run_id)
                .await
                .unwrap()
                .session_id,
        )
        .await
        .unwrap();
    assert!(messages.iter().any(|message| message.role == "assistant"
        && message.content.contains("结果数据集")
        && message.content.contains("已删除")));
}

#[tokio::test]
async fn terminal_run_deletion_requires_preview_and_tombstones_all_direct_results() {
    let app = TestApp::spawn().await;
    let (_user, cookie, run_id, dataset_id) = create_completed_run(&app).await;

    let preview = request(
        &app,
        &cookie,
        "POST",
        format!("/api/runs/{run_id}/deletion-preview"),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::OK);
    let preview: Value =
        serde_json::from_slice(&to_bytes(preview.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(preview["resultCount"], 1);
    assert_eq!(preview["resultIds"][0], dataset_id);
    let token = preview["impactToken"].as_str().unwrap();

    let deleted = request(
        &app,
        &cookie,
        "DELETE",
        format!("/api/runs/{run_id}?impactToken={token}"),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    for path in [
        format!("/api/runs/{run_id}"),
        format!("/api/runs/{run_id}/datasets"),
        format!("/api/datasets/{dataset_id}"),
    ] {
        assert_eq!(
            request(&app, &cookie, "GET", path).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        request(
            &app,
            &cookie,
            "DELETE",
            format!("/api/runs/{run_id}?impactToken={token}"),
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn busy_results_are_protected_and_materialized_descendants_keep_tombstone_lineage() {
    let app = TestApp::spawn().await;
    let (user, cookie, run_id, source_id) = create_completed_run(&app).await;
    let run = app.state.run_service.find(&user, run_id).await.unwrap();
    let source = app
        .state
        .dataset_service
        .metadata(&user, source_id)
        .await
        .unwrap();

    let analysis_id = {
        let mut conn = app.pool.get().unwrap();
        diesel::sql_query("INSERT INTO result_analysis_runs(session_id,intent_json,script_artifact_id,status,stage,agent_bundle_version,agent_skill_refs_json,engine_contract_version,engine_resource_snapshot_id,created_at_ms) SELECT session_id,'{}',script_artifact_id,'pending','queued','test','[]',engine_contract_version,(SELECT id FROM engine_resource_snapshots LIMIT 1),created_at_ms FROM simulation_runs WHERE id=?1")
            .bind::<diesel::sql_types::Integer,_>(run_id)
            .execute(&mut conn).unwrap();
        let id: i32 = diesel::select(diesel::dsl::sql::<diesel::sql_types::Integer>(
            "last_insert_rowid()",
        ))
        .get_result(&mut conn)
        .unwrap();
        diesel::sql_query("INSERT INTO result_analysis_inputs(analysis_run_id,source_kind,dataset_id,alias,ordinal,source_name,source_schema_json,source_schema_hash,source_content_hash,source_producer_json) VALUES(?1,'dataset',?2,'source',0,?3,?4,?5,?5,?6)")
            .bind::<diesel::sql_types::Integer,_>(id)
            .bind::<diesel::sql_types::Integer,_>(source_id)
            .bind::<diesel::sql_types::Text,_>(&source.name)
            .bind::<diesel::sql_types::Text,_>(serde_json::to_string(&source.columns).unwrap())
            .bind::<diesel::sql_types::Text,_>(&source.schema_hash)
            .bind::<diesel::sql_types::Text,_>(json!({"runId":run_id.to_string()}).to_string())
            .execute(&mut conn).unwrap();
        id
    };
    let run_preview = request(
        &app,
        &cookie,
        "POST",
        format!("/api/runs/{run_id}/deletion-preview"),
    )
    .await;
    assert_eq!(run_preview.status(), StatusCode::OK);
    let run_preview: Value = serde_json::from_slice(
        &to_bytes(run_preview.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    let run_delete = request(
        &app,
        &cookie,
        "DELETE",
        format!(
            "/api/runs/{run_id}?impactToken={}",
            run_preview["impactToken"].as_str().unwrap()
        ),
    )
    .await;
    assert_eq!(run_delete.status(), StatusCode::CONFLICT);
    let run_delete: Value =
        serde_json::from_slice(&to_bytes(run_delete.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(run_delete["code"], "result_busy");
    let busy = request(
        &app,
        &cookie,
        "DELETE",
        format!("/api/datasets/{source_id}"),
    )
    .await;
    assert_eq!(busy.status(), StatusCode::CONFLICT);
    let busy_body: Value =
        serde_json::from_slice(&to_bytes(busy.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(busy_body["code"], "result_busy");

    let derived_id = {
        let mut conn = app.pool.get().unwrap();
        diesel::sql_query("UPDATE result_analysis_runs SET status='succeeded',stage='present',finished_at_ms=created_at_ms WHERE id=?1")
            .bind::<diesel::sql_types::Integer,_>(analysis_id)
            .execute(&mut conn).unwrap();
        diesel::sql_query("UPDATE storage_scope_artifacts SET ref_count=ref_count+1 WHERE storage_scope_id=?1 AND artifact_id=(SELECT artifact_id FROM result_datasets WHERE id=?2)")
            .bind::<diesel::sql_types::Integer,_>(user.storage_scope_id)
            .bind::<diesel::sql_types::Integer,_>(source_id)
            .execute(&mut conn).unwrap();
        diesel::sql_query("INSERT INTO result_datasets(analysis_run_id,artifact_id,result_name,schema_json,schema_hash,row_count,size_bytes,created_at_ms) SELECT ?1,artifact_id,'derived',schema_json,schema_hash,row_count,size_bytes,created_at_ms FROM result_datasets WHERE id=?2")
            .bind::<diesel::sql_types::Integer,_>(analysis_id)
            .bind::<diesel::sql_types::Integer,_>(source_id)
            .execute(&mut conn).unwrap();
        let derived: i32 = diesel::select(diesel::dsl::sql::<diesel::sql_types::Integer>(
            "last_insert_rowid()",
        ))
        .get_result(&mut conn)
        .unwrap();
        diesel::sql_query("INSERT INTO dataset_lineage_snapshots(derived_dataset_id,source_kind,source_dataset_id,source_name,source_schema_json,source_schema_hash,source_content_hash,source_producer_json,created_at_ms) VALUES(?1,'dataset',?2,?3,?4,?5,?5,?6,1)")
            .bind::<diesel::sql_types::Integer,_>(derived)
            .bind::<diesel::sql_types::Integer,_>(source_id)
            .bind::<diesel::sql_types::Text,_>(&source.name)
            .bind::<diesel::sql_types::Text,_>(serde_json::to_string(&source.columns).unwrap())
            .bind::<diesel::sql_types::Text,_>(&source.schema_hash)
            .bind::<diesel::sql_types::Text,_>(json!({"runId":run_id.to_string()}).to_string())
            .execute(&mut conn).unwrap();
        derived
    };

    assert_eq!(
        request(
            &app,
            &cookie,
            "DELETE",
            format!("/api/datasets/{source_id}")
        )
        .await
        .status(),
        StatusCode::OK
    );
    let derived = request(&app, &cookie, "GET", format!("/api/datasets/{derived_id}")).await;
    assert_eq!(derived.status(), StatusCode::OK);
    let derived: Value =
        serde_json::from_slice(&to_bytes(derived.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(
        derived["lineage"][0]["sourceDatasetId"],
        source_id.to_string()
    );
    assert_eq!(derived["lineage"][0]["deleted"], true);
    assert_eq!(derived["lineage"][0]["name"], source.name);
    assert_eq!(
        derived["lineage"][0]["schema"],
        serde_json::to_value(&source.columns).unwrap()
    );
    assert_eq!(derived["lineage"][0]["schemaHash"], source.schema_hash);
    assert_eq!(derived["lineage"][0]["contentHash"], source.schema_hash);
    assert_eq!(
        derived["lineage"][0]["producer"]["runId"],
        run_id.to_string()
    );
    assert!(derived["lineage"][0]["tombstone"].is_object());

    let new_analysis = app
        .state
        .analysis_service
        .run(zjudss::application::AnalysisRequest {
            principal: user,
            session_id: run.session_id,
            request_message_id: None,
            intent: json!({}),
            script: "result = limit(1, source);".into(),
            inputs: vec![zjudss::application::AnalysisInput {
                source: zjudss::application::AnalysisInputSource::DatasetId(source_id),
                alias: "source".into(),
            }],
            expected_outputs: vec!["result".into()],
            skill_refs: vec![],
        })
        .await
        .unwrap_err();
    assert_eq!(new_analysis.code, "analysis_input_not_found");
}

#[tokio::test]
async fn nonterminal_run_cannot_create_a_deletion_preview() {
    let app = TestApp::spawn().await;
    let (_user, cookie, run_id, _dataset_id) = create_completed_run(&app).await;
    let mut conn = app.pool.get().unwrap();
    diesel::sql_query(
        "UPDATE simulation_runs SET status='running',stage='run',finished_at_ms=NULL WHERE id=?1",
    )
    .bind::<diesel::sql_types::Integer, _>(run_id)
    .execute(&mut conn)
    .unwrap();
    drop(conn);
    let response = request(
        &app,
        &cookie,
        "POST",
        format!("/api/runs/{run_id}/deletion-preview"),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(body["code"], "run_busy");
}

#[tokio::test]
async fn analysis_views_and_run_comparisons_use_snapshots_and_materialized_outputs() {
    let app = TestApp::spawn().await;
    let (user, cookie, baseline_run_id, source_id) = create_completed_run(&app).await;
    let baseline = app
        .state
        .run_service
        .find(&user, baseline_run_id)
        .await
        .unwrap();

    let analysis = app
        .state
        .analysis_service
        .run(AnalysisRequest {
            principal: user.clone(),
            session_id: baseline.session_id,
            request_message_id: None,
            intent: json!({"goal":"derive a stable result"}),
            script: "result = limit(1, source);".into(),
            inputs: vec![AnalysisInput {
                source: zjudss::application::AnalysisInputSource::DatasetId(source_id),
                alias: "source".into(),
            }],
            expected_outputs: vec!["result".into()],
            skill_refs: vec![json!({"id":"result-analysis","version":"3"})],
        })
        .await
        .unwrap();
    assert_eq!(analysis.run.status, "succeeded");
    let derived = app
        .state
        .dataset_service
        .metadata(&user, analysis.datasets[0].id)
        .await
        .unwrap();
    assert_eq!(
        derived.lineage[0].source_dataset_id,
        Some(source_id.to_string())
    );
    assert!(!derived.lineage[0].deleted);

    let chart_repo = ChartViewRepo::new(app.pool.clone());
    let plot_hash = "6".repeat(64);
    let view = chart_repo
        .publish(
            &user.id,
            ChartViewDraft {
                source_dataset_id: source_id,
                client_operation_id: "source-line-op".into(),
                request_hash: "request".into(),
                name: "source line".into(),
                kind: "line".into(),
                config_json: "{}".into(),
                config_hash: "7".repeat(64),
                chart_contract_version: "chart-model-v1".into(),
                diagnostics_json: "{}".into(),
                plot_schema_json: "[]".into(),
                plot_schema_hash: "8".repeat(64),
                plot_content_hash: plot_hash.clone(),
                row_count: 2,
                point_count: 2,
                size_bytes: 1,
                created_at_ms: 1,
                artifact: ArtifactDraft {
                    sha256: plot_hash,
                    size_bytes: 1,
                    storage_path: "objects/chart-test".into(),
                    format: "parquet".into(),
                    media_type: Some("application/vnd.apache.parquet".into()),
                    created_at_ms: 1,
                },
            },
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(
        request(
            &app,
            &cookie,
            "DELETE",
            format!("/api/datasets/{source_id}")
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert!(
        chart_repo
            .find(&user.id, view.view.id)
            .await
            .unwrap()
            .source_deleted
    );
    let derived_after_delete = app
        .state
        .dataset_service
        .metadata(&user, analysis.datasets[0].id)
        .await
        .unwrap();
    assert!(derived_after_delete.lineage[0].deleted);
    assert!(derived_after_delete.lineage[0].tombstone.is_some());

    let candidate = app
        .state
        .run_service
        .create(
            &user,
            baseline.script_resource_id.unwrap(),
            CreateRunRequest {
                client_run_id: "comparison-candidate".into(),
            },
        )
        .await
        .unwrap()
        .run;
    let candidate_dataset_id = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let datasets = app
                .state
                .run_service
                .datasets(&user, candidate.id)
                .await
                .unwrap();
            if let Some(dataset) = datasets.first() {
                break dataset.id;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_ne!(candidate_dataset_id, source_id);

    // The deleted baseline cannot be compared; a fresh baseline proves that
    // comparison snapshots reference two immutable runs and publish analysis data.
    let fresh_baseline = app
        .state
        .run_service
        .create(
            &user,
            baseline.script_resource_id.unwrap(),
            CreateRunRequest {
                client_run_id: "comparison-baseline".into(),
            },
        )
        .await
        .unwrap()
        .run;
    let fresh_baseline_dataset_id =
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                if let Some(dataset) = app
                    .state
                    .run_service
                    .datasets(&user, fresh_baseline.id)
                    .await
                    .unwrap()
                    .first()
                {
                    break dataset.id;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    let comparison = app
        .state
        .comparison_service
        .compare(
            &user,
            baseline.session_id,
            fresh_baseline.id,
            candidate.id,
            None,
            vec![json!({"id":"comparison","version":"3"})],
        )
        .await
        .unwrap();
    let (stored, compatibility, outputs) = app
        .state
        .comparison_service
        .find(&user, comparison.id)
        .await
        .unwrap();
    assert_eq!(stored.baseline_run_id, Some(fresh_baseline.id));
    assert_eq!(stored.candidate_run_id, Some(candidate.id));
    assert_eq!(stored.baseline_dataset_id, None);
    assert_eq!(stored.candidate_dataset_id, None);
    assert_eq!(compatibility["resultName"], "result");
    assert_eq!(outputs.len(), 1);

    let dataset_comparison = app
        .state
        .comparison_service
        .compare_datasets(
            &user,
            baseline.session_id,
            fresh_baseline_dataset_id,
            candidate_dataset_id,
            None,
            vec![json!({"id":"comparison","version":"3"})],
        )
        .await
        .unwrap();
    let (stored, compatibility, outputs) = app
        .state
        .comparison_service
        .find(&user, dataset_comparison.id)
        .await
        .unwrap();
    assert_eq!(stored.baseline_run_id, None);
    assert_eq!(stored.candidate_run_id, None);
    assert_eq!(stored.baseline_dataset_id, Some(fresh_baseline_dataset_id));
    assert_eq!(stored.candidate_dataset_id, Some(candidate_dataset_id));
    assert_eq!(compatibility["resultName"], "result");
    assert_eq!(outputs.len(), 1);
    let response = request(
        &app,
        &cookie,
        "GET",
        format!("/api/run-comparisons/{}", dataset_comparison.id),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 1024 * 1024).await.unwrap())
            .unwrap();
    assert_eq!(
        body["baselineDatasetId"],
        fresh_baseline_dataset_id.to_string()
    );
    assert_eq!(body["candidateDatasetId"], candidate_dataset_id.to_string());
    assert_eq!(body["baselineRunId"], Value::Null);
    assert_eq!(body["candidateRunId"], Value::Null);
    let same = app
        .state
        .comparison_service
        .compare_datasets(
            &user,
            baseline.session_id,
            fresh_baseline_dataset_id,
            fresh_baseline_dataset_id,
            None,
            vec![],
        )
        .await
        .unwrap_err();
    assert_eq!(same.code, "comparison_incompatible");

    let token = common::session_deletion_token(&app, baseline.session_id, &cookie).await;
    assert_eq!(
        request(
            &app,
            &cookie,
            "DELETE",
            format!("/api/sessions/{}?impactToken={token}", baseline.session_id),
        )
        .await
        .status(),
        StatusCode::NO_CONTENT
    );
    let usage = app
        .state
        .artifact_service
        .get_usage(user.storage_scope_id)
        .await
        .unwrap();
    assert_eq!(usage.used_artifacts, 0);
    assert_eq!(usage.used_bytes, 0);
}
