use serde_json::{Value, json};
use zjudss::catalog::DataFrameSchemaContract;
use zjudss::engine_resources::{EngineResourceRegistry, EngineResourceSnapshot};

fn frame(field: &str) -> Value {
    json!({"contract": {
        "kind":"data", "rowCount":"zero_or_more", "shape":"uniform",
        "columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},
        "columns":[{"name":field,"dtype":"f64","required":false,"nullable":false,"unit":"not_applicable"}],
        "stableKeys":[],"sortKeys":[],"columnAliases":{},"allowedConversions":[],"rules":[],
        "source":["zjudss://schema-default-identity"]
    }})
}

fn catalog() -> Value {
    json!({
        "schema_version":4,
        "dtype_grammar":{"version":1,"primitives":{"f64":{"physical":"Float64"}},
            "constructors":{},"semantic_types":{},"upload_conversions":{}},
        "frames":{"value":frame("value")}
    })
}

fn facade(schema_ref: &str) -> Value {
    json!({"id":"test","function":"test","family":"test","title":"Test",
        "description":"Schema identity test","differences":["test"],
        "inputs":[{"id":"input","alias":"value","inputKind":"data","schemaRef":schema_ref,"required":true,"position":1}],
        "results":[{"id":"result","name":"result","schemaRef":"result_frames.result","description":"Result","recommended":true}],
        "resultConstraints":[{"type":"fixed_results","results":["result"],"bindingCount":1}]
    })
}

fn load(catalog: &Value, facades: Vec<Value>) -> EngineResourceSnapshot {
    let tree = tempfile::tempdir().unwrap();
    let directory = tree.path().join("dss/docs/catalog");
    std::fs::create_dir_all(&directory).unwrap();
    for (file, value) in [
        ("dataframes.json", catalog.clone()),
        (
            "functions.json",
            json!({"schema_version":2,"frame_functions":[]}),
        ),
        (
            "study_facades.json",
            json!({"schema_version":2,"facades":facades}),
        ),
        (
            "case_projections.json",
            json!({"schema_version":2,"profiles":[]}),
        ),
    ] {
        std::fs::write(directory.join(file), serde_json::to_vec(&value).unwrap()).unwrap();
    }
    EngineResourceRegistry::load(tree.path()).unwrap()
}

#[test]
fn changed_explicit_default_changes_schema_identity() {
    let mut root = catalog();
    root["frames"]["value"]["defaults"] = json!({"value":1.0});
    let first = load(&root, vec![]);
    root["frames"]["value"]["defaults"]["value"] = json!(2.0);
    let second = load(&root, vec![]);
    assert_ne!(
        first.schemas.resolve("frames.value").unwrap().schema_hash,
        second.schemas.resolve("frames.value").unwrap().schema_hash
    );
}

#[test]
fn schemas_without_effective_defaults_keep_historical_hash() {
    let mut root = catalog();
    for defaults in [json!({}), json!({"unknown":99})] {
        root["frames"]["value"]["defaults"] = defaults;
        let snapshot = load(&root, vec![]);
        assert_eq!(
            snapshot
                .schemas
                .resolve("frames.value")
                .unwrap()
                .schema_hash,
            "c93bff18d07bd82a7b893b4f2cb669bbba979f5b8421f062fafc5166a3864c63"
        );
    }
}

#[test]
fn inherited_default_changes_derived_and_facade_identity() {
    for order in ["base_then_local", "local_then_base"] {
        let mut root = catalog();
        root["frames"]["value"]["defaults"] = json!({"value":1.0});
        root["frames"]["derived"] = frame("local");
        root["frames"]["derived"]["base_schema"] = json!("frames.value");
        root["frames"]["derived"]["contract"]["baseMerge"] =
            json!({"order":order,"override":"forbidden"});
        root["result_frames"]["result"] = frame("result");
        root["result_frames"]["result"]["contract"]["kind"] = json!("result");
        let first = load(&root, vec![facade("frames.derived")]);
        let schema = first.schemas.resolve("frames.derived").unwrap();
        assert_eq!(
            schema
                .fields
                .iter()
                .find(|f| f.name == "value")
                .unwrap()
                .explicit_default,
            Some(json!(1.0))
        );
        root["frames"]["value"]["defaults"]["value"] = json!(2.0);
        let second = load(&root, vec![facade("frames.derived")]);
        assert_ne!(
            schema.schema_hash,
            second
                .schemas
                .resolve("frames.derived")
                .unwrap()
                .schema_hash,
            "{order}"
        );
        assert_ne!(
            first.facades.get_enabled("test").unwrap().contract_hash,
            second.facades.get_enabled("test").unwrap().contract_hash,
            "{order}"
        );
    }
}

#[test]
fn changed_side_schema_default_changes_parent_identity() {
    let mut root = catalog();
    root["frames"]["value"]["defaults"] = json!({"value":1.0});
    root["frames"]["parent"] = frame("mode");
    root["frames"]["parent"]["contract"]["shape"] = json!("discriminated");
    root["frames"]["parent"]["contract"]["discriminator"] =
        json!({"field":"mode","source":"column"});
    root["frames"]["parent"]["contract"]["variants"] =
        json!([{"id":"one","when":{"equals":1.0},"sideSchemas":["frames.value"]}]);
    let first = load(&root, vec![]);
    let parent = first.schemas.resolve("frames.parent").unwrap();
    root["frames"]["value"]["defaults"]["value"] = json!(2.0);
    let second = load(&root, vec![]);
    assert_ne!(
        parent.schema_hash,
        second.schemas.resolve("frames.parent").unwrap().schema_hash
    );
}

#[test]
fn explicit_null_default_has_identity_distinct_from_no_default() {
    let mut root = catalog();
    let first = load(&root, vec![]);
    root["frames"]["value"]["defaults"] = json!({"value":null});
    let second = load(&root, vec![]);
    assert_eq!(
        second.schemas.resolve("frames.value").unwrap().fields[0].explicit_default,
        Some(Value::Null)
    );
    assert_ne!(
        first.schemas.resolve("frames.value").unwrap().schema_hash,
        second.schemas.resolve("frames.value").unwrap().schema_hash
    );
}

#[test]
fn defaults_remain_private_and_historical_contracts_deserialize() {
    let mut root = catalog();
    root["frames"]["value"]["defaults"] = json!({"value":1.0});
    let snapshot = load(&root, vec![]);
    let schema = snapshot.schemas.resolve("frames.value").unwrap();
    let public = serde_json::to_value(schema).unwrap();
    assert_eq!(
        public["fields"][0],
        json!({"name":"value","dtype":{"kind":"primitive","name":"f64"},"required":false,"nullable":false,"unit":"not_applicable"})
    );
    let historical: DataFrameSchemaContract = serde_json::from_value(public.clone()).unwrap();
    assert_eq!(historical.fields[0].explicit_default, None);
    assert_eq!(historical.schema_hash, schema.schema_hash);
    assert_eq!(serde_json::to_value(historical).unwrap(), public);
}

#[test]
fn defaults_do_not_apply_to_unknown_or_inherited_only_fields() {
    let mut root = catalog();
    root["frames"]["value"]["defaults"] = json!({"value":1.0});
    root["frames"]["derived"] = frame("local");
    root["frames"]["derived"]["base_schema"] = json!("frames.value");
    root["frames"]["derived"]["contract"]["baseMerge"] =
        json!({"order":"base_then_local","override":"forbidden"});
    let first = load(&root, vec![]);
    root["frames"]["derived"]["defaults"] = json!({"value":2.0,"unknown":99});
    let second = load(&root, vec![]);
    let derived = second.schemas.resolve("frames.derived").unwrap();
    assert_eq!(derived.fields[0].explicit_default, Some(json!(1.0)));
    assert_eq!(
        first.schemas.resolve("frames.derived").unwrap().schema_hash,
        derived.schema_hash
    );
}

#[test]
fn alias_skips_unresolvable_candidate_for_later_valid_candidate() {
    let mut root = catalog();
    root["sequence_inputs"]["value"] = frame("value");
    root["sequence_inputs"]["value"]["base_schema"] = json!("missing.base");
    root["sequence_inputs"]["value"]["contract"]["baseMerge"] =
        json!({"order":"base_then_local","override":"forbidden"});
    let snapshot = load(&root, vec![]);
    let reference = snapshot.schemas.try_resolve_ref_by_alias("value").unwrap();
    assert_eq!(reference, "frames.value");
    assert!(snapshot.schemas.resolve(&reference).is_ok());
}

#[test]
fn alias_returns_none_for_only_invalid_or_unknown_candidate() {
    let mut root = catalog();
    root["sequence_inputs"]["broken"] = json!({"contract":{}});
    let snapshot = load(&root, vec![]);
    assert_eq!(
        snapshot.schemas.try_resolve_ref_by_alias("broken_input"),
        None
    );
    assert_eq!(snapshot.schemas.try_resolve_ref_by_alias("unknown"), None);
}

#[test]
fn alias_preserves_partition_and_suffix_priority() {
    let mut root = catalog();
    root["sequence_inputs"]["value"] = frame("value");
    root["sequence_inputs"]["value_input"] = frame("value");
    let snapshot = load(&root, vec![]);
    assert_eq!(
        snapshot
            .schemas
            .try_resolve_ref_by_alias("value_input")
            .as_deref(),
        Some("sequence_inputs.value_input")
    );
    root["sequence_inputs"]
        .as_object_mut()
        .unwrap()
        .remove("value_input");
    let snapshot = load(&root, vec![]);
    assert_eq!(
        snapshot
            .schemas
            .try_resolve_ref_by_alias("value_input")
            .as_deref(),
        Some("sequence_inputs.value")
    );
}

#[test]
fn alias_partitions_are_preloaded_and_follow_existing_priority() {
    let mut root = catalog();
    let candidates = [
        ("sequence_inputs", "shared"),
        ("frames", "shared"),
        ("analysis_inputs", "dynamic_shared"),
        ("analysis_inputs", "shared"),
        ("execution_inputs", "shared"),
        ("result_frames", "shared"),
        ("qsts_result_frames", "shared"),
        ("harmonic_snapshot_inputs", "shared"),
        ("harmonic_execution_inputs", "shared"),
    ];
    for (section, name) in candidates {
        root[section][name] = frame("value");
    }
    for (section, name) in candidates {
        let snapshot = load(&root, vec![]);
        let reference = snapshot.schemas.try_resolve_ref_by_alias("shared").unwrap();
        assert_eq!(reference, format!("{section}.{name}"));
        assert!(snapshot.schemas.resolve(&reference).is_ok());
        root[section].as_object_mut().unwrap().remove(name);
    }
    assert_eq!(
        load(&root, vec![])
            .schemas
            .try_resolve_ref_by_alias("shared"),
        None
    );
}

#[test]
fn explicit_invalid_reference_does_not_fall_back_to_valid_alias() {
    let mut root = catalog();
    root["result_frames"]["result"] = frame("result");
    root["result_frames"]["result"]["contract"]["kind"] = json!("result");
    root["sequence_inputs"]["value"] = json!({"contract":{}});
    let snapshot = load(&root, vec![facade("sequence_inputs.value")]);
    assert!(snapshot.facades.get_enabled("test").is_none());
    assert_eq!(
        snapshot.facades.diagnostic("test").unwrap().code,
        "facade_schema_invalid"
    );
    assert!(snapshot.schemas.resolve("frames.value").is_ok());
}

#[test]
fn arbitrary_partitions_are_resolved_only_when_referenced() {
    let mut root = catalog();
    root["private_inputs"]["unused"] = frame("value");
    root["private_inputs"]["base"] = frame("base");
    root["frames"]["value"]["base_schema"] = json!("private_inputs.base");
    root["frames"]["value"]["contract"]["baseMerge"] =
        json!({"order":"base_then_local","override":"forbidden"});
    let snapshot = load(&root, vec![]);
    assert!(snapshot.schemas.resolve("private_inputs.unused").is_err());
    assert!(snapshot.schemas.resolve("private_inputs.base").is_ok());
    assert!(snapshot.schemas.resolve("frames.value").is_ok());

    root["result_frames"]["result"] = frame("result");
    root["result_frames"]["result"]["contract"]["kind"] = json!("result");
    let snapshot = load(&root, vec![facade("private_inputs.unused")]);
    assert!(snapshot.facades.get_enabled("test").is_some());
    assert!(snapshot.schemas.resolve("private_inputs.unused").is_ok());
}
