//! Z6：Agent 的 HELICS 模板、研究配置、运行与结果读取工具。
//!
//! 工具只接受稳定 ID、revision 和受控配置；所有执行仍经 CosimEngine adapter。

use std::sync::Arc;

use rig::completion::ToolAnnotations;
use rig::tool::{Tool, ToolContext};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::application::{
    CosimDataBinding, CosimFederate, CosimPcc, CosimStructBinding, CosimStudyConfig,
    StartCosimRunRequest, UpdateCosimStudyRequest,
};

use super::ToolServices;
use super::support::{DomainToolError, object_schema};

fn study_service(
    services: &ToolServices,
) -> Result<&crate::application::CosimStudyService, DomainToolError> {
    services
        .cosim_studies
        .as_ref()
        .ok_or_else(|| DomainToolError::new("helics_unavailable", "HELICS 联合仿真未配置"))
}

fn execution_service(
    services: &ToolServices,
) -> Result<&crate::application::CosimExecutionService, DomainToolError> {
    services
        .cosim_execution
        .as_ref()
        .ok_or_else(|| DomainToolError::new("helics_unavailable", "HELICS 联合仿真未配置"))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EmptyArgs {}

pub struct ListCosimTemplatesTool {
    services: Arc<ToolServices>,
}
impl ListCosimTemplatesTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for ListCosimTemplatesTool {
    const NAME: &'static str = "list_cosim_templates";
    type Args = EmptyArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "列出当前 HELICS snapshot 中的 QSTS 模板、网络、微电网、tick 和默认 PCC；返回稳定 caseId。"
            .into()
    }
    fn parameters(&self) -> Value {
        object_schema(json!({}), &[])
    }
    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_read_only(true)
    }
    async fn call(&self, _: &mut ToolContext, _: EmptyArgs) -> Result<Value, Self::Error> {
        let templates = study_service(&self.services)?.templates();
        serde_json::to_value(templates)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareArgs {
    pub template_case_id: String,
    pub intent: Value,
}
pub struct PrepareCosimStudyTool {
    services: Arc<ToolServices>,
}
impl PrepareCosimStudyTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for PrepareCosimStudyTool {
    const NAME: &'static str = "prepare_cosim_study";
    type Args = PrepareArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "以 QSTS 模板创建当前会话的 HELICS 研究草稿；返回 studyId、revision 和完整配置，随后用 update_cosim_study 绑定模型版本/资源/PCC。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "templateCaseId":{"type":"string"},
                "intent":{"type":["object","null"]}
            }),
            &["templateCaseId"],
        )
    }
    async fn call(&self, _: &mut ToolContext, args: PrepareArgs) -> Result<Value, Self::Error> {
        let view = study_service(&self.services)?
            .create(
                &self.services.principal.id,
                crate::application::CreateCosimStudyRequest {
                    session_id: self.services.session_id,
                    template_case_id: args.template_case_id,
                    intent: args.intent,
                },
            )
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        serde_json::to_value(view)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateArgs {
    pub study_id: i32,
    pub expected_revision: i64,
    pub federates: Vec<CosimFederate>,
    #[serde(default)]
    pub data_bindings: Option<Vec<CosimDataBinding>>,
    #[serde(default)]
    pub structs: Option<Vec<CosimStructBinding>>,
    #[serde(default)]
    pub pccs: Option<Vec<CosimPcc>>,
    #[serde(default)]
    pub result_selection: Option<Vec<String>>,
}
pub struct UpdateCosimStudyTool {
    services: Arc<ToolServices>,
}
impl UpdateCosimStudyTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for UpdateCosimStudyTool {
    const NAME: &'static str = "update_cosim_study";
    type Args = UpdateArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "按 expectedRevision 更新 HELICS 研究配置：每 federate 模型版本、Data 资源绑定、PCC 连接和结果选择。只接受稳定 ID；服务端重新校验模板/网络/资源闭包。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "studyId":{"type":"integer"},
                "expectedRevision":{"type":"integer","minimum":1},
                "federates":{"type":"array"},
                "dataBindings":{"type":["array","null"]},
                "structs":{"type":["array","null"]},
                "pccs":{"type":["array","null"]},
                "resultSelection":{"type":["array","null"]}
            }),
            &["studyId", "expectedRevision", "federates"],
        )
    }
    async fn call(&self, _: &mut ToolContext, args: UpdateArgs) -> Result<Value, Self::Error> {
        let service = study_service(&self.services)?;
        let current = service
            .get(&self.services.principal.id, args.study_id)
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        require_session(&self.services, current.session_id)?;
        if current.revision != args.expected_revision {
            return Err(DomainToolError::new(
                "cosim_revision_stale",
                "研究配置 revision 已变化",
            ));
        }
        let config = CosimStudyConfig {
            engine_kind: current.config.engine_kind,
            template_case_id: current.config.template_case_id,
            snapshot_id: current.config.snapshot_id,
            federates: args.federates,
            data_bindings: args.data_bindings.unwrap_or(current.config.data_bindings),
            structs: args.structs.unwrap_or(current.config.structs),
            pccs: args.pccs.unwrap_or(current.config.pccs),
            result_selection: args
                .result_selection
                .unwrap_or(current.config.result_selection),
        };
        let view = service
            .update(
                &self.services.principal.id,
                args.study_id,
                UpdateCosimStudyRequest {
                    expected_revision: args.expected_revision,
                    config,
                },
            )
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        serde_json::to_value(view)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunArgs {
    pub study_id: i32,
    pub client_run_id: String,
}
pub struct RunCosimStudyTool {
    services: Arc<ToolServices>,
}
impl RunCosimStudyTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for RunCosimStudyTool {
    const NAME: &'static str = "run_cosim_study";
    type Args = RunArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "启动已确认的 HELICS 研究；返回 runId 和 queued 状态。用 get_cosim_run 查询进度/失败，用 read_cosim_dataset 读取成功结果。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(
            json!({"studyId":{"type":"integer"},"clientRunId":{"type":"string","minLength":1}}),
            &["studyId", "clientRunId"],
        )
    }
    async fn call(&self, _: &mut ToolContext, args: RunArgs) -> Result<Value, Self::Error> {
        let study = study_service(&self.services)?
            .get(&self.services.principal.id, args.study_id)
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        require_session(&self.services, study.session_id)?;
        if !self.services.cosim_run_authorized {
            return Err(DomainToolError::new(
                "cosim_run_authorization_required",
                "仅当前用户明确请求仿真时才能启动已由用户确认的配置",
            ));
        }
        let view = execution_service(&self.services)?
            .start(
                &self.services.principal,
                args.study_id,
                StartCosimRunRequest {
                    client_run_id: args.client_run_id,
                },
            )
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        serde_json::to_value(view)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetRunArgs {
    pub run_id: i32,
}
pub struct GetCosimRunTool {
    services: Arc<ToolServices>,
}
impl GetCosimRunTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for GetCosimRunTool {
    const NAME: &'static str = "get_cosim_run";
    type Args = GetRunArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "读取 HELICS 运行状态、stage、错误和已发布 dataset 清单；不返回服务器路径。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(json!({"runId":{"type":"integer"}}), &["runId"])
    }
    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_read_only(true)
    }
    async fn call(&self, _: &mut ToolContext, args: GetRunArgs) -> Result<Value, Self::Error> {
        let view = execution_service(&self.services)?
            .get(&self.services.principal.id, args.run_id)
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        require_session(&self.services, view.session_id)?;
        serde_json::to_value(view)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadDatasetArgs {
    pub run_id: i32,
    pub dataset: String,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}
pub struct ReadCosimDatasetTool {
    services: Arc<ToolServices>,
}
impl ReadCosimDatasetTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for ReadCosimDatasetTool {
    const NAME: &'static str = "read_cosim_dataset";
    type Args = ReadDatasetArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "按 runId/dataset 分页读取 HELICS 结果 Parquet（最多 500 行）；只返回 schema 和行数据，不返回路径。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "runId":{"type":"integer"},
                "dataset":{"type":"string"},
                "offset":{"type":["integer","null"],"minimum":0},
                "limit":{"type":["integer","null"],"minimum":1,"maximum":500}
            }),
            &["runId", "dataset"],
        )
    }
    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_read_only(true)
    }
    async fn call(&self, _: &mut ToolContext, args: ReadDatasetArgs) -> Result<Value, Self::Error> {
        let run = execution_service(&self.services)?
            .get(&self.services.principal.id, args.run_id)
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        require_session(&self.services, run.session_id)?;
        let page = execution_service(&self.services)?
            .dataset_page(
                &self.services.principal.id,
                args.run_id,
                &args.dataset,
                args.offset.unwrap_or(0),
                args.limit.unwrap_or(100),
            )
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        serde_json::to_value(page)
            .map_err(|error| DomainToolError::new("serialization_error", error.to_string()))
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListStudiesArgs {
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}
pub struct ListCosimStudiesTool {
    services: Arc<ToolServices>,
}
impl ListCosimStudiesTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for ListCosimStudiesTool {
    const NAME: &'static str = "list_cosim_studies";
    type Args = ListStudiesArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "分页列出当前会话的 HELICS 研究配置（最新在前，已取消隐藏）；返回 studyId、状态、revision、模板和时间，用于刷新后恢复研究、运行和结果。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "offset":{"type":["integer","null"],"minimum":0},
                "limit":{"type":["integer","null"],"minimum":1,"maximum":100}
            }),
            &[],
        )
    }
    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_read_only(true)
    }
    async fn call(&self, _: &mut ToolContext, args: ListStudiesArgs) -> Result<Value, Self::Error> {
        let (studies, next) = study_service(&self.services)?
            .history(
                &self.services.principal.id,
                self.services.session_id,
                args.offset.unwrap_or(0),
                args.limit.unwrap_or(20),
            )
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        Ok(json!({
            "studies": studies.into_iter().map(|study| json!({
                "studyId": study.id.to_string(),
                "status": study.status,
                "revision": study.revision,
                "templateCaseId": study.template_case_id,
                "updatedAt": crate::application::ms_to_iso(study.updated_at_ms),
                "confirmedAt": study.confirmed_at_ms.map(crate::application::ms_to_iso),
            })).collect::<Vec<_>>(),
            "nextOffset": next,
        }))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListRunsArgs {
    pub study_id: i32,
}
pub struct ListCosimRunsTool {
    services: Arc<ToolServices>,
}
impl ListCosimRunsTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for ListCosimRunsTool {
    const NAME: &'static str = "list_cosim_runs";
    type Args = ListRunsArgs;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "列出指定 HELICS 研究已启动的运行（最新在前）；返回 runId、状态、stage 和已发布 datasetId，不返回路径。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(
            json!({"studyId":{"type":"integer","minimum":1}}),
            &["studyId"],
        )
    }
    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_read_only(true)
    }
    async fn call(&self, _: &mut ToolContext, args: ListRunsArgs) -> Result<Value, Self::Error> {
        let study = study_service(&self.services)?
            .get(&self.services.principal.id, args.study_id)
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        require_session(&self.services, study.session_id)?;
        let runs = execution_service(&self.services)?
            .list_for_study(&self.services.principal.id, args.study_id)
            .await
            .map_err(|error| DomainToolError::new(error.code(), error.to_string()))?;
        Ok(json!({
            "runs": runs.into_iter().map(|run| json!({
                "runId": run.id.to_string(),
                "studyId": run.study_id.to_string(),
                "status": run.status,
                "stage": run.stage,
                "createdAt": crate::application::ms_to_iso(run.created_at_ms),
                "startedAt": run.started_at_ms.map(crate::application::ms_to_iso),
                "finishedAt": run.finished_at_ms.map(crate::application::ms_to_iso),
                "datasets": run.datasets.into_iter().map(|dataset| json!({
                    "datasetId": dataset.dataset_id,
                    "name": dataset.name,
                    "rowCount": dataset.row_count,
                    "sizeBytes": dataset.size_bytes,
                    "schemaHash": dataset.schema_hash,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }))
    }
}

/// 工具资源必须属于本次对话；其他会话与不存在资源统一隐藏。
fn require_session(services: &ToolServices, session_id: i32) -> Result<(), DomainToolError> {
    if services.session_id != session_id {
        return Err(DomainToolError::new("not_found", "资源不存在"));
    }
    Ok(())
}
