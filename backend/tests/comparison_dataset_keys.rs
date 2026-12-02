mod common;

use std::{io::Cursor, sync::Arc};

use arrow_array::{ArrayRef, Float64Array, RecordBatch, StringArray, UInt64Array};
use arrow_schema::{DataType, Field, Schema};
use diesel::prelude::*;
use parquet::{arrow::ArrowWriter, basic::Compression, file::properties::WriterProperties};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zjudss::{
    adapters::{EngineConfig, ProcessEngine},
    application::{ArtifactMetadata, datasets::schema_json_and_hash},
    storage::{ParquetInspector, StageLimits},
};

const SNAPSHOT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

async fn fixture(real_engine: bool) -> (common::TestApp, zjudss::auth::CurrentUser, i32) {
    let builder = common::TestApp::builder();
    let app = if real_engine {
        let binary = std::env::var_os("TENSOREVAL_BIN").expect("set TENSOREVAL_BIN");
        builder
            .engine(Arc::new(ProcessEngine::new(
                EngineConfig::probe(binary.into()).unwrap(),
            )))
            .spawn()
            .await
    } else {
        builder.spawn().await
    };
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "comparison", 1)
        .await
        .unwrap();
    let contract = include_bytes!("fixtures/cosim-result-schemas.json");
    let root = app.data_dir.join("helics-resources").join(SNAPSHOT);
    let relative = "dss/docs/catalog/helics-results.json";
    std::fs::create_dir_all(root.join("source/dss/docs/catalog")).unwrap();
    std::fs::write(root.join("source").join(relative), contract).unwrap();
    std::fs::write(root.join("manifest.json"), json!({
        "id":SNAPSHOT,"engine_contract":"psa-helics-parquet-v1",
        "files": {relative: {"byte_size":contract.len(),"sha256":hex::encode(Sha256::digest(contract))}}
    }).to_string()).unwrap();
    (app, user, session.id)
}

async fn dataset(
    app: &common::TestApp,
    user: &zjudss::auth::CurrentUser,
    session: i32,
    values: [f64; 3],
    phases: [&str; 3],
) -> i32 {
    dataset_with_unit(app, user, session, values, phases, None).await
}

async fn dataset_with_unit(
    app: &common::TestApp,
    user: &zjudss::auth::CurrentUser,
    session: i32,
    values: [f64; 3],
    phases: [&str; 3],
    voltage_unit: Option<&str>,
) -> i32 {
    // Polars HELICS output has nullable physical fields and no unit metadata.
    let fields = vec![
        Field::new("federate_id", DataType::Utf8, true),
        Field::new("tick", DataType::UInt64, true),
        Field::new("time_s", DataType::Float64, true),
        Field::new("bus", DataType::Utf8, true),
        Field::new("phase", DataType::Utf8, true),
        Field::new("v_re_v", DataType::Float64, true),
        Field::new("v_im_v", DataType::Float64, true),
        Field::new("v_mag_v", DataType::Float64, true),
        Field::new("v_angle_deg", DataType::Float64, true),
    ];
    let schema = Arc::new(Schema::new(
        fields
            .into_iter()
            .map(
                |field| match voltage_unit.filter(|_| field.name() == "v_re_v") {
                    Some(unit) => field.with_metadata(std::collections::HashMap::from([(
                        "unit".into(),
                        unit.into(),
                    )])),
                    None => field,
                },
            )
            .collect::<Vec<_>>(),
    ));
    let arrays: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(vec!["dn"; 3])),
        Arc::new(UInt64Array::from(vec![0; 3])),
        Arc::new(Float64Array::from(vec![0.; 3])),
        Arc::new(StringArray::from(vec!["bus1"; 3])),
        Arc::new(StringArray::from(phases.to_vec())),
        Arc::new(Float64Array::from(values.to_vec())),
        Arc::new(Float64Array::from(vec![0.; 3])),
        Arc::new(Float64Array::from(vec![240.; 3])),
        Arc::new(Float64Array::from(vec![0.; 3])),
    ];
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(
        &mut bytes,
        schema.clone(),
        Some(
            WriterProperties::builder()
                .set_compression(Compression::SNAPPY)
                .build(),
        ),
    )
    .unwrap();
    writer
        .write(&RecordBatch::try_new(schema, arrays).unwrap())
        .unwrap();
    writer.close().unwrap();
    let path = app.data_dir.join("comparison-fixture.parquet");
    std::fs::write(&path, &bytes).unwrap();
    let metadata = ParquetInspector::metadata(&path).unwrap();
    let (schema_json, schema_hash) = schema_json_and_hash(&metadata);
    let staged = app
        .state
        .artifact_service
        .store()
        .stage(Cursor::new(bytes), StageLimits::default())
        .unwrap();
    let artifact = app
        .state
        .artifact_service
        .commit(
            user.storage_scope_id,
            staged,
            ArtifactMetadata {
                format: "parquet".into(),
                media_type: None,
            },
        )
        .await
        .unwrap();
    let mut conn = app.pool.get().unwrap();
    diesel::sql_query("INSERT INTO cosim_studies(session_id,template_case_id,helics_snapshot_id,status,revision,intent_json,config_json,created_at_ms,updated_at_ms) VALUES(?1,'fixture',?2,'confirmed',1,'{}','{}',1,1)")
        .bind::<diesel::sql_types::Integer,_>(session).bind::<diesel::sql_types::Text,_>(SNAPSHOT).execute(&mut conn).unwrap();
    let study: i32 = diesel::select(diesel::dsl::sql::<diesel::sql_types::Integer>(
        "last_insert_rowid()",
    ))
    .get_result(&mut conn)
    .unwrap();
    diesel::sql_query("INSERT INTO cosim_runs(session_id,study_id,study_revision,client_run_id,status,stage,helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,created_at_ms,finished_at_ms,input_snapshot_json) VALUES(?1,?2,1,?3,'succeeded','present',?4,?4,'fixture','fixture','fixture',1,1,'{}')")
        .bind::<diesel::sql_types::Integer,_>(session).bind::<diesel::sql_types::Integer,_>(study).bind::<diesel::sql_types::Text,_>(format!("dataset-{study}")).bind::<diesel::sql_types::Text,_>(SNAPSHOT).execute(&mut conn).unwrap();
    let run: i32 = diesel::select(diesel::dsl::sql::<diesel::sql_types::Integer>(
        "last_insert_rowid()",
    ))
    .get_result(&mut conn)
    .unwrap();
    diesel::sql_query("INSERT INTO result_datasets(cosim_run_id,artifact_id,result_name,schema_json,schema_hash,row_count,size_bytes,created_at_ms) VALUES(?1,?2,'bus_voltage',?3,?4,3,?5,1)")
        .bind::<diesel::sql_types::Integer,_>(run).bind::<diesel::sql_types::Integer,_>(artifact.id).bind::<diesel::sql_types::Text,_>(schema_json).bind::<diesel::sql_types::Text,_>(schema_hash).bind::<diesel::sql_types::BigInt,_>(metadata.size_bytes as i64).execute(&mut conn).unwrap();
    diesel::select(diesel::dsl::sql::<diesel::sql_types::Integer>(
        "last_insert_rowid()",
    ))
    .get_result(&mut conn)
    .unwrap()
}

#[tokio::test]
async fn cosim_comparison_uses_frozen_phase_and_tick_identity() {
    let (app, user, session) = fixture(false).await;
    let left = dataset(&app, &user, session, [240., -120., -120.], ["A", "B", "C"]).await;
    let right = dataset(&app, &user, session, [240., -120., -120.], ["A", "B", "C"]).await;
    let comparison = app
        .state
        .comparison_service
        .compare_datasets(&user, session, left, right, None, vec![])
        .await
        .unwrap();
    let (_, facts, _) = app
        .state
        .comparison_service
        .find(&user, comparison.id)
        .await
        .unwrap();
    assert_eq!(facts["baselineSchema"][5]["unit"], "V");
    assert_eq!(facts["baselineSchema"][5]["nullable"], false);
    let stored = app
        .state
        .dataset_service
        .metadata(&user, left)
        .await
        .unwrap();
    assert_eq!(stored.columns[5].unit, None);
    assert!(stored.columns[5].nullable);
    assert_eq!(
        facts["stableKeys"],
        json!(["federate_id", "tick", "bus", "phase"])
    );
}

#[tokio::test]
async fn duplicate_cosim_identity_is_rejected_before_analysis_publication() {
    for duplicate_baseline in [true, false] {
        let (app, user, session) = fixture(false).await;
        let valid = ["A", "B", "C"];
        let duplicate = ["A", "A", "C"];
        let left = dataset(
            &app,
            &user,
            session,
            [240., -120., -120.],
            if duplicate_baseline { duplicate } else { valid },
        )
        .await;
        let right = dataset(
            &app,
            &user,
            session,
            [240., -120., -120.],
            if duplicate_baseline { valid } else { duplicate },
        )
        .await;
        let error = app
            .state
            .comparison_service
            .compare_datasets(&user, session, left, right, None, vec![])
            .await
            .unwrap_err();
        assert_eq!(error.code, "comparison_incompatible");
        let mut conn = app.pool.get().unwrap();
        let count: i64 = diesel::select(diesel::dsl::sql::<diesel::sql_types::BigInt>(
            "(SELECT count(*) FROM result_analysis_runs)",
        ))
        .get_result(&mut conn)
        .unwrap();
        assert_eq!(count, 0);
    }
}

#[tokio::test]
#[cfg(feature = "release-test")]
async fn real_engine_three_phase_identity_and_single_phase_delta() {
    let (app, user, session) = fixture(true).await;
    let left = dataset(&app, &user, session, [240., -120., -121.], ["A", "B", "C"]).await;
    for (values, expected) in [
        ([240., -120., -121.], [0., 0., 0.]),
        ([240., -115., -121.], [0., 5., 0.]),
    ] {
        let right = dataset(
            &app,
            &user,
            session,
            [values[2], values[1], values[0]],
            ["C", "B", "A"],
        )
        .await;
        let comparison = app
            .state
            .comparison_service
            .compare_datasets(&user, session, left, right, None, vec![])
            .await
            .unwrap();
        let (_, _, outputs) = app
            .state
            .comparison_service
            .find(&user, comparison.id)
            .await
            .unwrap();
        assert_eq!(outputs[0].row_count, 3);
        let page = app
            .state
            .dataset_service
            .page(
                &user,
                outputs[0].id,
                Some(100),
                None,
                &[
                    "phase".into(),
                    "delta_v_re_v".into(),
                    "delta_v_im_v".into(),
                    "delta_v_mag_v".into(),
                    "delta_v_angle_deg".into(),
                    "delta_time_s".into(),
                ],
            )
            .await
            .unwrap();
        let mut rows = page
            .rows
            .into_iter()
            .map(|row| Value::Object(page.columns.iter().cloned().zip(row).collect()))
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| a["phase"].as_str().cmp(&b["phase"].as_str()));
        assert_eq!(
            rows,
            vec![
                json!({"phase":"A","delta_v_re_v":expected[0],"delta_v_im_v":0.0,"delta_v_mag_v":0.0,"delta_v_angle_deg":0.0,"delta_time_s":0.0}),
                json!({"phase":"B","delta_v_re_v":expected[1],"delta_v_im_v":0.0,"delta_v_mag_v":0.0,"delta_v_angle_deg":0.0,"delta_time_s":0.0}),
                json!({"phase":"C","delta_v_re_v":expected[2],"delta_v_im_v":0.0,"delta_v_mag_v":0.0,"delta_v_angle_deg":0.0,"delta_time_s":0.0}),
            ]
        );
    }
}

#[tokio::test]
async fn missing_frozen_cosim_identity_fails_closed() {
    let (app, user, session) = fixture(false).await;
    let left = dataset(&app, &user, session, [240., -120., -121.], ["A", "B", "C"]).await;
    let right = dataset(&app, &user, session, [240., -120., -121.], ["A", "B", "C"]).await;
    std::fs::remove_file(
        app.data_dir
            .join("helics-resources")
            .join(SNAPSHOT)
            .join("source/dss/docs/catalog/helics-results.json"),
    )
    .unwrap();
    let error = app
        .state
        .comparison_service
        .compare_datasets(&user, session, left, right, None, vec![])
        .await
        .unwrap_err();
    assert_eq!(error.code, "comparison_incompatible");
}

#[tokio::test]
async fn cosim_comparison_does_not_expose_datasets_from_another_session_or_user() {
    let (app, user, session) = fixture(false).await;
    let other_session = app
        .state
        .session_repo
        .create(&user.id, "other", 1)
        .await
        .unwrap();
    let left = dataset(&app, &user, session, [240., -120., -121.], ["A", "B", "C"]).await;
    let right = dataset(
        &app,
        &user,
        other_session.id,
        [240., -120., -121.],
        ["A", "B", "C"],
    )
    .await;
    for principal in [user, common::test_user("bob@example.com")] {
        let error = app
            .state
            .comparison_service
            .compare_datasets(&principal, session, left, right, None, vec![])
            .await
            .unwrap_err();
        assert_eq!(error.code, "not_found");
    }
}

#[tokio::test]
async fn explicit_physical_unit_conflict_is_incompatible() {
    let (app, user, session) = fixture(false).await;
    let left = dataset_with_unit(
        &app,
        &user,
        session,
        [240., -120., -121.],
        ["A", "B", "C"],
        Some("kV"),
    )
    .await;
    let right = dataset(&app, &user, session, [240., -120., -121.], ["A", "B", "C"]).await;
    let error = app
        .state
        .comparison_service
        .compare_datasets(&user, session, left, right, None, vec![])
        .await
        .unwrap_err();
    assert_eq!(error.code, "comparison_incompatible");
}

#[tokio::test]
async fn missing_physical_units_do_not_hide_conflicting_frozen_units() {
    let (app, user, session) = fixture(false).await;
    let left = dataset(&app, &user, session, [240., -120., -121.], ["A", "B", "C"]).await;
    let right = dataset(&app, &user, session, [240., -120., -121.], ["A", "B", "C"]).await;
    let snapshot = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let mut contract: Value =
        serde_json::from_slice(include_bytes!("fixtures/cosim-result-schemas.json")).unwrap();
    contract["results"][0]["columns"][5]["unit"] = json!("kV");
    let bytes = serde_json::to_vec(&contract).unwrap();
    let root = app.data_dir.join("helics-resources").join(snapshot);
    let relative = "dss/docs/catalog/helics-results.json";
    std::fs::create_dir_all(root.join("source/dss/docs/catalog")).unwrap();
    std::fs::write(root.join("source").join(relative), &bytes).unwrap();
    std::fs::write(root.join("manifest.json"), json!({"id":snapshot,"engine_contract":"psa-helics-parquet-v1","files":{relative:{"byte_size":bytes.len(),"sha256":hex::encode(Sha256::digest(&bytes))}}}).to_string()).unwrap();
    let mut conn = app.pool.get().unwrap();
    diesel::sql_query("UPDATE cosim_runs SET helics_snapshot_id=?1 WHERE id=(SELECT cosim_run_id FROM result_datasets WHERE id=?2)")
        .bind::<diesel::sql_types::Text,_>(snapshot).bind::<diesel::sql_types::Integer,_>(right).execute(&mut conn).unwrap();
    drop(conn);
    let error = app
        .state
        .comparison_service
        .compare_datasets(&user, session, left, right, None, vec![])
        .await
        .unwrap_err();
    assert_eq!(error.code, "comparison_incompatible");
}
