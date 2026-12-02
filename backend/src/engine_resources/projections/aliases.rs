//! 按当前门面展开目录声明的 profile 别名；不修改原始目录或 base 合同。
use std::collections::{BTreeMap, VecDeque};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    CaseProjectionProfile, FacadeInputContract, FacadeRegistry, SchemaRegistry, parse_inputs,
    parse_profile,
};
use crate::engine_resources::{DisabledFacadeDiagnostic, EngineResourceError};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Alias {
    base: String,
    contract: String,
    projector_output_extensions: Vec<Value>,
}

pub(super) fn load_aliases(
    entries: &serde_json::Map<String, Value>,
    raw_enabled: &mut BTreeMap<String, Value>,
    enabled: &mut BTreeMap<String, CaseProjectionProfile>,
    disabled: &mut BTreeMap<String, DisabledFacadeDiagnostic>,
    facades: &FacadeRegistry,
    schemas: &mut SchemaRegistry,
) -> Result<(), EngineResourceError> {
    let mut pending = BTreeMap::new();
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, definition) in entries {
        if id.is_empty() {
            return Err(EngineResourceError::new(
                "catalog_invalid",
                "profile alias id 无效",
            ));
        }
        match serde_json::from_value::<Alias>(definition.clone()) {
            Ok(alias) if alias.contract == "current_facade" && !alias.base.is_empty() => {
                children
                    .entry(alias.base.clone())
                    .or_default()
                    .push(id.clone());
                pending.insert(id.clone(), alias);
            }
            _ => disable(disabled, id, "别名字段、base 或 contract 无效".into()),
        }
    }
    // Each alias has exactly one dependency. A queue bounds processing to one
    // visit per ready alias; unresolved cycles never recurse or spin.
    let mut ready: VecDeque<_> = pending
        .iter()
        .filter(|(_, alias)| raw_enabled.contains_key(&alias.base))
        .map(|(id, _)| id.clone())
        .collect();
    while let Some(id) = ready.pop_front() {
        let Some(alias) = pending.remove(&id) else {
            continue;
        };
        let base = &raw_enabled[&alias.base];
        let resolved = expand(&id, &alias, base, facades)
            .and_then(|raw| parse_profile(&raw, facades, schemas).map(|profile| (raw, profile)));
        match resolved {
            Ok((raw, profile)) => {
                raw_enabled.insert(id.clone(), raw);
                enabled.insert(id.clone(), profile);
                if let Some(dependents) = children.get(&id) {
                    ready.extend(dependents.iter().cloned());
                }
            }
            Err(message) => disable(disabled, &id, message),
        }
    }
    for id in pending.keys() {
        disable(disabled, id, "base 不可用或存在循环依赖".into());
    }
    Ok(())
}

fn disable(disabled: &mut BTreeMap<String, DisabledFacadeDiagnostic>, id: &str, message: String) {
    disabled.insert(
        id.into(),
        DisabledFacadeDiagnostic {
            facade_id: id.into(),
            code: "case_projection_invalid".into(),
            message: format!("alias {id}: {message}"),
        },
    );
}

fn input_value(input: &FacadeInputContract) -> Value {
    json!({"id":input.id,"alias":input.alias,"inputKind":input.kind,"schemaRef":input.schema_ref,"required":input.required,"position":input.position})
}

fn expand(
    id: &str,
    alias: &Alias,
    base: &Value,
    facades: &FacadeRegistry,
) -> Result<Value, String> {
    let facade = facades
        .enabled()
        .find(|facade| Some(facade.function.as_str()) == base["targetFunction"].as_str())
        .ok_or("目标门面不可用")?;
    let inputs = parse_inputs(&base["inputs"])?;
    if facade.inputs.get(..inputs.len()) != Some(inputs.as_slice()) {
        return Err("base 输入不是当前门面的精确前缀".into());
    }
    let extensions: Vec<_> = facade.inputs[inputs.len()..]
        .iter()
        .map(|input| {
            let mut value = input_value(input);
            value["disposition"] = json!("facade_input");
            value["targetInput"] = json!(input.id);
            value
        })
        .collect();
    if alias.projector_output_extensions != extensions {
        return Err("projectorOutputExtensions 与门面尾部不一致".into());
    }
    let outputs = base["projectorOutputs"]
        .as_array()
        .ok_or("base 缺少 projectorOutputs")?;
    let (diagnostic, facade_outputs) = outputs.split_last().ok_or("base 输出为空")?;
    if diagnostic["disposition"] != "diagnostic"
        || facade_outputs
            .iter()
            .any(|output| output["disposition"] == "diagnostic")
    {
        return Err("base 必须只有一个尾部 diagnostic 输出".into());
    }
    let mut outputs = facade_outputs.to_vec();
    outputs.extend(extensions);
    let mut diagnostic = diagnostic.clone();
    diagnostic["position"] = json!(facade.inputs.len() + 1);
    outputs.push(diagnostic);
    let names: Vec<_> = facade.results.iter().map(|result| &result.name).collect();
    let mappings: serde_json::Map<_, _> = names
        .iter()
        .map(|name| ((*name).clone(), json!(name)))
        .collect();
    let mut resolved = base.clone();
    resolved["id"] = json!(id);
    resolved["inputs"] = Value::Array(facade.inputs.iter().map(input_value).collect());
    resolved["results"] =
        serde_json::to_value(&facade.results).map_err(|error| error.to_string())?;
    resolved["sourceResults"] = json!(names);
    resolved["resultMap"] = json!(mappings);
    resolved["bundleResultMap"] = json!(mappings);
    resolved["projectorOutputs"] = json!(outputs);
    Ok(resolved)
}
