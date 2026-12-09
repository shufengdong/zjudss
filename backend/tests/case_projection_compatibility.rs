//! 当前目录的旧动态前缀与 current_facade profile 别名行为。
use std::path::PathBuf;

use serde_json::{Value, json};
use zjudss::engine_resources::EngineResourceRegistry;

struct Fixture {
    _temp: tempfile::TempDir,
    source: PathBuf,
    catalog: Value,
}

fn output(input: &Value) -> Value {
    json!({
        "id":input["id"], "alias":input["alias"], "inputKind":input["inputKind"],
        "schemaRef":input["schemaRef"], "required":input["required"], "position":input["position"],
        "disposition":"facade_input", "targetInput":input["id"]
    })
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("sparrowzz");
        let dir = source.join("dss/docs/catalog");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            source.join("dss/docs/guide.md"),
            "# Test\nprojection contracts\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("functions.json"),
            include_bytes!("fixtures/engine_resources/catalog/functions.json"),
        )
        .unwrap();
        std::fs::write(
            dir.join("dataframes.json"),
            include_bytes!("fixtures/engine_resources/catalog/dataframes.json"),
        )
        .unwrap();
        let mut facades: Value = serde_json::from_slice(include_bytes!(
            "fixtures/engine_resources/catalog/study_facades.json"
        ))
        .unwrap();
        let facade = facades["facades"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|f| f["function"] == "ds_network_dynamics")
            .unwrap();
        // 从当前合同提取旧前缀，再构造本测试专用扩展，避免重复加入运行时已有的 monitor/handoff。
        facade["inputs"].as_array_mut().unwrap().truncate(29);
        facade["results"].as_array_mut().unwrap().truncate(15);
        facade["inputs"].as_array_mut().unwrap().push(json!({
            "id":"monitor", "alias":"monitor_input", "inputKind":"model", "schemaRef":"frames.monitor", "required":true, "position":30
        }));
        let mut monitor = facade["results"][0].clone();
        monitor["id"] = json!("monitor");
        monitor["name"] = json!("monitor");
        facade["results"].as_array_mut().unwrap().push(monitor);
        let legacy_inputs = facade["inputs"].clone();
        let legacy_results = facade["results"].clone();
        for (offset, name) in [
            "handoff_bus_phase",
            "handoff_storage_state",
            "handoff_control_state",
            "prelude_island_status",
            "dynamic_handoff",
        ]
        .iter()
        .enumerate()
        {
            // 解析器夹具复用现有的小型 Data schema；真实资源树验收另行验证实际交接 schema 的身份。
            facade["inputs"].as_array_mut().unwrap().push(json!({
                "id":name, "alias":name, "inputKind":"data", "schemaRef":"analysis_inputs.dynamic_fault", "required":true, "position":31+offset
            }));
        }
        for name in ["gfm_state", "island_status"] {
            let mut result = facade["results"][0].clone();
            result["id"] = json!(name);
            result["name"] = json!(name);
            facade["results"].as_array_mut().unwrap().push(result);
        }
        let extensions: Vec<_> = facade["inputs"].as_array().unwrap()[30..]
            .iter()
            .map(output)
            .collect();
        let mut outputs: Vec<_> = legacy_inputs
            .as_array()
            .unwrap()
            .iter()
            .map(output)
            .collect();
        outputs.push(json!({"id":"import_diagnostic", "alias":"import_diagnostic", "inputKind":"data", "schemaRef":"analysis_inputs.dynamic_fault", "required":true, "position":31, "disposition":"diagnostic"}));
        let names: Vec<_> = legacy_results
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_owned())
            .collect();
        let mappings: serde_json::Map<_, _> = names
            .iter()
            .map(|name| (name.clone(), json!(name)))
            .collect();
        let base = json!({
            "id":"dss_dynamic_plan_v1", "sourceFunction":"ds_dss_dynamic_plan", "projector":"project_dss_dynamic_plan", "targetFunction":"ds_network_dynamics", "managedEntry":"managed.rss",
            "compatibility":{"status":"enabled", "failClosed":true, "stableDiagnostic":"PSA.DSS.PROJECTION.INVALID"},
            "inputs":legacy_inputs, "results":legacy_results, "projectorOutputs":outputs,
            "sourceResults":names, "resultMap":mappings, "bundleResultMap":mappings,
            "resultSelector":{"input":"para", "field":"result", "valueSource":"profile.resultMap(manifest.projection.results)"}
        });
        std::fs::write(
            dir.join("study_facades.json"),
            serde_json::to_vec(&facades).unwrap(),
        )
        .unwrap();
        let mut catalog: Value = serde_json::from_slice(include_bytes!(
            "fixtures/engine_resources/catalog/case_projections.json"
        ))
        .unwrap();
        catalog["profiles"].as_array_mut().unwrap().push(base);
        catalog["profileAliases"] = json!({"dss_dynamic_plan_v14":{"base":"dss_dynamic_plan_v1", "contract":"current_facade", "projectorOutputExtensions":extensions}});
        Self {
            _temp: temp,
            source,
            catalog,
        }
    }

    fn load(
        &self,
    ) -> Result<
        zjudss::engine_resources::EngineResourceSnapshot,
        zjudss::engine_resources::EngineResourceError,
    > {
        std::fs::write(
            self.source.join("dss/docs/catalog/case_projections.json"),
            serde_json::to_vec(&self.catalog).unwrap(),
        )
        .unwrap();
        EngineResourceRegistry::load(&self.source)
    }
}

#[test]
fn legacy_dynamic_prefix_and_current_facade_alias_keep_distinct_contracts() {
    let fixture = Fixture::new();
    let snapshot = fixture.load().unwrap();
    let legacy = snapshot
        .case_projections
        .get_enabled("dss_dynamic_plan_v1")
        .expect("published 30-input legacy contract");
    assert_eq!(legacy.inputs.len(), 30);
    assert_eq!(legacy.results.len(), 16);
    assert_eq!(legacy.projector_outputs.len(), 31);
    assert_eq!(legacy.projector_outputs.last().unwrap().position, 31);
    let current = snapshot
        .case_projections
        .get_enabled("dss_dynamic_plan_v14")
        .expect("expanded current-facade contract");
    assert_eq!(current.inputs.len(), 35);
    assert_eq!(current.results.len(), 18);
    assert_eq!(current.projector_outputs.len(), 36);
    assert_eq!(current.projector_outputs[30].id, "handoff_bus_phase");
    assert_eq!(current.projector_outputs[34].id, "dynamic_handoff");
    assert_eq!(current.projector_outputs[35].id, "import_diagnostic");
    assert_eq!(current.projector_outputs[35].position, 36);
    assert_eq!(current.source_results.len(), 18);
    assert_eq!(current.result_map["gfm_state"], "gfm_state");
    assert_eq!(current.bundle_result_map["island_status"], "island_status");
    assert_eq!(snapshot.case_projections.catalog_entry_count(), 4);
    assert_eq!(snapshot.case_projections.enabled_count(), 3);
}

#[test]
fn dynamic_compatibility_never_accepts_arbitrary_or_tampered_prefixes() {
    for field in [
        "id",
        "sourceFunction",
        "projector",
        "targetFunction",
        "input",
        "result",
        "short_input",
        "short_result",
    ] {
        let mut fixture = Fixture::new();
        let base = &mut fixture.catalog["profiles"][2];
        match field {
            "input" => base["inputs"][0]["alias"] = json!("wrong"),
            "result" => base["results"][0]["schemaRef"] = json!("wrong.schema"),
            "short_input" => {
                base["inputs"].as_array_mut().unwrap().pop();
            }
            "short_result" => {
                base["results"].as_array_mut().unwrap().pop();
            }
            _ => base[field] = json!("wrong_identity"),
        }
        let id = base["id"].as_str().unwrap().to_owned();
        let snapshot = fixture.load().unwrap();
        assert!(
            snapshot.case_projections.get_enabled(&id).is_none(),
            "{field}"
        );
        assert!(
            snapshot
                .case_projections
                .get_enabled("dss_dynamic_plan_v14")
                .is_none(),
            "{field}"
        );
        assert!(
            snapshot
                .case_projections
                .get_enabled("dss_static_newton_v1")
                .is_some()
        );
    }
}

#[test]
fn invalid_alias_definitions_are_isolated_and_cannot_override_base_validation() {
    for mode in [
        "unknown_field",
        "unknown_contract",
        "missing_base",
        "disabled_base",
        "missing_extension",
        "duplicate_extension",
        "reordered_extension",
        "changed_schema",
        "unknown_extension_field",
        "missing_diagnostic",
        "extra_diagnostic",
        "misplaced_diagnostic",
    ] {
        let mut fixture = Fixture::new();
        let alias = &mut fixture.catalog["profileAliases"]["dss_dynamic_plan_v14"];
        match mode {
            "unknown_field" => alias["unknown"] = json!(true),
            "unknown_contract" => alias["contract"] = json!("guess"),
            "missing_base" => alias["base"] = json!("missing"),
            "disabled_base" => alias["base"] = json!("disabled_projection_v1"),
            "missing_extension" => {
                alias["projectorOutputExtensions"]
                    .as_array_mut()
                    .unwrap()
                    .pop();
            }
            "duplicate_extension" => {
                let item = alias["projectorOutputExtensions"][0].clone();
                alias["projectorOutputExtensions"]
                    .as_array_mut()
                    .unwrap()
                    .push(item);
            }
            "reordered_extension" => alias["projectorOutputExtensions"]
                .as_array_mut()
                .unwrap()
                .swap(0, 1),
            "changed_schema" => {
                alias["projectorOutputExtensions"][0]["schemaRef"] = json!("frames.bus")
            }
            "unknown_extension_field" => {
                alias["projectorOutputExtensions"][0]["ignored"] = json!(true)
            }
            "missing_diagnostic" => {
                fixture.catalog["profiles"][2]["projectorOutputs"]
                    .as_array_mut()
                    .unwrap()
                    .pop();
            }
            "extra_diagnostic" => {
                let item = fixture.catalog["profiles"][2]["projectorOutputs"][30].clone();
                fixture.catalog["profiles"][2]["projectorOutputs"]
                    .as_array_mut()
                    .unwrap()
                    .push(item);
            }
            "misplaced_diagnostic" => fixture.catalog["profiles"][2]["projectorOutputs"]
                .as_array_mut()
                .unwrap()
                .swap(29, 30),
            _ => unreachable!(),
        }
        let snapshot = fixture.load().unwrap();
        assert!(
            snapshot
                .case_projections
                .get_enabled("dss_dynamic_plan_v14")
                .is_none(),
            "{mode}"
        );
        assert!(
            snapshot
                .case_projections
                .diagnostic("dss_dynamic_plan_v14")
                .is_some(),
            "{mode}"
        );
        assert!(
            snapshot
                .case_projections
                .get_enabled("dss_static_newton_v1")
                .is_some()
        );
    }
}

#[test]
fn alias_dependencies_are_order_independent_and_cycles_fail_closed() {
    let mut fixture = Fixture::new();
    fixture.catalog["profileAliases"]["aaa_child"] = json!({"base":"dss_dynamic_plan_v14", "contract":"current_facade", "projectorOutputExtensions":[]});
    let snapshot = fixture.load().unwrap();
    assert_eq!(
        snapshot
            .case_projections
            .get_enabled("aaa_child")
            .expect("alias dependency order")
            .inputs
            .len(),
        35
    );
    fixture.catalog["profileAliases"]["dss_dynamic_plan_v14"]["base"] = json!("aaa_child");
    let snapshot = fixture.load().unwrap();
    for id in ["aaa_child", "dss_dynamic_plan_v14"] {
        assert!(snapshot.case_projections.get_enabled(id).is_none());
        assert!(snapshot.case_projections.diagnostic(id).is_some());
    }
}

#[test]
fn alias_ids_cannot_shadow_profiles_and_invalid_alias_maps_are_rejected() {
    let mut fixture = Fixture::new();
    fixture.catalog["profileAliases"]["dss_static_newton_v1"] =
        fixture.catalog["profileAliases"]["dss_dynamic_plan_v14"].clone();
    assert_eq!(
        fixture
            .load()
            .map(|_| ())
            .expect_err("invalid alias catalog")
            .code(),
        "catalog_invalid"
    );
    fixture.catalog["profileAliases"] = json!([]);
    assert_eq!(
        fixture
            .load()
            .map(|_| ())
            .expect_err("invalid alias catalog")
            .code(),
        "catalog_invalid"
    );
}

#[test]
fn published_projection_aliases_reload_after_removing_source_resources() {
    let fixture = Fixture::new();
    let snapshot = fixture.load().unwrap();
    assert!(
        snapshot
            .case_projections
            .get_enabled("dss_dynamic_plan_v14")
            .is_some()
    );
    let data = tempfile::tempdir().unwrap();
    let (published, path) = EngineResourceRegistry::publish(snapshot, data.path()).unwrap();
    std::fs::remove_dir_all(&fixture.source).unwrap();
    let restored = EngineResourceRegistry::load(&path.join("source")).unwrap();
    assert_eq!(published.id, restored.id);
    assert_eq!(
        restored
            .case_projections
            .get_enabled("dss_dynamic_plan_v14"),
        published
            .case_projections
            .get_enabled("dss_dynamic_plan_v14")
    );
}

#[test]
fn catalog_alias_ids_are_not_restricted_to_rss_variable_symbols() {
    let mut fixture = Fixture::new();
    fixture.catalog["profileAliases"]["dynamic-v14"] =
        fixture.catalog["profileAliases"]["dss_dynamic_plan_v14"].clone();
    fixture.catalog["profileAliases"]["child-alias"] =
        json!({"base":"dynamic-v14", "contract":"current_facade", "projectorOutputExtensions":[]});
    let snapshot = fixture
        .load()
        .expect("nonempty catalog identifiers may contain hyphens");
    assert_eq!(
        snapshot
            .case_projections
            .get_enabled("child-alias")
            .expect("hyphenated alias dependency")
            .inputs
            .len(),
        35
    );
}

#[test]
fn projector_output_identity_and_order_must_match_facade_inputs() {
    for change in ["order", "id"] {
        let mut fixture = Fixture::new();
        let outputs = &mut fixture.catalog["profiles"][2]["projectorOutputs"];
        if change == "order" {
            outputs[0]["position"] = json!(2);
            outputs[1]["position"] = json!(1);
        } else {
            outputs[0]["id"] = json!("different_bus_output");
        }
        let snapshot = fixture.load().unwrap();
        assert!(
            snapshot
                .case_projections
                .get_enabled("dss_dynamic_plan_v1")
                .is_none(),
            "{change}"
        );
        assert!(
            snapshot
                .case_projections
                .get_enabled("dss_dynamic_plan_v14")
                .is_none(),
            "{change}"
        );
        assert!(
            snapshot
                .case_projections
                .get_enabled("dss_static_newton_v1")
                .is_some()
        );
    }
}
