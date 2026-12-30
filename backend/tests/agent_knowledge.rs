mod common;

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zjudss::agent::knowledge::{AgentKnowledge, DEFAULT_AGENT_BUNDLE_VERSION};
use zjudss::agent::prompt::PromptAssembler;

fn hash(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

fn fixture(
    index: Value,
    files: BTreeMap<String, String>,
) -> (String, String, String, BTreeMap<String, String>) {
    let index = index.to_string();
    let system = "Stable system rules".to_string();
    let manifest = json!({
        "agentBundleVersion":"test", "engineContractVersion":"contract-1",
        "systemSha256":hash(&system),
        "skillIndexSha256":hash(&index), "allowedTools":["known_tool"]
    })
    .to_string();
    (manifest, index, system, files)
}

fn skill(id: &str, path: &str, tool: &str, content: &str) -> Value {
    json!({
        "id":id,"version":"1.0.0","description":"test","triggers":[],
        "requiredTools":[tool],"engineContractVersion":"contract-1","sources":[],
        "path":path,"sha256":hash(content)
    })
}

#[test]
fn embedded_bundle_is_hash_verified_and_contains_only_compact_policy() {
    let knowledge =
        AgentKnowledge::load_embedded(DEFAULT_AGENT_BUNDLE_VERSION).expect("embedded knowledge");
    assert_eq!(
        knowledge.manifest.agent_bundle_version,
        DEFAULT_AGENT_BUNDLE_VERSION
    );
    assert_eq!(
        knowledge.manifest.engine_contract_version,
        "tensoreval-parquet-v3"
    );
    let manifest = serde_json::to_value(&knowledge.manifest).unwrap();
    for removed in [
        "eigRsCommit",
        "sparrowzzCommit",
        "sourceDirty",
        "catalogSchemaVersion",
        "compatibleCatalogSchemaVersions",
        "catalogs",
        "docsTreeSha256",
        "examplesSourceSha256",
    ] {
        assert!(
            manifest.get(removed).is_none(),
            "stale engine pin: {removed}"
        );
    }
    assert_eq!(knowledge.skill_index().count(), 6);
    assert!(knowledge.skill("result-analysis").is_some());
    let aoe = knowledge.skill("aoe-strategy").unwrap();
    assert_eq!(aoe.metadata.version, "1.2.1");
    assert!(aoe.content.contains("ds_qsts"));
    assert!(aoe.content.contains("默认 Normal"));
    assert!(
        aoe.metadata
            .required_tools
            .iter()
            .any(|tool| tool == "create_strategy_bundle")
    );
    let study_skill = knowledge.skill("study-planning").unwrap();
    assert_eq!(study_skill.metadata.version, "1.8.0");
    assert!(
        study_skill
            .metadata
            .required_tools
            .iter()
            .any(|tool| tool == "update_study_results")
    );
    let study_planning = &study_skill.content;
    assert!(study_planning.contains("search_study_facades"));
    assert!(study_planning.contains("ds_qsts"));
    assert!(study_planning.contains("current_injection"));
    assert!(study_planning.contains("忽略首尾空白"));
    assert!(study_planning.contains("newton 保留兼容矩阵路由"));
    assert!(study_planning.contains("只有用户原文包含目录中的完整函数标识"));
    assert!(study_planning.contains("算法名称（如 Newton/牛顿法）"));
    assert!(study_planning.contains("para.result_steps"));
    assert!(study_planning.contains("gfm_owners"));
    assert!(study_planning.contains("同一次成功前奏及最终检查点"));
    let result_skill = knowledge.skill("result-analysis").unwrap();
    assert_eq!(result_skill.metadata.version, "1.3.0");
    assert_eq!(
        result_skill.metadata.required_tools,
        [
            "inspect_workspace",
            "read_model_dataframe",
            "list_simulation_history",
            "list_result_datasets",
            "read_result_dataset",
            "list_data_resources",
            "read_data_resource",
            "search_engine_docs",
            "read_engine_doc_section",
            "run_result_analysis"
        ]
    );
    let result_analysis = result_skill.content.as_str();
    assert!(knowledge.system_prompt.contains("currentResultContext"));
    assert!(result_analysis.contains("currentResultContext"));
    assert!(result_analysis.contains("唯一匹配"));
    assert!(result_analysis.contains("默认只绑定一个"));
    assert!(result_analysis.contains("list_result_datasets"));
    assert!(result_analysis.contains("越限"));
    assert!(result_analysis.contains("阈值线或点标记"));
    assert!(result_analysis.contains("显式多输入"));
    assert!(result_analysis.contains("右侧必须是返回 DataFrame 的函数调用"));
    assert!(result_analysis.contains("分号"));
    assert!(result_analysis.contains("必须继续调用 `run_result_analysis`"));
    assert!(result_analysis.contains(r#""intent": "复制当前电压结果的 time 和 v_mag 列""#));
    assert!(result_analysis.contains("不得使用 Python import"));
    assert!(
        knowledge
            .system_prompt
            .starts_with("你是配电网仿真智能体。先理解用户意图；只有请求实际需要时")
    );
    for required in [
        "对话 Agent 是最终 RSS 脚本作者",
        "modelDataframeId",
        "datasetId",
        "resourceId",
        "scope=active",
        "search_engine_docs",
        "read_engine_doc_section",
        "assert_all",
        "explode",
        "repairable: true",
        "analysis_repair_budget_exhausted",
    ] {
        assert!(
            result_analysis.contains(required),
            "result-analysis policy missing {required}"
        );
    }
    assert!(
        knowledge
            .manifest
            .allowed_tools
            .iter()
            .any(|tool| tool == "read_result_dataset")
    );
    assert!(!result_analysis.contains("VisualizationSpec"));
    assert!(!knowledge.system_prompt.contains("create_dataset_view"));
    assert!(
        !knowledge
            .manifest
            .allowed_tools
            .iter()
            .any(|tool| tool == "create_dataset_view")
    );
    assert!(study_planning.contains("prepare_study"));
    assert!(study_planning.contains("explanation"));
    assert!(study_planning.contains("用户目标"));
    assert!(study_planning.contains("选定方法"));
    assert!(study_planning.contains("输入和参数"));
    assert!(study_planning.contains("计划结果"));
    assert!(study_planning.contains("确认并生成脚本"));
    assert!(study_planning.contains("不得声称配置已经确认、脚本已经生成或仿真已经运行"));
    assert!(study_planning.contains("update_study_results"));
    assert!(study_planning.contains("精确 ID 和 revision"));
    assert!(study_planning.contains("explicitFunction"));
    assert!(study_planning.contains("多个资源时必须由用户选择"));
    assert!(study_planning.contains("Newton 适用于辐射状和非辐射状网络"));
    assert!(!study_planning.contains("plan_study"));
    assert!(knowledge.skill("rss-generation").is_none());
    assert!(!study_planning.contains("bus, line, linecode"));
    assert!(knowledge.system_prompt.contains("inspect_workspace"));
    assert!(knowledge.system_prompt.contains("search_study_facades"));
    assert!(
        knowledge
            .system_prompt
            .contains("只有用户原文包含完整的 `ds_...` 函数标识")
    );
    assert!(knowledge.system_prompt.contains("prepare_study"));
    assert!(knowledge.system_prompt.contains("explanation"));
    assert!(
        knowledge
            .system_prompt
            .contains("不得声称配置已经确认、脚本已经生成或仿真已经运行")
    );
    assert!(knowledge.system_prompt.contains("update_study_results"));
    assert!(knowledge.system_prompt.contains("明确要求发布当前模型版本"));
    assert!(knowledge.system_prompt.contains("publish_model_version"));
    let model_intake = knowledge.skill("model-intake").unwrap();
    assert_eq!(model_intake.metadata.version, "1.1.0");
    assert!(
        model_intake
            .metadata
            .required_tools
            .iter()
            .any(|tool| tool == "publish_model_version")
    );
    assert!(model_intake.content.contains("publish_model_version"));
    assert!(knowledge.system_prompt.contains("确认并生成脚本"));
    assert!(!knowledge.system_prompt.contains("plan_study"));
    assert!(!knowledge.system_prompt.contains("create_script"));
    assert!(
        !knowledge
            .manifest
            .allowed_tools
            .iter()
            .any(|tool| tool == "create_script" || tool == "plan_study")
    );
    assert!(!knowledge.system_prompt.contains("bus, line, linecode"));
    assert!(!knowledge.system_prompt.contains("/Users/"));
    assert!(!knowledge.system_prompt.contains("SPARROWZZ_DIR"));
    assert!(!knowledge.system_prompt.contains("p_nom"));
    assert!(!knowledge.system_prompt.contains("API_KEY"));
}

#[test]
fn preflight_rejects_missing_tampered_or_unsafe_skills() {
    let content = "skill".to_string();
    let base_files = BTreeMap::from([("skills/a.md".to_string(), content.clone())]);

    let index =
        json!({"bundleVersion":"test","skills":[skill("a","skills/a.md","known_tool",&content)]});
    let (manifest, index_text, system, _) = fixture(index, base_files.clone());
    let missing =
        AgentKnowledge::load_from_parts("test", &manifest, &index_text, &system, BTreeMap::new())
            .unwrap_err();
    assert_eq!(missing.code(), "agent_skill_missing");

    let mut tampered = base_files.clone();
    tampered.insert("skills/a.md".to_string(), "changed".to_string());
    let error = AgentKnowledge::load_from_parts("test", &manifest, &index_text, &system, tampered)
        .unwrap_err();
    assert_eq!(error.code(), "agent_skill_hash_mismatch");

    for (index, expected) in [
        (
            json!({"bundleVersion":"test","skills":[skill("a","skills/a.md","known_tool",&content),skill("a","skills/a.md","known_tool",&content)]}),
            "duplicate_skill_id",
        ),
        (
            json!({"bundleVersion":"test","skills":[skill("a","skills/a.md","unknown",&content)]}),
            "unknown_required_tool",
        ),
        (
            json!({"bundleVersion":"test","skills":[skill("a","../escape.md","known_tool",&content)]}),
            "agent_skill_path_invalid",
        ),
    ] {
        let (manifest, index, system, files) = fixture(index, base_files.clone());
        let error =
            AgentKnowledge::load_from_parts("test", &manifest, &index, &system, files).unwrap_err();
        assert_eq!(error.code(), expected);
    }
}

#[test]
fn preflight_rejects_duplicate_allowed_tools() {
    let content = "skill".to_string();
    let files = BTreeMap::from([("skills/a.md".to_string(), content.clone())]);
    let index = json!({
        "bundleVersion":"test",
        "skills":[skill("a", "skills/a.md", "known_tool", &content)]
    });
    let (manifest, index, system, files) = fixture(index, files);
    let mut manifest: Value = serde_json::from_str(&manifest).unwrap();
    manifest["allowedTools"] = json!(["known_tool", "known_tool"]);

    let error =
        AgentKnowledge::load_from_parts("test", &manifest.to_string(), &index, &system, files)
            .unwrap_err();

    assert_eq!(error.code(), "duplicate_allowed_tool");
}

#[test]
fn preflight_rejects_an_empty_allowed_tool_registry() {
    let index = json!({"bundleVersion":"test", "skills":[]});
    let (manifest, index, system, files) = fixture(index, BTreeMap::new());
    let mut manifest: Value = serde_json::from_str(&manifest).unwrap();
    manifest["allowedTools"] = json!([]);

    let error =
        AgentKnowledge::load_from_parts("test", &manifest.to_string(), &index, &system, files)
            .unwrap_err();

    assert_eq!(error.code(), "allowed_tools_empty");
}

#[test]
fn preflight_rejects_bundle_and_engine_contract_mismatch() {
    let content = "skill".to_string();
    let files = BTreeMap::from([("skills/a.md".to_string(), content.clone())]);
    let index =
        json!({"bundleVersion":"test","skills":[skill("a","skills/a.md","known_tool",&content)]});
    let (manifest, index, system, files) = fixture(index, files);
    assert_eq!(
        AgentKnowledge::load_from_parts("other", &manifest, &index, &system, files.clone())
            .unwrap_err()
            .code(),
        "agent_bundle_mismatch"
    );

    let mut index_value: Value = serde_json::from_str(&index).unwrap();
    index_value["skills"][0]["engineContractVersion"] = json!("wrong");
    let (manifest, index, system, files) = fixture(index_value, files);
    assert_eq!(
        AgentKnowledge::load_from_parts("test", &manifest, &index, &system, files)
            .unwrap_err()
            .code(),
        "engine_contract_mismatch"
    );
}

#[tokio::test]
async fn prompt_publishes_independent_catalog_versions_and_facade_inventory() {
    let app = common::TestApp::spawn().await;
    let prompt =
        PromptAssembler::assemble(&app.state.agent_knowledge, &app.state.engine_snapshot, None);

    assert!(prompt.contains("catalogSchemaVersions"));
    assert!(prompt.contains("studyFacades"));
    assert!(prompt.contains("caseProjections"));
    assert!(prompt.contains("\"functions\":2"));
    assert!(prompt.contains("\"studyFacades\":2"));
    assert!(prompt.contains("\"caseProjections\":2"));
    assert!(prompt.contains("\"dataframes\":4"));
    assert!(prompt.contains("\"dtypeGrammar\":1"));
    assert!(!prompt.contains("\"catalogSchemaVersion\":"));
}

#[tokio::test]
async fn prompt_includes_bounded_current_result_facts() {
    let app = common::TestApp::spawn().await;
    let current_result = json!({
        "runId":"17",
        "createdAtMs":1234,
        "datasets":[{
            "datasetId":"29",
            "name":"bus_voltage",
            "nameTruncated":false,
            "rowCount":42,
            "sizeBytes":2048,
            "schemaHash":"schema-29",
            "schemaHashTruncated":false,
            "columns":[{
                "name":"v_mag",
                "dtype":"Float64",
                "nullable":false,
                "unit":"pu",
                "truncated":false
            }],
            "columnsTruncated":false
        }],
        "datasetsTruncated":false
    })
    .to_string();

    let prompt = PromptAssembler::assemble(
        &app.state.agent_knowledge,
        &app.state.engine_snapshot,
        Some(&current_result),
    );

    assert!(prompt.contains("\"currentResultContext\":{\"createdAtMs\":1234"));
    assert!(prompt.contains("\"datasetId\":\"29\""));
    assert!(prompt.contains("\"schemaHash\":\"schema-29\""));
    assert!(prompt.contains("\"columnsTruncated\":false"));
    assert!(!prompt.contains("storagePath"));
    assert!(!prompt.contains("rowValues"));
}

#[tokio::test]
async fn prompt_uses_null_when_current_result_is_unavailable() {
    let app = common::TestApp::spawn().await;
    let prompt =
        PromptAssembler::assemble(&app.state.agent_knowledge, &app.state.engine_snapshot, None);

    assert!(prompt.contains("\"currentResultContext\":null"));
}
