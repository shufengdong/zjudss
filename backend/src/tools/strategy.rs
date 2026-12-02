//! AOE 策略包的列出、读取、Agent 生成与 QSTS 研究绑定工具。

use std::sync::Arc;

use rig::completion::ToolAnnotations;
use rig::tool::{Tool, ToolContext};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::application::{BindStudyResourceRequest, StudyConfigCard};
use crate::tools::{
    ToolServices,
    support::{DomainToolError, object_schema},
};

fn strategy_service_error(error: crate::application::DataResourceError) -> DomainToolError {
    DomainToolError::new(error.code(), error.to_string())
}

async fn require_session_resource(
    services: &ToolServices,
    resource_id: &str,
) -> Result<(), DomainToolError> {
    let resource = services
        .data_resources
        .get(&services.principal, resource_id)
        .await
        .map_err(strategy_service_error)?;
    if resource.session_id != services.session_id.to_string() {
        return Err(DomainToolError::new("not_found", "资源不存在"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListArgs {
    pub limit: Option<u16>,
}

pub struct ListStrategyBundlesTool {
    services: Arc<ToolServices>,
}

impl ListStrategyBundlesTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}

impl Tool for ListStrategyBundlesTool {
    const NAME: &'static str = "list_strategy_bundles";
    type Args = ListArgs;
    type Output = Value;
    type Error = DomainToolError;

    fn description(&self) -> String {
        "列出当前会话可用的不可变 AOE 策略包（稳定 ID、alias、manifest/policy、内容 hash 和模型摘要）；不返回路径。调用前加载 aoe-strategy skill。".into()
    }

    fn parameters(&self) -> Value {
        object_schema(
            json!({"limit":{"type":["integer","null"],"minimum":1,"maximum":100}}),
            &[],
        )
    }

    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_read_only(true)
    }

    async fn call(
        &self,
        _: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        self.services.require_skill("aoe-strategy").await?;
        let limit = args.limit.unwrap_or(50).clamp(1, 100) as usize;
        let records = self
            .services
            .data_resources
            .strategy_bundles(&self.services.principal.id, self.services.session_id)
            .await
            .map_err(strategy_service_error)?;
        let bundles = records
            .into_iter()
            .take(limit)
            .map(|record| {
                let schema: Value =
                    serde_json::from_str(&record.schema_json).unwrap_or(Value::Null);
                json!({
                    "id": record.id,
                    "displayName": record.display_name,
                    "alias": record.alias,
                    "status": record.status,
                    "manifestSchema": schema.get("manifestSchema").cloned().unwrap_or(Value::Null),
                    "policyVersion": schema.get("policyVersion").cloned().unwrap_or(Value::Null),
                    "contentHash": schema.get("contentHash").cloned().unwrap_or(Value::Null),
                    "models": schema.get("models").cloned().unwrap_or(Value::Array(Vec::new())),
                    "lineage": serde_json::from_str::<Value>(&record.lineage_json).unwrap_or(Value::Null),
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({"bundles": bundles}))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadArgs {
    pub resource_id: String,
    pub file: String,
}

pub struct ReadStrategyBundleTool {
    services: Arc<ToolServices>,
}

impl ReadStrategyBundleTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}

impl Tool for ReadStrategyBundleTool {
    const NAME: &'static str = "read_strategy_bundle";
    type Args = ReadArgs;
    type Output = Value;
    type Error = DomainToolError;

    fn description(&self) -> String {
        "读取当前会话一个 AOE 策略包的 manifest、points 或 manifest 声明的模型 CSV 文本（最多 64 KiB）；只接受包内逻辑名，不返回服务器路径，不支持 case.json。".into()
    }

    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "resourceId":{"type":"string","minLength":1,"maxLength":128},
                "file":{"type":"string","minLength":1,"maxLength":256}
            }),
            &["resourceId", "file"],
        )
    }

    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_read_only(true)
    }

    async fn call(
        &self,
        _: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        self.services.require_skill("aoe-strategy").await?;
        require_session_resource(&self.services, &args.resource_id).await?;
        let content = self
            .services
            .data_resources
            .read_strategy_file(&self.services.principal, &args.resource_id, &args.file)
            .await
            .map_err(strategy_service_error)?;
        Ok(json!({"resourceId": args.resource_id, "file": args.file, "content": content}))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelArg {
    pub name: String,
    pub csv: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateArgs {
    pub display_name: String,
    pub alias: String,
    pub models: Vec<ModelArg>,
    pub points_csv: String,
    pub case_json: Option<String>,
    pub explanation: String,
}

pub struct CreateStrategyBundleTool {
    services: Arc<ToolServices>,
}

impl CreateStrategyBundleTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}

impl Tool for CreateStrategyBundleTool {
    const NAME: &'static str = "create_strategy_bundle";
    type Args = CreateArgs;
    type Output = Value;
    type Error = DomainToolError;

    fn description(&self) -> String {
        "把 Agent 生成的 AOE 七列模型 CSV 和 points.csv 发布为当前会话的不可变策略包资源（新 ID/新 hash）；服务端生成统一 schema/schema_version=1 的 manifest 和 canonical ZIP，case 可省略，并做结构与哈希校验。调用前加载 aoe-strategy skill 并读取当前引擎策略文档。".into()
    }

    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "displayName":{"type":"string","minLength":1,"maxLength":200},
                "alias":{"type":"string","minLength":1,"maxLength":128},
                "models":{"type":"array","minItems":1,"maxItems":64,"items":{
                    "type":"object",
                    "properties":{"name":{"type":"string","minLength":1,"maxLength":128},"csv":{"type":"string","minLength":1,"maxLength":1048576}},
                    "required":["name","csv"],
                    "additionalProperties":false
                }},
                "pointsCsv":{"type":"string","minLength":1,"maxLength":1048576},
                "caseJson":{"type":["string","null"],"maxLength":1048576},
                "explanation":{"type":"string","minLength":1,"maxLength":4000}
            }),
            &["displayName", "alias", "models", "pointsCsv", "explanation"],
        )
    }

    async fn call(
        &self,
        _: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        self.services.require_skill("aoe-strategy").await?;
        let explanation = args.explanation.trim();
        if explanation.is_empty() || explanation.chars().count() > 4_000 {
            return Err(DomainToolError::new(
                "strategy_explanation_invalid",
                "策略说明必须为 1 到 4000 个 Unicode 字符",
            ));
        }
        let models = args
            .models
            .into_iter()
            .map(|model| (model.name, model.csv))
            .collect::<Vec<_>>();
        let view = self
            .services
            .data_resources
            .publish_strategy_bundle_from_parts(
                &self.services.principal,
                self.services.session_id,
                args.display_name,
                args.alias,
                models,
                args.points_csv,
                args.case_json,
            )
            .await
            .map_err(strategy_service_error)?;
        self.services
            .writer
            .assistant(&format!(
                "{explanation}\n\n已发布 AOE 策略包 `{}`（ID: {}，内容 hash: {}）。策略包发布后不可原地修改；如需调整请生成新资源。",
                view.display_name,
                view.id,
                view.content_hash
            ))
            .await
            .map_err(|error| DomainToolError::new("strategy_resource_message_failed", error.to_string()))?;
        serde_json::to_value(&view)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindArgs {
    pub configuration_id: i32,
    pub expected_revision: i64,
    pub strategy_resource_id: Option<String>,
}

pub struct BindStudyStrategyTool {
    services: Arc<ToolServices>,
}

impl BindStudyStrategyTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}

impl Tool for BindStudyStrategyTool {
    const NAME: &'static str = "bind_study_strategy";
    type Args = BindArgs;
    type Output = Value;
    type Error = DomainToolError;

    fn description(&self) -> String {
        "把当前会话的 AOE 策略包绑定到 QSTS 研究配置的 strategy 输入，或传 null 恢复原生 QSTS；需要 accurate expectedRevision。最终确认仍由用户按钮完成。".into()
    }

    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "configurationId":{"type":"integer","minimum":1},
                "expectedRevision":{"type":"integer","minimum":1},
                "strategyResourceId":{"type":["string","null"],"minLength":1,"maxLength":128}
            }),
            &["configurationId", "expectedRevision"],
        )
    }

    async fn call(
        &self,
        _: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        self.services.require_skill("aoe-strategy").await?;
        let current = self
            .services
            .study_configurations
            .get(&self.services.principal, args.configuration_id)
            .await?;
        if current.session_id != self.services.session_id {
            return Err(DomainToolError::new("not_found", "研究配置不存在"));
        }
        if let Some(resource_id) = args.strategy_resource_id.as_deref() {
            require_session_resource(&self.services, resource_id).await?;
        }
        let view = self
            .services
            .study_configurations
            .bind_resource(
                &self.services.principal,
                args.configuration_id,
                "strategy",
                BindStudyResourceRequest {
                    expected_revision: args.expected_revision,
                    resource_id: args.strategy_resource_id,
                },
            )
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        let value = serde_json::to_value(&view)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))?;
        self.services
            .writer
            .study_config(StudyConfigCard {
                configuration_id: view.id.to_string(),
                revision: view.revision,
                state: value["status"]
                    .as_str()
                    .unwrap_or("collecting_inputs")
                    .to_string(),
                action_card: value.clone(),
            })
            .await
            .map_err(|error| {
                DomainToolError::new("study_config_message_failed", error.to_string())
            })?;
        Ok(value)
    }
}
