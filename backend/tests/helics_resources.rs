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

    fn docs(&self) -> PathBuf {
        self.sparrowzz().join("dss/docs")
    }

    fn write_docs(&self) {
        let docs = self.docs();
        fs::create_dir_all(docs.join("catalog")).unwrap();
        let index_md = "# PSA HELICS 应用 API\n\n[//]: # (docs-overview)\n## Docs Overview\n\n应用合同与运行说明。\n";
        let api_md = "# API\n\n[//]: # (api-capabilities)\n## capabilities\n\n输出引擎能力。\n";
        fs::write(docs.join("helics.md"), index_md).unwrap();
        fs::write(docs.join("helics-api-reference.md"), api_md).unwrap();
        let sections = json!([
            {"id":"docs.overview","title":"Docs Overview","file":"helics.md","anchor":"docs-overview","summary":"入口"},
            {"id":"api.capabilities","title":"capabilities","file":"helics-api-reference.md","anchor":"api-capabilities","summary":"能力"}
        ]);
        fs::write(
            docs.join("catalog/helics-document_index.json"),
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
            docs.join("catalog/helics-engine.json"),
            serde_json::to_vec_pretty(&engine).unwrap(),
        )
        .unwrap();
        let files = vec![
            docs_file(&docs, "helics.md"),
            docs_file(&docs, "helics-api-reference.md"),
            docs_file(&docs, "catalog/helics-document_index.json"),
            docs_file(&docs, "catalog/helics-engine.json"),
        ];
        fs::write(
            docs.join("catalog/helics-manifest.json"),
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
        fs::write(
            case.join("case.toml"),
            "case_id = \"x\"\nvariant = \"one_mg\"\n",
        )
        .unwrap();
        fs::create_dir_all(case.join("assets")).unwrap();
        fs::write(case.join("assets/manifest.json"), serde_json::to_vec(&json!({
            "scenario": {"tick_count":61,"step_s":60.0,"microgrids":[
                {"id":"mg1","pcc_bus":"824","pcc_low_bus":"pcc_mg1","interface_zb_r":0.01,"interface_zb_x":0.03},
                {"id":"mg2","pcc_bus":"834","pcc_low_bus":"pcc_mg2","interface_zb_r":0.01,"interface_zb_x":0.03},
                {"id":"mg3","pcc_bus":"848","pcc_low_bus":"pcc_mg3","interface_zb_r":0.01,"interface_zb_x":0.03}]},
            "variants":[{"id":"one_mg","partition":[{"id":"dn"},{"id":"mg1"}]}]
        })).unwrap()).unwrap();
        fs::write(case.join("provenance.json"), "{\"source\":\"test\"}\n").unwrap();
        fs::write(case.join("configs/role.toml"), "schema_version = 1\n").unwrap();
        let files = vec![
            case_file(&case, "case.toml"),
            case_file(&case, "provenance.json"),
            case_file(&case, "configs/role.toml"),
            case_file(&case, "assets/manifest.json"),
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

fn rewrite_docs_file(docs: &Path, relative: &str, bytes: &[u8]) {
    fs::write(docs.join(relative), bytes).unwrap();
    let manifest_path = docs.join("catalog/helics-manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    let entry = manifest["files"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|file| file["path"] == relative)
        .unwrap_or_else(|| panic!("missing docs file {relative}"));
    entry["byte_size"] = json!(bytes.len());
    entry["sha256"] = json!(hash(bytes));
    fs::write(manifest_path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
}

fn case_file(root: &Path, relative: &str) -> Value {
    let bytes = fs::read(root.join(relative)).unwrap();
    json!({"path":relative,"byte_size":bytes.len(),"sha256":hash(&bytes),"purpose":"data","schema":null})
}

#[test]
fn loads_docs_cases_searches_and_publishes() {
    let fixture = Fixture::new("load");
    let mut snapshot =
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
fn selected_variant_excludes_unselected_microgrid_pccs() {
    let fixture = Fixture::new("variant");
    let snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    let case = &snapshot.cases[0];
    assert_eq!(case.networks, ["dn", "mg1"]);
    assert_eq!(case.microgrids, ["mg1"], "全局场景中的其他变体不能混入模板");
    assert_eq!(case.pcc_defaults.len(), 1);
    assert_eq!(case.pcc_defaults[0].microgrid, "mg1");
    assert_eq!(
        case.pcc_defaults[0].microgrid_bus, "650",
        "旧资产应使用微网实际默认连接点"
    );
}

#[test]
fn explicit_microgrid_connection_bus_overrides_legacy_default() {
    let fixture = Fixture::new("explicit-microgrid-bus");
    let case = fixture.helics().join("case_a");
    let path = case.join("assets/manifest.json");
    let mut assets: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assets["scenario"]["microgrids"][0]["microgrid_bus"] = json!("632");
    fs::write(&path, serde_json::to_vec(&assets).unwrap()).unwrap();
    let manifest_path = case.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["files"][3] = case_file(&case, "assets/manifest.json");
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    fixture.write_catalog(&["case_a"]);
    let snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    assert_eq!(snapshot.cases[0].pcc_defaults[0].microgrid_bus, "632");
}

#[test]
fn published_snapshot_survives_source_removal() {
    let fixture = Fixture::new("immutable");
    let mut snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    let data = fixture.root.join("data");
    let identity = snapshot.id.clone();
    let path = snapshot.publish(&data).unwrap();
    fs::remove_dir_all(fixture.sparrowzz()).unwrap();
    assert!(path.is_file());
    assert!(snapshot.root.starts_with(&data), "发布后必须使用冻结副本");
    assert!(snapshot.cases[0].root.join("case.toml").is_file());
    assert!(
        snapshot
            .docs_root
            .join("catalog/helics-engine.json")
            .is_file()
    );
    assert_eq!(snapshot.id, identity);
    assert!(
        snapshot
            .read("api.capabilities", 1024)
            .unwrap()
            .1
            .contains("输出引擎能力")
    );
    let frozen_sparrowzz = snapshot.root.parent().unwrap().parent().unwrap();
    let restored = HelicsResourceSnapshot::load(frozen_sparrowzz, &fixture.capabilities).unwrap();
    assert_eq!(restored.id, identity);
    assert_eq!(restored.cases, snapshot.cases);
    assert_eq!(restored.sections, snapshot.sections);
}

#[test]
fn changed_source_cannot_be_published_under_old_identity() {
    let fixture = Fixture::new("source-changed");
    let mut snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    fs::write(
        snapshot.cases[0].root.join("configs/role.toml"),
        "changed = true\n",
    )
    .unwrap();
    assert!(
        snapshot.publish(&fixture.root.join("data")).is_err(),
        "旧身份不能发布变化后的内容"
    );
}

#[test]
fn unknown_variant_fails_instead_of_using_first_variant() {
    let fixture = Fixture::new("unknown-variant");
    let case = fixture.helics().join("case_a");
    fs::write(case.join("case.toml"), "variant = \"missing\"\n").unwrap();
    let path = case.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["files"][0] = case_file(&case, "case.toml");
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    fixture.write_catalog(&["case_a"]);
    let error = HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities)
        .expect_err("未知变体不能回退到首个变体");
    assert_eq!(error.code(), "helics_case_invalid");
}

#[test]
fn published_snapshot_reuse_verifies_bytes_and_path_closure() {
    let fixture = Fixture::new("reuse");
    let data = fixture.root.join("data");
    let mut first =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    let path = first.publish(&data).unwrap();
    let mut second =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    assert_eq!(second.publish(&data).unwrap(), path);
    let mut from_source =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    fs::write(
        first.cases[0].root.join("configs/role.toml"),
        "tampered = true\n",
    )
    .unwrap();
    assert!(
        from_source.publish(&data).is_err(),
        "已有快照内容损坏时必须拒绝复用"
    );
}

#[test]
fn published_snapshot_reuse_rejects_undeclared_files() {
    let fixture = Fixture::new("reuse-closure");
    let data = fixture.root.join("data");
    let mut first =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    first.publish(&data).unwrap();
    let mut second =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    fs::write(
        first.cases[0].root.join("unexpected.toml"),
        "unexpected = true\n",
    )
    .unwrap();
    assert!(
        second.publish(&data).is_err(),
        "已有发布目录必须保持完整文件闭包"
    );
}

#[cfg(unix)]
#[test]
fn changed_source_symlink_cannot_be_published() {
    let fixture = Fixture::new("source-symlink");
    let mut snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    let path = snapshot.cases[0].root.join("configs/role.toml");
    let copy = fixture.root.join("role-copy.toml");
    fs::copy(&path, &copy).unwrap();
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(copy, path).unwrap();
    assert!(
        snapshot.publish(&fixture.root.join("data")).is_err(),
        "同字节符号链接也必须拒绝"
    );
}

#[test]
fn changed_source_identity_files_cannot_be_published() {
    for relative in [
        "dss/helics/catalog.json",
        "dss/docs/catalog/helics-manifest.json",
        "dss/helics/case_a/manifest.json",
        "dss/docs/helics.md",
    ] {
        let fixture = Fixture::new("source-identity");
        let mut snapshot =
            HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
        fs::write(fixture.sparrowzz().join(relative), "changed\n").unwrap();
        assert!(
            snapshot.publish(&fixture.root.join("data")).is_err(),
            "身份或依赖变化必须拒绝：{relative}"
        );
    }
}

#[test]
fn published_snapshot_metadata_tamper_cannot_be_reused() {
    let fixture = Fixture::new("metadata-tamper");
    let data = fixture.root.join("data");
    let mut first =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    let path = first.publish(&data).unwrap();
    fs::write(path, "{}\n").unwrap();
    let mut second =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    assert!(
        second.publish(&data).is_err(),
        "已发布机器身份不可被覆盖或盲信"
    );
}

#[cfg(unix)]
#[test]
fn published_snapshot_symlink_cannot_be_reused() {
    let fixture = Fixture::new("reuse-symlink");
    let data = fixture.root.join("data");
    let mut first =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    first.publish(&data).unwrap();
    let frozen = first.cases[0].root.join("configs/role.toml");
    fs::remove_file(&frozen).unwrap();
    std::os::unix::fs::symlink(fixture.helics().join("case_a/configs/role.toml"), frozen).unwrap();
    let mut second =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    assert!(
        second.publish(&data).is_err(),
        "同字节发布副本也不能使用符号链接"
    );
}

#[test]
fn missing_doc_or_hash_fails() {
    let fixture = Fixture::new("hash");
    fs::write(fixture.docs().join("helics.md"), "tampered\n").unwrap();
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
fn native_example_inventory_does_not_publish_additional_templates() {
    let fixture = Fixture::new("native-examples");
    let original =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    let root = fixture.helics();
    fs::create_dir_all(root.join("ev_grid_control/managed")).unwrap();
    fs::create_dir_all(root.join("tools")).unwrap();
    fs::write(
        root.join("ev_grid_control/managed/case.toml"),
        "native example",
    )
    .unwrap();
    fs::write(root.join("ev_grid_control/expected.json"), "{}").unwrap();
    fs::write(
        root.join("examples.json"),
        serde_json::to_vec(&json!({
            "schema_id":"psa-helics.examples", "schema_version":1,
            "support_dirs":["tools"], "support_files":["ev_grid_control/expected.json"],
            "examples":[{"id":"ev_managed", "case_dir":"ev_grid_control/managed"}]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    assert_eq!(snapshot.id, original.id);
    assert_eq!(snapshot.cases, original.cases);
    snapshot.publish(&fixture.root.join("data")).unwrap();
    assert!(!snapshot.root.join("examples.json").exists());
    assert!(!snapshot.root.join("ev_grid_control").exists());
    assert!(!snapshot.root.join("tools").exists());
    let mut loaded =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    fs::write(root.join("case_a/undeclared.json"), "{}").unwrap();
    assert!(loaded.publish(&fixture.root.join("data")).is_err());
    fs::remove_file(root.join("case_a/undeclared.json")).unwrap();
    fs::create_dir_all(root.join("unregistered")).unwrap();
    assert_eq!(
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities)
            .unwrap_err()
            .code(),
        "helics_catalog_invalid"
    );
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
    let path = fixture.docs().join("catalog/helics-engine.json");
    let mut engine: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    engine["engine_contract"] = json!("psa-helics-parquet-v0");
    fs::write(&path, serde_json::to_vec_pretty(&engine).unwrap()).unwrap();
    let manifest_path = fixture.docs().join("catalog/helics-manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    let bytes = fs::read(&path).unwrap();
    let entry = manifest["files"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|file| file["path"] == "catalog/helics-engine.json")
        .unwrap();
    entry["byte_size"] = json!(bytes.len());
    entry["sha256"] = json!(hash(&bytes));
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

#[cfg(feature = "release-test")]
#[test]
fn real_published_resources_load_with_generated_docs() {
    let sparrowzz = std::env::var_os("SPARROWZZ_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("release_helics_missing:SPARROWZZ_DIR"));
    let binary = std::env::var_os("PSA_HELICS_BIN")
        .map(PathBuf::from)
        .expect("release_helics_missing:PSA_HELICS_BIN");
    let capabilities = HelicsCapabilities::probe(&binary).expect("real HELICS capabilities");
    let snapshot = HelicsResourceSnapshot::load(&sparrowzz, &capabilities).expect("real resources");
    assert!(snapshot.cases.len() >= 2);
    assert!(
        snapshot
            .sections
            .iter()
            .any(|section| section.id == "docs.overview")
    );
    assert!(
        snapshot
            .sections
            .iter()
            .any(|section| section.id.starts_with("result."))
    );
    let ids: Vec<_> = snapshot
        .cases
        .iter()
        .map(|case| case.case_id.as_str())
        .collect();
    assert!(ids.contains(&"ieee34_one_microgrid"));
    assert!(ids.contains(&"ieee34_three_microgrids"));
}
#[test]
fn docs_capabilities_may_be_a_subset_of_the_binary() {
    let fixture = Fixture::new("capability-subset");
    let engine_path = fixture.docs().join("catalog/helics-engine.json");
    let mut engine: Value = serde_json::from_slice(&fs::read(&engine_path).unwrap()).unwrap();
    engine["capabilities"] = json!(["qsts"]);
    engine["output_formats"] = json!([]);
    rewrite_docs_file(
        &fixture.docs(),
        "catalog/helics-engine.json",
        &serde_json::to_vec_pretty(&engine).unwrap(),
    );
    let snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    assert_eq!(snapshot.cases.len(), 1);
}

#[test]
fn undeclared_docs_capability_fails() {
    let fixture = Fixture::new("capability-extra");
    let engine_path = fixture.docs().join("catalog/helics-engine.json");
    let mut engine: Value = serde_json::from_slice(&fs::read(&engine_path).unwrap()).unwrap();
    engine["capabilities"] = json!(["qsts", "unknown_capability"]);
    rewrite_docs_file(
        &fixture.docs(),
        "catalog/helics-engine.json",
        &serde_json::to_vec_pretty(&engine).unwrap(),
    );
    let error = HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities)
        .expect_err("文档能力必须是二进制的子集");
    assert_eq!(error.code(), "helics_docs_contract_mismatch");
}

#[test]
fn shared_docs_outside_manifest_are_ignored_and_not_frozen() {
    let fixture = Fixture::new("shared-docs");
    fs::write(
        fixture.docs().join("aoe.md"),
        "unrelated docs
",
    )
    .unwrap();
    let mut snapshot =
        HelicsResourceSnapshot::load(&fixture.sparrowzz(), &fixture.capabilities).unwrap();
    snapshot.publish(&fixture.root.join("data")).unwrap();
    assert!(!snapshot.docs_root.join("aoe.md").exists());
    assert!(snapshot.docs_root.join("helics.md").is_file());
}
