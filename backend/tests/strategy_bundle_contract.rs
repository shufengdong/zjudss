//! Current local AOE package contract, including publication and controlled reads.

mod common;

use std::io::{Cursor, Read, Write};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zjudss::application::{CandidateDecision, CandidatePurpose, UploadFile, UploadSourceKind};
use zjudss::ingestion::{ExtractedTree, is_aoe_strategy_bundle, validate_aoe_bundle};
use zjudss::storage::StageLimits;

const MODEL: &str = "AOE ID,Enabled,AOE name,Trigger Type,Trigger Parameter,Variable Definition,\n70001,TRUE,observe,Event_Drive,,,\n,,,,,,\nAOE ID,event ID,Name,Type,Timeout(ms),Expression,\n70001,1,ready,Condition,0,1,\n";
const POINTS: &str = "kind,element,command,delay_s\nbus_vmag,Bus.b1,false,\n";

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn manifest() -> Value {
    json!({
        "schema": "psa.aoe.strategy.bundle", "schema_version": 1, "policy_version": 1,
        "control_models": [{"path": "model.csv", "sha256": sha(MODEL.as_bytes())}],
        "points": {"path": "observations/points.csv", "sha256": sha(POINTS.as_bytes())},
    })
}

fn tree(manifest: &Value, points: &str) -> (tempfile::TempDir, ExtractedTree) {
    let root = tempfile::tempdir().unwrap();
    let files = [
        ("manifest.json", serde_json::to_vec(manifest).unwrap()),
        ("model.csv", MODEL.as_bytes().to_vec()),
        ("observations/points.csv", points.as_bytes().to_vec()),
    ];
    let mut paths = Vec::new();
    for (relative, body) in files {
        let path = root.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        paths.push((relative.to_string(), path));
    }
    let tree = ExtractedTree::from_files(root.path().to_path_buf(), paths).unwrap();
    (root, tree)
}

#[test]
fn accepts_current_schema_without_case_and_preserves_model_order() {
    let mut manifest = manifest();
    let second = MODEL.replace("70001", "70002");
    manifest["control_models"] = json!([
        {"path": "nested/second.csv", "sha256": sha(second.as_bytes())},
        {"path": "model.csv", "sha256": sha(MODEL.as_bytes())},
    ]);
    let (root, mut tree) = tree(&manifest, POINTS);
    let path = root.path().join("nested/second.csv");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, second).unwrap();
    let other = ExtractedTree::from_files(
        root.path().to_path_buf(),
        [("nested/second.csv".into(), path)],
    )
    .unwrap();
    tree.files.extend(other.files);
    assert!(is_aoe_strategy_bundle(&tree));
    let bundle = validate_aoe_bundle(&tree).unwrap();
    assert_eq!(
        bundle
            .models
            .iter()
            .map(|file| file.path.as_str())
            .collect::<Vec<_>>(),
        ["nested/second.csv", "model.csv"]
    );
    assert_eq!(bundle.files.len(), 3);
    assert!(bundle.case.is_none());
    assert_eq!(bundle.schema_version, 1);
}

#[test]
fn rejects_legacy_models_field_even_when_control_models_is_present() {
    for include_current in [false, true] {
        let mut manifest = manifest();
        let models = manifest["control_models"].clone();
        manifest["models"] = models;
        if !include_current {
            manifest.as_object_mut().unwrap().remove("control_models");
        }
        let (_root, tree) = tree(&manifest, POINTS);
        assert!(is_aoe_strategy_bundle(&tree));
        assert_eq!(
            validate_aoe_bundle(&tree).unwrap_err().code(),
            "strategy_manifest_invalid"
        );
    }
}

#[test]
fn rejects_legacy_schema_names() {
    for schema in ["psa.aoe.strategy.bundle.v1", "psa.aoe.strategy.bundle.v2"] {
        let mut manifest = manifest();
        manifest["schema"] = json!(schema);
        // Keep the legacy v2 layout valid so rejection tests the schema boundary.
        manifest["control_models"][0]["path"] = json!("models/one.csv");
        manifest["case"] = json!({"path":"case.json", "sha256":sha(b"{}")});
        if schema.ends_with(".v1") {
            manifest.as_object_mut().unwrap().remove("schema_version");
            manifest.as_object_mut().unwrap().remove("control_models");
            manifest.as_object_mut().unwrap().remove("points");
            manifest.as_object_mut().unwrap().remove("case");
            manifest["files"] = json!({
                "model.csv": sha(MODEL.as_bytes()), "points.csv": sha(POINTS.as_bytes()), "case.json": sha(b"{}"),
            });
        }
        let (root, mut tree) = tree(&manifest, POINTS);
        let model = tree.files.remove("model.csv").unwrap();
        if schema.ends_with(".v1") {
            tree.files.insert("model.csv".into(), model);
            let points = tree.files.remove("observations/points.csv").unwrap();
            tree.files.insert("points.csv".into(), points);
        } else {
            tree.files.insert("models/one.csv".into(), model);
        }
        let path = root.path().join("case.json");
        std::fs::write(&path, b"{}").unwrap();
        tree.files.extend(
            ExtractedTree::from_files(root.path().into(), [("case.json".into(), path)])
                .unwrap()
                .files,
        );
        assert_eq!(
            validate_aoe_bundle(&tree).unwrap_err().code(),
            "strategy_manifest_invalid"
        );
    }
}

#[test]
fn rejects_unknown_manifest_fields_and_invalid_versions() {
    for target in [
        "root",
        "points",
        "model",
        "case",
        "missing_version",
        "new_version",
        "policy",
    ] {
        let mut manifest = manifest();
        match target {
            "root" => manifest["surprise"] = json!(true),
            "points" => manifest["points"]["surprise"] = json!(true),
            "model" => manifest["control_models"][0]["surprise"] = json!(true),
            "case" => {
                manifest["case"] = json!({"path":"case.json", "sha256":sha(b"{}"), "surprise":true})
            }
            "missing_version" => {
                manifest.as_object_mut().unwrap().remove("schema_version");
            }
            "new_version" => manifest["schema_version"] = json!(2),
            "policy" => manifest["policy_version"] = json!(2),
            _ => unreachable!(),
        }
        let (_root, tree) = tree(&manifest, POINTS);
        assert_eq!(
            validate_aoe_bundle(&tree).unwrap_err().code(),
            "strategy_manifest_invalid",
            "{target}"
        );
    }
}

#[test]
fn rejects_explicit_zero_delay_on_read_only_points() {
    for command in ["false", "0", "no", ""] {
        let points = format!("kind,element,command,delay_s\nbus_vmag,Bus.b1,{command},0\n");
        let mut manifest = manifest();
        manifest["points"]["sha256"] = json!(sha(points.as_bytes()));
        let (_root, tree) = tree(&manifest, &points);
        assert_eq!(
            validate_aoe_bundle(&tree).unwrap_err().code(),
            "strategy_points_invalid"
        );
    }
}

#[test]
fn rejects_uri_declarations_before_file_lookup() {
    let mut manifest = manifest();
    manifest["control_models"][0]["path"] = json!("https:evil.csv");
    let (_root, tree) = tree(&manifest, POINTS);
    assert_eq!(
        validate_aoe_bundle(&tree).unwrap_err().code(),
        "strategy_path_invalid"
    );
}

#[tokio::test]
async fn generated_bundle_omits_unsupplied_case_and_records_schema_version() {
    let app = common::TestApp::spawn().await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "contract", 1)
        .await
        .unwrap();
    let resource = app
        .state
        .data_resource_service
        .publish_strategy_bundle_from_parts(
            &user,
            session.id,
            "Observer".into(),
            "observer".into(),
            vec![("observe.csv".into(), MODEL.into())],
            POINTS.into(),
            None,
        )
        .await
        .unwrap();
    let manifest: Value = serde_json::from_str(
        &app.state
            .data_resource_service
            .read_strategy_file(&user, &resource.id, "manifest")
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["schema"], "psa.aoe.strategy.bundle");
    assert_eq!(manifest["schema_version"], 1);
    assert!(manifest.get("models").is_none());
    assert_eq!(manifest["control_models"][0]["path"], "aoes/observe.csv");
    assert_eq!(
        manifest["control_models"][0]["sha256"],
        sha(MODEL.as_bytes())
    );
    assert_eq!(
        app.state
            .data_resource_service
            .read_strategy_file(&user, &resource.id, "aoes/observe.csv")
            .await
            .unwrap(),
        MODEL
    );
    assert!(manifest.get("case").is_none());
    assert_eq!(resource.schema["schemaVersion"], 1);
    assert!(resource.schema.get("case").is_none());
    let download = app
        .state
        .data_resource_service
        .download(&user, &resource.id, false)
        .await
        .unwrap();
    let mut zip = zip::ZipArchive::new(download.file).unwrap();
    assert!(zip.by_name("case.json").is_err());
    let mut manifest_bytes = Vec::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_end(&mut manifest_bytes)
        .unwrap();
    let saved_manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap();
    assert_eq!(saved_manifest, manifest);
    assert!(zip.by_name("aoes/observe.csv").is_ok());
}

#[tokio::test]
async fn uploaded_bundle_reads_only_declared_models_and_points() {
    let app = common::TestApp::spawn().await;
    let user = common::test_user("alice@example.com");
    let session = app
        .state
        .session_repo
        .create(&user.id, "contract", 1)
        .await
        .unwrap();
    let mut manifest = manifest();
    manifest["case"] = json!({"path":"models/private.csv", "sha256":sha(b"{}")});
    manifest["points"]["path"] = json!("observations//points.csv");
    let second = MODEL.replace("70001", "70002");
    manifest["control_models"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "path": "nested/./second.csv", "sha256": sha(second.as_bytes()),
        }));
    let mut bytes = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut bytes);
        for (name, body) in [
            ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
            ("model.csv", MODEL.as_bytes().to_vec()),
            ("nested/second.csv", second.as_bytes().to_vec()),
            ("observations/points.csv", POINTS.as_bytes().to_vec()),
            ("models/private.csv", b"{}".to_vec()),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&body).unwrap();
        }
        zip.finish().unwrap();
    }
    let staged = app
        .state
        .artifact_service
        .store()
        .stage(Cursor::new(bytes.into_inner()), StageLimits::default())
        .unwrap();
    let batch = app
        .state
        .upload_batch_service
        .accept(
            &user,
            session.id,
            "contract-upload".into(),
            UploadSourceKind::Upload,
            vec![UploadFile {
                client_file_id: "bundle".into(),
                file_name: "bundle.zip".into(),
                relative_path: None,
                media_type: Some("application/zip".into()),
                staged,
            }],
        )
        .await
        .unwrap();
    assert_eq!(batch.candidates.len(), 1);
    assert_eq!(batch.candidates[0].evidence["schemaVersion"], 1);
    let published = app
        .state
        .upload_confirmation_service
        .confirm(
            &user,
            batch.id.parse().unwrap(),
            vec![CandidateDecision {
                candidate_id: batch.candidates[0].id.clone(),
                purpose: CandidatePurpose::DataResource,
                selected: true,
                table_name: None,
                display_name: None,
                alias: Some("uploaded_strategy".into()),
            }],
            None,
            None,
            "contract-confirm",
        )
        .await
        .unwrap();
    let resource = &published.resources[0];
    assert_eq!(resource.schema["schemaVersion"], 1);
    assert_eq!(
        app.state
            .data_resource_service
            .read_strategy_file(&user, &resource.id, "model.csv")
            .await
            .unwrap(),
        MODEL
    );
    assert_eq!(
        app.state
            .data_resource_service
            .read_strategy_file(&user, &resource.id, "points")
            .await
            .unwrap(),
        POINTS
    );
    assert_eq!(
        app.state
            .data_resource_service
            .read_strategy_file(&user, &resource.id, "nested/second.csv")
            .await
            .unwrap(),
        second
    );
    for path in [
        "models/private.csv",
        "../model.csv",
        "models/undeclared.csv",
        "observations/points.csv",
    ] {
        assert!(
            app.state
                .data_resource_service
                .read_strategy_file(&user, &resource.id, path)
                .await
                .is_err(),
            "{path}"
        );
    }
    let foreign = common::test_user("bob@example.com");
    assert!(
        app.state
            .data_resource_service
            .read_strategy_file(&foreign, &resource.id, "manifest")
            .await
            .is_err()
    );
    let download = app
        .state
        .data_resource_service
        .download(&user, &resource.id, false)
        .await
        .unwrap();
    let mut archive = zip::ZipArchive::new(download.file).unwrap();
    let mut body = String::new();
    archive
        .by_name("model.csv")
        .unwrap()
        .read_to_string(&mut body)
        .unwrap();
    assert_eq!(body, MODEL);
}
