//! 引擎资源快照的身份、容量限制和聚合只读视图。

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::examples::EngineExample;
use super::facades::FacadeRegistry;
use super::knowledge::EngineKnowledge;
use super::projections::CaseProjectionRegistry;
use crate::catalog::SchemaRegistry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogSchemaVersions {
    pub functions: u32,
    pub study_facades: u32,
    pub case_projections: u32,
    pub dataframes: u32,
    pub dtype_grammar: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct SourceFileSpec {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Copy)]
/// 资源发现、读取和依赖遍历的启动期容量上限。
pub struct ResourceLimits {
    pub max_documents: usize,
    pub max_document_bytes: u64,
    pub max_total_document_bytes: u64,
    pub max_examples: usize,
    pub max_example_files: usize,
    pub max_example_bytes: u64,
    pub max_dependency_depth: usize,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            max_documents: 512,
            max_document_bytes: 4 * 1024 * 1024,
            max_total_document_bytes: 64 * 1024 * 1024,
            max_examples: 2_048,
            max_example_files: 10_000,
            max_example_bytes: 2 * 1024 * 1024 * 1024,
            max_dependency_depth: 64,
        }
    }
}

#[derive(Debug, Clone)]
/// 由已验证资源文件字节聚合而成的启动期只读快照。
///
/// `id` 随 catalog、文档或案例内容变化；发布后读取路径指向不可变副本，源树更新需重启才能形成新快照。
pub struct EngineResourceSnapshot {
    pub id: String,
    pub contract_version: String,
    pub catalog_schema_versions: CatalogSchemaVersions,
    pub dataframes_sha256: String,
    pub functions_sha256: String,
    pub study_facades_sha256: String,
    pub case_projections_sha256: String,
    pub source_root: PathBuf,
    pub engine_root: PathBuf,
    pub catalog_json: serde_json::Value,
    pub functions_json: serde_json::Value,
    pub study_facades_json: serde_json::Value,
    pub case_projections_json: serde_json::Value,
    pub schemas: SchemaRegistry,
    pub facades: FacadeRegistry,
    pub case_projections: CaseProjectionRegistry,
    pub catalog_bytes: BTreeMap<String, Vec<u8>>,
    pub documents: BTreeMap<String, Vec<u8>>,
    pub knowledge: EngineKnowledge,
    pub examples: Vec<EngineExample>,
    pub(crate) source_hashes: BTreeMap<String, String>,
}

impl EngineResourceSnapshot {
    #[cfg(any(test, feature = "e2e-test"))]
    pub(crate) fn minimal(
        id: impl Into<String>,
        contract_version: impl Into<String>,
        source_root: PathBuf,
    ) -> Self {
        Self::minimal_with_strategy(id, contract_version, source_root, false)
    }

    /// 带 AOE 第 34 个 strategy 输入与侧车结果的测试快照。
    #[cfg(any(test, feature = "e2e-test"))]
    pub(crate) fn minimal_strategy(
        id: impl Into<String>,
        contract_version: impl Into<String>,
        source_root: PathBuf,
    ) -> Self {
        Self::minimal_with_strategy(id, contract_version, source_root, true)
    }

    #[cfg(any(test, feature = "e2e-test"))]
    fn minimal_with_strategy(
        id: impl Into<String>,
        contract_version: impl Into<String>,
        source_root: PathBuf,
        include_strategy: bool,
    ) -> Self {
        let mut catalog_json = serde_json::json!({
            "schema_version": 3,
            "frames": {
                "table": {"contract": {
                    "kind":"model", "rowCount":"zero_or_more", "shape":"uniform",
                    "columnPolicy":{"mode":"open","unknownColumns":"ignored"},
                    "columns":[{"name":"id","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"}],
                    "stableKeys":["id"], "sortKeys":["id"], "columnAliases":{},
                    "allowedConversions":[], "rules":[], "source":["zjudss://test"]
                }},
                "para": {"contract": {
                    "kind":"struct", "rowCount":"zero_or_one", "shape":"uniform",
                    "columnPolicy":{"mode":"open","unknownColumns":"ignored"},
                    "columns":[
                        {"name":"base_frequency_hz","dtype":"f64","required":false,"nullable":true,"unit":"Hz","card":{"default":{"state":"omitted"},"unit":{"state":"value","value":"Hz"},"range":{"state":"bounded","minimum":0,"maximum":null,"minimumInclusive":false,"maximumInclusive":false},"enum":{"state":"not_applicable"},"visibleWhen":{"state":"always"},"enabledWhen":{"state":"always"}}},
                        {"name":"max_iter","dtype":"u32","required":false,"nullable":true,"unit":"not_applicable","card":{"default":{"state":"value","value":100},"unit":{"state":"not_applicable"},"range":{"state":"bounded","minimum":0,"maximum":null,"minimumInclusive":false,"maximumInclusive":false},"enum":{"state":"not_applicable"},"visibleWhen":{"state":"always"},"enabledWhen":{"state":"always"}}},
                        {"name":"line_model","dtype":"str","required":false,"nullable":true,"unit":"not_applicable","card":{"default":{"state":"value","value":"modified"},"unit":{"state":"not_applicable"},"range":{"state":"not_applicable"},"enum":{"state":"values","values":["modified","exact"],"caseInsensitive":true},"visibleWhen":{"state":"always"},"enabledWhen":{"state":"always"}}}
                    ],
                    "stableKeys":[], "sortKeys":[], "columnAliases":{},
                    "allowedConversions":[], "rules":[], "source":["zjudss://test"]
                }}
            },
            "result_frames": {
                "result": {"contract": {
                    "kind":"result", "rowCount":"zero_or_more", "shape":"uniform",
                    "columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},
                    "columns":[{"name":"id","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"}],
                    "stableKeys":[], "sortKeys":[], "columnAliases":{},
                    "allowedConversions":[], "rules":[], "source":["zjudss://test"]
                }}
            },
            "dtype_grammar": {
                "version":1,
                "primitives":{"str":{"arrow":"Utf8"},"f64":{"arrow":"Float64"},"u32":{"arrow":"UInt32"},"u64":{"arrow":"UInt64"},"bool":{"arrow":"Boolean"}},
                "constructors":{}, "semantic_types":{}, "upload_conversions":{}
            }
        });
        if include_strategy {
            catalog_json["frames"]["strategy"] = serde_json::json!({
                "contract": {
                    "kind":"data","rowCount":"zero_or_more","shape":"uniform","columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},
                    "columns":[
                        {"name":"strategy_dir","dtype":"str","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"strategy_url","dtype":"str","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"strategy_root","dtype":"str","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"enabled","dtype":"bool","required":false,"nullable":false,"unit":"not_applicable"},
                        {"name":"strategy_id","dtype":"str","required":false,"nullable":true,"unit":"not_applicable"}
                    ],
                    "stableKeys":[],"sortKeys":[],"columnAliases":{},"allowedConversions":[],"rules":[],"source":["zjudss://test"]
                }
            });
            catalog_json["frames"]["para"]["contract"]["columns"]
                .as_array_mut()
                .expect("minimal para columns")
                .push(serde_json::json!({
                    "name":"result","dtype":"str","required":false,"nullable":true,"unit":"not_applicable",
                    "card":{
                        "default":{"state":"omitted"},"unit":{"state":"not_applicable"},
                        "range":{"state":"not_applicable"},"enum":{"state":"not_applicable"},
                        "visibleWhen":{"state":"always"},"enabledWhen":{"state":"always"}
                    }
                }));
            catalog_json["frames"]["solution"] = serde_json::json!({
                "contract": {
                    "kind":"struct", "rowCount":"zero_or_one", "shape":"uniform",
                    "columnPolicy":{"mode":"open","unknownColumns":"ignored"},
                    "columns":[
                        {"name":"control_mode","dtype":"str","required":false,"nullable":true,"unit":"not_applicable",
                         "card":{
                            "default":{"state":"value","value":"STATIC"},
                            "unit":{"state":"not_applicable"},
                            "range":{"state":"not_applicable"},
                            "enum":{"state":"values","values":["STATIC","TIME","EVENT","OFF"],"caseInsensitive":true},
                            "visibleWhen":{"state":"always"},"enabledWhen":{"state":"always"}
                         }}
                    ],
                    "stableKeys":[], "sortKeys":[], "columnAliases":{},
                    "allowedConversions":[], "rules":[], "source":["zjudss://test"]
                }
            });
            catalog_json["frames"]["fault"] = serde_json::json!({
                "contract": {
                    "kind":"data", "rowCount":"zero_or_more", "shape":"uniform",
                    "columnPolicy":{"mode":"open","unknownColumns":"ignored"},
                    "columns":[
                        {"name":"bus","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"kind","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"}
                    ],
                    "stableKeys":[], "sortKeys":[], "columnAliases":{},
                    "allowedConversions":[], "rules":[], "source":["zjudss://test"]
                }
            });
            catalog_json["result_frames"]["strategy_summary"] = serde_json::json!({
                "contract": {
                    "kind":"result", "rowCount":"one", "shape":"uniform",
                    "columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},
                    "columns":[
                        {"name":"scan_count","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"skipped_count","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"}
                    ],
                    "stableKeys":[], "sortKeys":[], "columnAliases":{},
                    "allowedConversions":[], "rules":[], "source":["zjudss://test"]
                }
            });
            catalog_json["result_frames"]["strategy_step"] = serde_json::json!({
                "contract": {
                    "kind":"result","rowCount":"zero_or_more","columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},"shape":"uniform",
                    "columns":[
                        {"name":"step_index","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"planned_time_s","dtype":"f64","required":true,"nullable":false,"unit":"s"},
                        {"name":"control_time_s","dtype":"f64","required":true,"nullable":false,"unit":"s"},
                        {"name":"candidate_version","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"model_id","dtype":"u64","required":true,"nullable":true,"unit":"not_applicable"},
                        {"name":"row_kind","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"scan_status","dtype":"str","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"skip_reason","dtype":"str","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"command_count","dtype":"u64","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"event_id","dtype":"u64","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"happened","dtype":"bool","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"action_index","dtype":"u64","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"source_event_id","dtype":"u64","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"target_event_id","dtype":"u64","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"action_status","dtype":"str","required":false,"nullable":true,"unit":"not_applicable"},
                        {"name":"strategy_id","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"}
                    ],
                    "stableKeys":["step_index","strategy_id","model_id","row_kind"],"sortKeys":["step_index","model_id","row_kind"],"columnAliases":{},"allowedConversions":[],"rules":[],"source":["zjudss://test"]
                }
            });
            catalog_json["result_frames"]["strategy_audit"] = serde_json::json!({
                "contract": {
                    "kind":"result","rowCount":"zero_or_more","columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},"shape":"uniform",
                    "columns":[
                        {"name":"step_index","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"alias","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"command_id","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"aoe_id","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"action_index","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"candidate_version","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"due_time_s","dtype":"f64","required":true,"nullable":true,"unit":"s"},
                        {"name":"applied_time_s","dtype":"f64","required":true,"nullable":true,"unit":"s"},
                        {"name":"state","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"reason","dtype":"str","required":true,"nullable":true,"unit":"not_applicable"},
                        {"name":"strategy_id","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"}
                    ],
                    "stableKeys":["step_index","strategy_id","aoe_id","action_index","command_id"],"sortKeys":["step_index","aoe_id","action_index","command_id"],"columnAliases":{},"allowedConversions":[],"rules":[],"source":["zjudss://test"]
                }
            });
            catalog_json["result_frames"]["strategy_source"] = serde_json::json!({
                "contract": {
                    "kind":"result","rowCount":"zero_or_more","columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},"shape":"uniform",
                    "columns":[
                        {"name":"strategy_index","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"strategy_id","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"source_kind","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"source_locator","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"source_location_sha256","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"manifest_sha256","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"bundle_schema","dtype":"str","required":true,"nullable":false,"unit":"not_applicable"},
                        {"name":"policy_version","dtype":"u32","required":true,"nullable":false,"unit":"not_applicable"}
                    ],
                    "stableKeys":["strategy_index"],"sortKeys":["strategy_index"],"columnAliases":{},"allowedConversions":[],"rules":[],"source":["zjudss://test"]
                }
            });
            catalog_json["result_frames"]["execution_trace"] = serde_json::json!({
                "contract": {
                    "kind":"result", "rowCount":"zero_or_more", "shape":"uniform",
                    "columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},
                    "columns":[
                        {"name":"step_index","dtype":"u64","required":true,"nullable":false,"unit":"not_applicable"}
                    ],
                    "stableKeys":[], "sortKeys":[], "columnAliases":{},
                    "allowedConversions":[], "rules":[], "source":["zjudss://test"]
                }
            });
        }
        let mut study_facades_json = serde_json::json!({
            "schema_version":2,
            "facades":[{
                "id":"test", "function":"test", "family":"test", "title":"测试",
                "description":"测试门面", "differences":["测试用途"],
                "inputs":[
                    {"id":"table","alias":"table","inputKind":"model","schemaRef":"frames.table","required":true,"position":1},
                    {"id":"para","alias":"para","inputKind":"struct","schemaRef":"frames.para","required":false,"position":2}
                ],
                "results":[{"id":"result","name":"result","schemaRef":"result_frames.result","description":"测试结果","recommended":true}],
                "resultConstraints":[{"type":"fixed_results","results":["result"],"bindingCount":1}]
            }]
        });
        let functions_json = serde_json::json!({"schema_version":2,"frame_functions":[]});
        let case_projections_json = serde_json::json!({
            "schema_version":2,
            "source_of_truth":["zjudss://test"],
            "rules":{},
            "profiles":[{
                "id":"test_projection", "sourceFunction":"test", "projector":"project_test",
                "targetFunction":"test", "managedEntry":"managed.rss",
                "compatibility":{"status":"enabled","failClosed":true,"stableDiagnostic":"TEST.PROJECTION.INVALID"},
                "inputs":study_facades_json["facades"][0]["inputs"],
                "projectorOutputs":[
                    {"id":"table","alias":"table","inputKind":"model","schemaRef":"frames.table","required":true,"position":1,"disposition":"facade_input","targetInput":"table"},
                    {"id":"para","alias":"para","inputKind":"struct","schemaRef":"frames.para","required":false,"position":2,"disposition":"facade_input","targetInput":"para"}
                ],
                "results":study_facades_json["facades"][0]["results"],
                "sourceResults":["result"], "resultMap":{"result":"result"},
                "bundleResultMap":{"result":"result"},
                "resultSelector":{"input":"para","field":"result","valueSource":"profile.resultMap(manifest.projection.results)"}
            }]
        });
        if include_strategy {
            let facade = &mut study_facades_json["facades"][0];
            facade["inputs"]
                .as_array_mut()
                .expect("minimal facade inputs")
                .push(serde_json::json!({
                    "id":"strategy","alias":"strategy","inputKind":"data",
                    "schemaRef":"frames.strategy","required":true,"position":3
                }));
            facade["inputs"]
                .as_array_mut()
                .expect("minimal facade inputs")
                .push(serde_json::json!({
                    "id":"solution","alias":"solution","inputKind":"struct",
                    "schemaRef":"frames.solution","required":false,"position":4
                }));
            facade["inputs"]
                .as_array_mut()
                .expect("minimal facade inputs")
                .push(serde_json::json!({
                    "id":"fault","alias":"fault","inputKind":"data",
                    "schemaRef":"frames.fault","required":false,"position":5
                }));
            facade["results"]
                .as_array_mut()
                .expect("minimal facade results")
                .push(serde_json::json!({
                    "id":"strategy_summary","name":"strategy_summary",
                    "schemaRef":"result_frames.strategy_summary",
                    "description":"AOE 策略汇总","recommended":false
                }));
            facade["results"]
                .as_array_mut()
                .expect("minimal facade results")
                .push(serde_json::json!({
                    "id":"strategy_step","name":"strategy_step",
                    "schemaRef":"result_frames.strategy_step",
                    "description":"AOE 策略逐步审计","recommended":false
                }));
            facade["results"]
                .as_array_mut()
                .expect("minimal facade results")
                .push(serde_json::json!({
                    "id":"strategy_audit","name":"strategy_audit",
                    "schemaRef":"result_frames.strategy_audit",
                    "description":"AOE 命令生命周期审计","recommended":false
                }));
            facade["results"]
                .as_array_mut()
                .expect("minimal facade results")
                .push(serde_json::json!({
                    "id":"strategy_source","name":"strategy_source",
                    "schemaRef":"result_frames.strategy_source",
                    "description":"AOE 策略来源收据","recommended":false
                }));
            facade["results"]
                .as_array_mut()
                .expect("minimal facade results")
                .push(serde_json::json!({
                    "id":"execution_trace","name":"execution_trace",
                    "schemaRef":"result_frames.execution_trace",
                    "description":"执行轨迹","recommended":false
                }));
            facade["resultConstraints"] = serde_json::json!([
                {"type":"default_results","results":["result"]},
                {"type":"ordered_unique_selection","selector":"para.result","minimum":1,"bindingCount":"selected_result_count"},
                {"type":"conditional_unavailable","result":"execution_trace","when":{"input":"fault","nonEmpty":true},"unless":{"input":"strategy","anyEnabledRow":{"field":"enabled","default":true}}}
            ]);
        }
        let mut schemas = SchemaRegistry::from_catalog(&catalog_json)
            .expect("embedded minimal schema catalog must be valid");
        let facades = FacadeRegistry::from_catalogs(&study_facades_json, &mut schemas)
            .expect("embedded minimal facade catalog must be valid");
        let case_projections =
            CaseProjectionRegistry::from_catalogs(&case_projections_json, &facades, &mut schemas)
                .expect("embedded minimal case projection catalog must be valid");
        Self {
            id: id.into(),
            contract_version: contract_version.into(),
            catalog_schema_versions: CatalogSchemaVersions {
                functions: 2,
                study_facades: 2,
                case_projections: 2,
                dataframes: 4,
                dtype_grammar: 1,
            },
            dataframes_sha256: String::new(),
            functions_sha256: String::new(),
            study_facades_sha256: String::new(),
            case_projections_sha256: String::new(),
            source_root: source_root.clone(),
            engine_root: source_root,
            catalog_json,
            functions_json,
            study_facades_json,
            case_projections_json,
            schemas,
            facades,
            case_projections,
            catalog_bytes: BTreeMap::new(),
            documents: BTreeMap::new(),
            knowledge: EngineKnowledge::from_documents(&[]),
            examples: Vec::new(),
            source_hashes: BTreeMap::new(),
        }
    }
}
