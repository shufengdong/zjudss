//! Z4：HELICS docs/catalog/案例快照与按需知识回归。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zjudss::adapters::helics::HelicsCapabilities;
use zjudss::engine_resources::HelicsResourceSnapshot;

struct Fixture {
    root: PathBuf,
    capabilities: HelicsCapabilities,
}

impl Fixture {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "zjudss-helics-resources-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let capabilities = capabilities();
        let fixture = Self { root, capabilities };
        fixture.write_docs();
        fixture.write_case("case_a", "qsts");
        fixture.write_catalog(&["case_a"]);
        fixture
    }

    fn sparrowzz(&self) -> PathBuf {
        self.root.join("sparrowzz")
    }

    fn helics(&self) -> PathBuf {
        self.sparrowzz().join("dss/helics")
    }

    fn write_docs(&self) {
        let docs = self.helics().join("docs");
        fs::create_dir_all(docs.join("catalog")).unwrap();
        let index_md = "# PSA HELICS 应用 API\n\n[//]: # (docs-overview)\n## Docs Overview\n\n应用合同与运行说明。\n";
        let api_md = "# API\n\n[//]: # (api-capabilities)\n## capabilities\n\n输出引擎能力。\n";
        fs::write(docs.join("README.md"), index_md).unwrap();
        fs::write(docs.join("api-reference.md"), api_md).unwrap();
        let sections = json!([
            {"id":"docs.overview","title":"Docs Overview","file":"README.md","anchor":"docs-overview","summary":"入口"},
            {"id":"api.capabilities","title":"capabilities","file":"api-reference.md","anchor":"api-capabilities","summary":"能力"}
        ]);
        fs::write(
            docs.join("catalog/document_index.json"),
            serde_json::to_vec_pretty(&json!({
                "schema_id":"psa-helics.docs.index",
                "schema_version":1,
                "sections":sections
            }))
            .unwrap(),
        )
        .unwrap();
        let engine = json!({
            "engine_kind":"psa_helics",
            "engine_contract":"psa-helics-parquet-v1",
            "contract_version":1,
            "case_schema":{"id":"psa-helics.case","version":1},
            "helics_version":"3.7.1",
            "capabilities":["qsts","native_helics","parquet"],
            "output_formats":["parquet"],
            "commands":[],
            "studies":[]
        });
        fs::write(
            docs.join("catalog/engine.json"),
            serde_json::to_vec_pretty(&engine).unwrap(),
        )
        .unwrap();
        let files = vec![
            docs_file(&docs, "README.md"),
            docs_file(&docs, "api-reference.md"),
            docs_file(&docs, "catalog/document_index.json"),
            docs_file(&docs, "catalog/engine.json"),
        ];
        fs::write(
            docs.join("catalog/manifest.json"),
            serde_json::to_vec_pretty(&json!({
                "schema_id":"psa-helics.docs",
                "schema_version":1,
                "engine_contract":"psa-helics-parquet-v1",
                "contract_version":1,
                "generated_by":"test",
                "files":files,
                "sections":sections
            }))
            .unwrap(),
        )
        .unwrap();
    }

    fn write_case(&self, case_id: &str, study: &str) {
        let case = self.helics().join(case_id);
        fs::create_dir_all(case.join("configs")).unwrap();
        fs::write(case.join("case.toml"), "case_id = \"x\"\n").unwrap();
        fs::write(case.join("provenance.json"), "{\"source\":\"test\"}\n").unwrap();
        fs::write(case.join("configs/role.toml"), "schema_version = 1\n").unwrap();
        let files = vec![
            case_file(&case, "case.toml"),
            case_file(&case, "provenance.json"),
            case_file(&case, "configs/role.toml"),
        ];
        let manifest = json!({
            "schema_id":"psa-helics.case",
            "schema_version":1,
            "case_id":case_id,
            "study":study,
            "engine_contract":"psa-helics-parquet-v1",
            "required_capabilities":["qsts","native_helics","parquet"],
            "platforms":self.capabilities.platforms,
            "files":files
        });
        fs::write(
            case.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
    }

    fn write_catalog(&self, case_ids: &[&str]) {
        let cases: Vec<Value> = case_ids
            .iter()
            .map(|case_id| {
                let path = self.helics().join(case_id).join("manifest.json");
                let hash = hash(&fs::read(&path).unwrap());
                json!({
                    "case_id":case_id,
                    "study":"qsts",
                    "manifest_sha256":hash,
                    "required_capabilities":["qsts","native_helics","parquet"],
                    "platforms":self.capabilities.platforms,
                    "status":"published"
                })
            })
            .collect();
        fs::write(
            self.helics().join("catalog.json"),
            serde_json::to_vec_pretty(&json!({
                "schema_id":"psa-helics.catalog",
                "schema_version":1,
                "engine_kind":"psa_helics",
                "engine_contract":"psa-helics-parquet-v1",
                "status":"published",
                "cases":cases
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(self.helics().join("README.md"), "# resources\n").unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn capabilities() -> HelicsCapabilities {
    HelicsCapabilities {
        engine_kind: "psa_helics".into(),
        engine_contract: "psa-helics-parquet-v1".into(),
        case_schema: zjudss::adapters::helics::CaseSchema {
            id: "psa-helics.case".into(),
            version: 1,
        },
        helics_version: Some("3.7.1".into()),
        roles: vec![
            "psa_qsts_solver".into(),
            "coordinator".into(),
            "recorder".into(),
        ],
        capabilities: vec!["qsts".into(), "native_helics".into(), "parquet".into()],
        platforms: vec![format!(
            "{}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )],
        output_formats: vec!["parquet".into()],
    }
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn docs_file(root: &Path, relative: &str) -> Value {
    let bytes = fs::read(root.join(relative)).unwrap();
    json!({"path":relative,"byte_size":bytes.len(),"sha256":hash(&bytes)})
}

fn case_file(root: &Path, relative: &str) -> Value {
    let bytes = fs::read(root.join(relative)).unwrap();
    json!({"path":relative,"byte_size":bytes.len(),"sha256":hash(&bytes),"purpose":"data","schema":null})
}

#[test]
fn loads_docs_cases_searches_and_publishes() {
    let fixture = Fixture::new("load");
    let snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).expect("load");
    assert_eq!(snapshot.cases.len(), 1);
    assert_eq!(snapshot.cases[0].case_id, "case_a");
    assert_eq!(snapshot.sections.len(), 2);
    let hits = snapshot.search("capabilities", 1024);
    assert!(hits.iter().any(|hit| hit.section_id == "api.capabilities"));
    let (section, content) = snapshot.read("docs.overview", 100).expect("read");
    assert_eq!(section.id, "docs.overview");
    assert!(content.contains("Docs Overview"));
    let data = fixture.root.join("data");
    let path = snapshot.publish(&data).expect("publish");
    assert!(path.is_file());
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains(&snapshot.id));

    let again =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).expect("reload");
    assert_eq!(again.id, snapshot.id);
}

#[test]
fn missing_doc_or_hash_fails() {
    let fixture = Fixture::new("hash");
    fs::write(fixture.helics().join("docs/README.md"), "tampered\n").unwrap();
    let error = HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities)
        .expect_err("哈希不一致必须失败");
    assert_eq!(error.code(), "helics_docs_hash_mismatch");
}

#[test]
fn docs_is_not_a_case_and_new_case_is_discovered() {
    let fixture = Fixture::new("discover");
    let snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).expect("load");
    assert_eq!(snapshot.cases.len(), 1);
    fixture.write_case("case_b", "qsts");
    fixture.write_catalog(&["case_a", "case_b"]);
    let snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).expect("reload");
    assert_eq!(snapshot.cases.len(), 2);
    assert!(snapshot.cases.iter().any(|case| case.case_id == "case_b"));
}

#[test]
fn catalog_and_directory_must_match_exactly() {
    let fixture = Fixture::new("catalog");
    fs::create_dir_all(fixture.helics().join("ghost")).unwrap();
    fs::write(fixture.helics().join("ghost/manifest.json"), "{}").unwrap();
    let error = HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities)
        .expect_err("未声明案例目录必须失败");
    assert_eq!(error.code(), "helics_catalog_invalid");
}

#[test]
fn engine_contract_mismatch_fails() {
    let fixture = Fixture::new("contract");
    let path = fixture.helics().join("docs/catalog/engine.json");
    let mut engine: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    engine["engine_contract"] = json!("psa-helics-parquet-v0");
    fs::write(&path, serde_json::to_vec_pretty(&engine).unwrap()).unwrap();
    let manifest_path = fixture.helics().join("docs/catalog/manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    let bytes = fs::read(&path).unwrap();
    manifest["files"][3]["byte_size"] = json!(bytes.len());
    manifest["files"][3]["sha256"] = json!(hash(&bytes));
    fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let error = HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities)
        .expect_err("合同不匹配必须失败");
    assert_eq!(error.code(), "helics_docs_contract_mismatch");
}

#[test]
fn case_manifest_hash_mismatch_fails() {
    let fixture = Fixture::new("case-hash");
    let catalog_path = fixture.helics().join("catalog.json");
    let mut catalog: Value = serde_json::from_slice(&fs::read(&catalog_path).unwrap()).unwrap();
    catalog["cases"][0]["manifest_sha256"] = json!("0".repeat(64));
    fs::write(&catalog_path, serde_json::to_vec_pretty(&catalog).unwrap()).unwrap();
    let error = HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities)
        .expect_err("案例哈希不一致必须失败");
    assert_eq!(error.code(), "helics_case_hash_mismatch");
}
