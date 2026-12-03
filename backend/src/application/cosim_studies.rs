//! Z5：多网络 HELICS 研究配置的创建、编辑、冻结与失效。
//!
//! 配置只引用稳定 ID：模板案例、每个网络的 model version、Data 资源、PCC 连接和
//! 结果选择。服务端按当前 HELICS snapshot 与用户会话校验，再持久化 revision；
//! 用户研究不修改公共 sparrowzz 案例。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::auth::UserId;
use crate::db::repositories::{CosimStudyRepo, DataResourceRepo, RepoError, VersionRepo};
use crate::engine_resources::{HelicsCase, HelicsResourceSnapshot};

use super::{ArtifactService, now_ms};

pub const RESULT_DATASETS: &[&str] = &[
    "bus_voltage",
    "pcc_exchange",
    "coupling_status",
    "event",
    "summary",
];
const MANDATORY_RESULTS: &[&str] = &["bus_voltage", "pcc_exchange", "coupling_status", "summary"];
const ALLOWED_DATA_INPUTS: &[&str] = &[
    "scenario.distribution_load_multiplier",
    "scenario.microgrid_load_multiplier",
    "scenario.events",
];

#[derive(Debug)]
pub struct CosimStudyError {
    code: &'static str,
    message: String,
}

impl CosimStudyError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl std::fmt::Display for CosimStudyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CosimStudyError {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CosimStudyConfig {
    pub engine_kind: String,
    pub template_case_id: String,
    pub snapshot_id: String,
    pub federates: Vec<CosimFederate>,
    #[serde(default)]
    pub data_bindings: Vec<CosimDataBinding>,
    #[serde(default)]
    pub structs: Vec<CosimStructBinding>,
    #[serde(default)]
    pub pccs: Vec<CosimPcc>,
    pub result_selection: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CosimFederate {
    pub federate_id: String,
    pub role: String,
    pub model_version_id: Option<i32>,
    pub model_content_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CosimDataBinding {
    pub input_name: String,
    pub resource_id: String,
    pub content_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CosimStructBinding {
    pub input_name: String,
    pub schema_ref: String,
    pub values: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CosimPcc {
    pub pcc_id: String,
    pub from_federate: String,
    pub to_federate: String,
    pub distribution_bus: String,
    pub microgrid_bus: String,
    pub zb_r: f64,
    pub zb_x: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCosimStudyRequest {
    pub session_id: i32,
    pub template_case_id: String,
    pub intent: Value,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCosimStudyRequest {
    pub expected_revision: i64,
    pub config: CosimStudyConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmCosimStudyRequest {
    pub expected_revision: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimStudyView {
    pub id: i32,
    pub session_id: i32,
    pub status: String,
    pub revision: i64,
    pub template_case_id: String,
    pub snapshot_id: String,
    pub intent: Value,
    pub config: CosimStudyConfig,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub confirmed_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub validation_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimTemplateView {
    pub case_id: String,
    pub study: String,
    pub variant: Option<String>,
    pub networks: Vec<String>,
    pub microgrids: Vec<String>,
    pub tick_count: Option<u32>,
    pub step_s: Option<f64>,
    pub pcc_defaults: Vec<CosimPccTemplateView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimPccTemplateView {
    pub microgrid: String,
    pub distribution_bus: String,
    pub microgrid_bus: String,
    pub zb_r: f64,
    pub zb_x: f64,
}

#[derive(Clone)]
pub struct CosimStudyService {
    repo: CosimStudyRepo,
    versions: VersionRepo,
    resources: DataResourceRepo,
    snapshot: Arc<HelicsResourceSnapshot>,
    artifacts: ArtifactService,
}

struct Validation {
    errors: Vec<String>,
    missing_model_bindings: bool,
}

impl CosimStudyService {
    pub fn new(
        repo: CosimStudyRepo,
        versions: VersionRepo,
        resources: DataResourceRepo,
        snapshot: Arc<HelicsResourceSnapshot>,
        artifacts: ArtifactService,
    ) -> Self {
        Self {
            repo,
            versions,
            resources,
            snapshot,
            artifacts,
        }
    }

    /// 当前快照中可用于创建研究的 QSTS 模板。
    pub fn templates(&self) -> Vec<CosimTemplateView> {
        let mut templates: Vec<_> = self
            .snapshot
            .cases
            .iter()
            .filter(|case| case.study == "qsts" && case.status != "disabled")
            .map(|case| CosimTemplateView {
                case_id: case.case_id.clone(),
                study: case.study.clone(),
                variant: case.variant.clone(),
                networks: case.networks.clone(),
                microgrids: case.microgrids.clone(),
                tick_count: case.tick_count,
                step_s: case.step_s,
                pcc_defaults: case
                    .pcc_defaults
                    .iter()
                    .map(|pcc| CosimPccTemplateView {
                        microgrid: pcc.microgrid.clone(),
                        distribution_bus: pcc.distribution_bus.clone(),
                        microgrid_bus: pcc.microgrid_bus.clone(),
                        zb_r: pcc.zb_r,
                        zb_x: pcc.zb_x,
                    })
                    .collect(),
            })
            .collect();
        templates.sort_by(|left, right| left.case_id.cmp(&right.case_id));
        templates
    }

    pub async fn create(
        &self,
        user: &UserId,
        request: CreateCosimStudyRequest,
    ) -> Result<CosimStudyView, CosimStudyError> {
        let case = self.case(&request.template_case_id)?;
        let config = self.default_config(case);
        let config_json = config_json(&config)?;
        let sha = sha256(config_json.as_bytes());
        let intent_json = serde_json::to_string(&request.intent)
            .map_err(|error| CosimStudyError::new("cosim_study_invalid", error.to_string()))?;
        let aggregate = self
            .repo
            .create(
                user,
                crate::db::repositories::NewCosimStudy {
                    session_id: request.session_id,
                    template_case_id: request.template_case_id,
                    helics_snapshot_id: self.snapshot.id.clone(),
                    status: "draft".into(),
                    intent_json,
                    config_json,
                    config_sha256: sha,
                    now_ms: now_ms(),
                },
            )
            .await
            .map_err(map_repo)?;
        self.view(aggregate)
    }

    pub async fn get(&self, user: &UserId, id: i32) -> Result<CosimStudyView, CosimStudyError> {
        let aggregate = self.repo.find(user, id).await.map_err(map_repo)?;
        let view = self.view(aggregate)?;
        self.refresh_validity(user, view).await
    }

    /// 历史分页保留已确认研究，供刷新后恢复旧运行入口。
    pub async fn history(
        &self,
        user: &UserId,
        session_id: i32,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<CosimStudyView>, Option<usize>), CosimStudyError> {
        let limit = limit.clamp(1, 100);
        if offset > i64::MAX as usize {
            return Err(CosimStudyError::new("cosim_study_invalid", "分页偏移超限"));
        }
        let mut rows = self
            .repo
            .history(user, session_id, offset, limit + 1)
            .await
            .map_err(map_repo)?;
        let next = (rows.len() > limit).then_some(offset.saturating_add(limit));
        rows.truncate(limit);
        let mut views = Vec::new();
        for row in rows {
            views.push(self.refresh_validity(user, self.view(row)?).await?);
        }
        Ok((views, next))
    }

    /// 按用户与会话恢复最近保存的配置；确认只表示配置冻结。
    pub async fn latest(
        &self,
        user: &UserId,
        session_id: i32,
    ) -> Result<Option<CosimStudyView>, CosimStudyError> {
        match self.repo.latest(user, session_id).await.map_err(map_repo)? {
            Some(aggregate) => self
                .refresh_validity(user, self.view(aggregate)?)
                .await
                .map(Some),
            None => Ok(None),
        }
    }

    pub async fn update(
        &self,
        user: &UserId,
        id: i32,
        request: UpdateCosimStudyRequest,
    ) -> Result<CosimStudyView, CosimStudyError> {
        let current = self.repo.find(user, id).await.map_err(map_repo)?;
        let session_id = current.study.session_id;
        let validation = self
            .validate_config(user, session_id, &request.config, false)
            .await?;
        if !validation.errors.is_empty() {
            return Err(CosimStudyError::new(
                "cosim_study_invalid",
                validation.errors.join("；"),
            ));
        }
        let status = if validation.missing_model_bindings {
            "draft"
        } else {
            "ready_to_confirm"
        };
        let config_json = config_json(&request.config)?;
        let sha = sha256(config_json.as_bytes());
        let aggregate = self
            .repo
            .update(
                user,
                id,
                crate::db::repositories::CosimStudyRevisionUpdate {
                    expected_revision: request.expected_revision,
                    status: status.into(),
                    config_json,
                    config_sha256: sha,
                    now_ms: now_ms(),
                },
            )
            .await
            .map_err(map_repo)?;
        self.view(aggregate)
    }

    pub async fn confirm(
        &self,
        user: &UserId,
        id: i32,
        expected_revision: i64,
    ) -> Result<CosimStudyView, CosimStudyError> {
        let aggregate = self.repo.find(user, id).await.map_err(map_repo)?;
        let session_id = aggregate.study.session_id;
        let config: CosimStudyConfig = serde_json::from_str(&aggregate.study.config_json)
            .map_err(|error| CosimStudyError::new("cosim_study_invalid", error.to_string()))?;
        let validation = self
            .validate_config(user, session_id, &config, true)
            .await?;
        if !validation.errors.is_empty() {
            return Err(CosimStudyError::new(
                "cosim_study_invalid",
                validation.errors.join("；"),
            ));
        }
        let config_json = config_json(&config)?;
        let sha = sha256(config_json.as_bytes());
        let aggregate = self
            .repo
            .confirm(user, id, expected_revision, &config_json, &sha, now_ms())
            .await
            .map_err(map_repo)?;
        self.view(aggregate)
    }

    pub async fn cancel(
        &self,
        user: &UserId,
        id: i32,
        expected_revision: i64,
    ) -> Result<(), CosimStudyError> {
        self.repo
            .cancel(user, id, expected_revision, now_ms())
            .await
            .map_err(map_repo)
    }

    fn case(&self, template_case_id: &str) -> Result<&HelicsCase, CosimStudyError> {
        self.snapshot
            .cases
            .iter()
            .find(|case| case.case_id == template_case_id)
            .ok_or_else(|| {
                CosimStudyError::new(
                    "cosim_template_missing",
                    format!("HELICS snapshot 没有模板案例 {template_case_id}"),
                )
            })
    }

    fn default_config(&self, case: &HelicsCase) -> CosimStudyConfig {
        let microgrids: BTreeSet<_> = case.microgrids.iter().cloned().collect();
        let distribution = case
            .networks
            .iter()
            .find(|network| !microgrids.contains(*network))
            .cloned()
            .unwrap_or_default();
        let federates = case
            .networks
            .iter()
            .map(|network| CosimFederate {
                federate_id: network.clone(),
                role: if *network == distribution {
                    "distribution".into()
                } else {
                    "microgrid".into()
                },
                model_version_id: None,
                model_content_hash: None,
            })
            .collect();
        let pccs = case
            .pcc_defaults
            .iter()
            .map(|pcc| CosimPcc {
                pcc_id: pcc.microgrid.clone(),
                from_federate: distribution.clone(),
                to_federate: pcc.microgrid.clone(),
                distribution_bus: pcc.distribution_bus.clone(),
                microgrid_bus: pcc.microgrid_bus.clone(),
                zb_r: pcc.zb_r,
                zb_x: pcc.zb_x,
            })
            .collect();
        let mut structs = Vec::new();
        if let (Some(tick_count), Some(step_s)) = (case.tick_count, case.step_s)
            && tick_count > 0
        {
            structs.push(CosimStructBinding {
                input_name: "study.time".into(),
                schema_ref: "psa-helics.input.study_time/1".into(),
                values: json!({
                    "study": "qsts",
                    "step_s": step_s,
                    "end_s": (tick_count.saturating_sub(1)) as f64 * step_s,
                }),
            });
        }
        CosimStudyConfig {
            engine_kind: "psa_helics".into(),
            template_case_id: case.case_id.clone(),
            snapshot_id: self.snapshot.id.clone(),
            federates,
            data_bindings: Vec::new(),
            structs,
            pccs,
            result_selection: RESULT_DATASETS
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    async fn validate_config(
        &self,
        user: &UserId,
        session_id: i32,
        config: &CosimStudyConfig,
        require_complete: bool,
    ) -> Result<Validation, CosimStudyError> {
        let mut errors = Vec::new();
        let mut missing_model_bindings = false;
        if config.engine_kind != "psa_helics" {
            errors.push("engineKind 必须为 psa_helics".into());
        }
        if config.snapshot_id != self.snapshot.id {
            errors.push("snapshotId 不是当前 HELICS 资源快照".into());
        }
        let case = match self.case(&config.template_case_id) {
            Ok(case) => Some(case),
            Err(error) => {
                errors.push(error.to_string());
                None
            }
        };
        if let Some(case) = case {
            let networks: BTreeSet<_> = case.networks.iter().cloned().collect();
            let microgrids: BTreeSet<_> = case.microgrids.iter().cloned().collect();
            let distribution: Vec<_> = case
                .networks
                .iter()
                .filter(|network| !microgrids.contains(*network))
                .cloned()
                .collect();
            if distribution.len() != 1 {
                errors.push("模板必须恰有一个配电网分区".into());
            }
            let distribution = distribution.first().cloned().unwrap_or_default();
            let mut federates = BTreeMap::new();
            for federate in &config.federates {
                if federates
                    .insert(federate.federate_id.clone(), federate)
                    .is_some()
                {
                    errors.push(format!("federate 重复：{}", federate.federate_id));
                }
                if !networks.contains(&federate.federate_id) {
                    errors.push(format!("模板没有网络 {}", federate.federate_id));
                }
                let expected_role = if federate.federate_id == distribution {
                    "distribution"
                } else {
                    "microgrid"
                };
                if federate.role != expected_role {
                    errors.push(format!(
                        "federate {} 角色应为 {expected_role}",
                        federate.federate_id
                    ));
                }
            }
            for network in &networks {
                if !federates.contains_key(network) {
                    errors.push(format!("缺少 federate {network}"));
                }
            }
            let needs_versions = config
                .federates
                .iter()
                .any(|federate| federate.model_version_id.is_some());
            let versions = if needs_versions {
                match self.versions.list_versions(user, session_id).await {
                    Ok(versions) => Some(versions),
                    Err(error) => {
                        errors.push(format!("读取会话模型版本失败：{error:?}"));
                        None
                    }
                }
            } else {
                None
            };
            let mut model_buses = BTreeMap::new();
            for federate in &config.federates {
                let Some(version_id) = federate.model_version_id else {
                    missing_model_bindings = true;
                    if require_complete {
                        errors.push(format!("federate {} 未绑定模型版本", federate.federate_id));
                    }
                    continue;
                };
                if let Some(versions) = &versions {
                    match versions
                        .iter()
                        .find(|version| version.version.id == version_id)
                    {
                        Some(version) => {
                            if let Some(bus) = version
                                .dataframes
                                .iter()
                                .find(|table| table.table_name == "bus")
                            {
                                match self.read_parquet(user, bus.artifact_id, Some("id")).await {
                                    Ok((_, rows)) => {
                                        // HELICS 母线身份按 ASCII 大小写比较；只归一比较键，保留模型和配置原字节。
                                        let mut buses = BTreeSet::new();
                                        for row in rows {
                                            match row.first().and_then(Value::as_str) {
                                                Some(id)
                                                    if !id.is_empty()
                                                        && buses
                                                            .insert(id.to_ascii_lowercase()) => {}
                                                _ => errors.push(format!(
                                                    "网络 {} 母线 id 为空或重复",
                                                    federate.federate_id
                                                )),
                                            }
                                        }
                                        model_buses.insert(federate.federate_id.clone(), buses);
                                    }
                                    Err(error) => errors.push(format!(
                                        "读取网络 {} 母线失败：{error}",
                                        federate.federate_id
                                    )),
                                }
                            }
                            if let Some(hash) = &federate.model_content_hash
                                && hash != &version.version.content_hash
                            {
                                errors.push(format!(
                                    "federate {} 模型内容 hash 不一致",
                                    federate.federate_id
                                ));
                            }
                            let tables: BTreeSet<_> = version
                                .dataframes
                                .iter()
                                .map(|table| table.table_name.as_str())
                                .collect();
                            for required in ["bus", "line", "linecode", "load"] {
                                if !tables.contains(required) {
                                    errors.push(format!(
                                        "federate {} 模型版本缺少 {required}",
                                        federate.federate_id
                                    ));
                                }
                            }
                            if federate.federate_id == distribution {
                                if !tables.contains("voltage_source") {
                                    errors.push("配电网模型版本缺少 voltage_source".into());
                                }
                            } else if !tables.contains("current_source") {
                                errors.push(format!(
                                    "微电网 {} 模型版本缺少 current_source",
                                    federate.federate_id
                                ));
                            }
                        }
                        None => errors.push(format!(
                            "federate {} 的模型版本不属于当前会话",
                            federate.federate_id
                        )),
                    }
                }
            }
            let pcc_ids: BTreeSet<_> = microgrids.iter().cloned().collect();
            let mut seen_pccs = BTreeSet::new();
            for pcc in &config.pccs {
                if !seen_pccs.insert(pcc.pcc_id.clone()) {
                    errors.push(format!("PCC 重复：{}", pcc.pcc_id));
                }
                if !pcc_ids.contains(&pcc.pcc_id) {
                    errors.push(format!("PCC {} 不是模板微电网", pcc.pcc_id));
                }
                if pcc.from_federate != distribution || pcc.to_federate != pcc.pcc_id {
                    errors.push(format!("PCC {} 两侧 federate 绑定错误", pcc.pcc_id));
                }
                if pcc.distribution_bus.trim().is_empty() || pcc.microgrid_bus.trim().is_empty() {
                    errors.push(format!("PCC {} 母线不能为空", pcc.pcc_id));
                }
                for (network, bus) in [
                    (&pcc.from_federate, &pcc.distribution_bus),
                    (&pcc.to_federate, &pcc.microgrid_bus),
                ] {
                    if let Some(buses) = model_buses.get(network)
                        && !buses.contains(&bus.to_ascii_lowercase())
                    {
                        errors.push(format!(
                            "PCC {} 母线 {bus} 不属于所选网络 {network} 模型",
                            pcc.pcc_id
                        ));
                    }
                }
                if !pcc.zb_r.is_finite()
                    || !pcc.zb_x.is_finite()
                    || pcc.zb_r < 0.0
                    || pcc.zb_x < 0.0
                {
                    errors.push(format!("PCC {} 接口阻抗必须为非负有限值", pcc.pcc_id));
                }
            }
            for microgrid in &microgrids {
                if !seen_pccs.contains(microgrid) {
                    errors.push(format!("缺少微电网 {microgrid} 的 PCC"));
                }
            }
        }
        let mut binding_names = BTreeSet::new();
        for binding in &config.data_bindings {
            if !ALLOWED_DATA_INPUTS.contains(&binding.input_name.as_str()) {
                errors.push(format!("不支持的 Data 输入 {}", binding.input_name));
            }
            if !binding_names.insert(binding.input_name.as_str()) {
                errors.push(format!("Data 输入重复：{}", binding.input_name));
            }
            match self.resources.find(user, &binding.resource_id, true).await {
                Ok(row) => {
                    let resource = &row.resource;
                    if resource.session_id != session_id {
                        errors.push(format!("资源 {} 不属于当前会话", binding.resource_id));
                    }
                    if resource.status != "live" || resource.deleted_at_ms.is_some() {
                        errors.push(format!("资源 {} 已失效", binding.resource_id));
                    }
                    if let Some(hash) = &binding.content_hash
                        && hash != &row.normalized_sha256
                    {
                        errors.push(format!("资源 {} 内容 hash 不一致", binding.resource_id));
                    }
                    let expected_ref = format!(
                        "psa-helics.input.{}/1",
                        binding.input_name.trim_start_matches("scenario.")
                    );
                    if resource
                        .declared_schema_ref
                        .as_deref()
                        .is_some_and(|schema_ref| schema_ref != expected_ref)
                    {
                        errors.push(format!(
                            "资源 {} schemaRef 与输入类型不一致",
                            binding.resource_id
                        ));
                    }
                    if let Some(artifact) = resource.normalized_artifact_id {
                        match self.read_parquet(user, artifact, None).await {
                            Ok((schema, rows)) => {
                                validate_data(binding, &schema, &rows, case, &mut errors)
                            }
                            Err(error) => errors
                                .push(format!("读取资源 {} 失败：{error}", binding.resource_id)),
                        }
                    } else {
                        errors.push(format!("资源 {} 缺少规范 artifact", binding.resource_id));
                    }
                }
                Err(RepoError::NotFound) => {
                    errors.push(format!("资源 {} 不存在", binding.resource_id));
                }
                Err(error) => {
                    errors.push(format!("读取资源 {} 失败：{error}", binding.resource_id))
                }
            }
        }
        let mut struct_names = BTreeSet::new();
        for value in &config.structs {
            if value.input_name != "study.time" {
                errors.push(format!("不支持的 Struct 输入 {}", value.input_name));
            }
            if !struct_names.insert(value.input_name.as_str()) {
                errors.push(format!("Struct 输入重复：{}", value.input_name));
            }
            if value.input_name == "study.time" {
                if value.schema_ref != "psa-helics.input.study_time/1" {
                    errors.push("study.time schemaRef 不合法".into());
                }
                if value.values.get("study").and_then(Value::as_str) != Some("qsts")
                    || value
                        .values
                        .as_object()
                        .is_none_or(|values| values.len() != 3)
                {
                    errors.push("study.time 必须仅包含 study=qsts、step_s、end_s".into());
                }
                let step = value.values.get("step_s").and_then(Value::as_f64);
                let end = value.values.get("end_s").and_then(Value::as_f64);
                match (step, end, case.and_then(|case| case.tick_count)) {
                    (Some(step), Some(end), Some(ticks))
                        if step.is_finite()
                            && end.is_finite()
                            && step > 0.0
                            && end >= 0.0
                            && ticks > 0 =>
                    {
                        let expected = (ticks.saturating_sub(1)) as f64 * step;
                        if (expected - end).abs() > 1e-6 * step.max(1.0) {
                            errors.push("study.time 与模板 tick 数不一致".into());
                        }
                        if case.and_then(|case| case.step_s) != Some(step) {
                            errors.push("study.time step_s 必须与当前模板一致".into());
                        }
                    }
                    _ => errors.push("study.time 必须包含正 step_s 和 end_s".into()),
                }
            }
        }
        if !struct_names.contains("study.time") {
            errors.push("缺少必需 Struct 输入 study.time".into());
        }
        let mut results = BTreeSet::new();
        for dataset in &config.result_selection {
            if !RESULT_DATASETS.contains(&dataset.as_str()) {
                errors.push(format!("未知结果 dataset {dataset}"));
            }
            if !results.insert(dataset.as_str()) {
                errors.push(format!("结果 dataset 重复：{dataset}"));
            }
        }
        for required in MANDATORY_RESULTS {
            if !results.contains(required) {
                errors.push(format!("缺少必需结果 {required}"));
            }
        }
        Ok(Validation {
            errors,
            missing_model_bindings,
        })
    }

    /// 只从用户拥有的不可变 artifact 读取，扫描上限防止配置请求无界占用内存。
    async fn read_parquet(
        &self,
        user: &UserId,
        artifact: i32,
        column: Option<&str>,
    ) -> Result<(Arc<arrow_schema::Schema>, Vec<Vec<Value>>), CosimStudyError> {
        use parquet::arrow::{ProjectionMask, arrow_reader::ParquetRecordBatchReaderBuilder};
        let scope = self.repo.storage_scope_id(user).await.map_err(map_repo)?;
        let file = self
            .artifacts
            .open_owned(scope, artifact)
            .await
            .map_err(|error| invalid(error.to_string()))?;
        let column = column.map(str::to_owned);
        tokio::task::spawn_blocking(move || {
            let mut builder = ParquetRecordBatchReaderBuilder::try_new(file)
                .map_err(|error| invalid(error.to_string()))?;
            if builder.metadata().file_metadata().num_rows() > 1_000_000 {
                return Err(invalid("配置输入超过一百万行扫描上限"));
            }
            if let Some(column) = &column {
                builder
                    .schema()
                    .index_of(column)
                    .map_err(|error| invalid(error.to_string()))?;
                let mask = ProjectionMask::columns(builder.parquet_schema(), [column.as_str()]);
                builder = builder.with_projection(mask);
            }
            let schema = builder.schema().clone();
            let mut rows = Vec::new();
            let mut diagnostics = BTreeMap::new();
            for batch in builder
                .build()
                .map_err(|error| invalid(error.to_string()))?
            {
                let batch = batch.map_err(|error| invalid(error.to_string()))?;
                for row in 0..batch.num_rows() {
                    rows.push(
                        batch
                            .columns()
                            .iter()
                            .map(|column| {
                                super::dataframe_reader::value(
                                    column.as_ref(),
                                    row,
                                    &mut diagnostics,
                                )
                                .map_err(|error| invalid(error.to_string()))
                            })
                            .collect::<Result<Vec<_>, _>>()?,
                    );
                }
            }
            Ok((schema, rows))
        })
        .await
        .map_err(|error| invalid(error.to_string()))?
    }

    async fn refresh_validity(
        &self,
        user: &UserId,
        view: CosimStudyView,
    ) -> Result<CosimStudyView, CosimStudyError> {
        if !matches!(view.status.as_str(), "draft" | "ready_to_confirm") {
            return Ok(view);
        }
        let validation = self
            .validate_config(user, view.session_id, &view.config, false)
            .await?;
        if validation.errors.is_empty() {
            return Ok(view);
        }
        self.repo
            .invalidate(user, view.id, now_ms())
            .await
            .map_err(map_repo)?;
        let aggregate = self.repo.find(user, view.id).await.map_err(map_repo)?;
        let mut view = self.view(aggregate)?;
        view.validation_errors = validation.errors;
        Ok(view)
    }

    fn view(
        &self,
        aggregate: crate::db::repositories::CosimStudyAggregate,
    ) -> Result<CosimStudyView, CosimStudyError> {
        let config: CosimStudyConfig = serde_json::from_str(&aggregate.study.config_json)
            .map_err(|error| CosimStudyError::new("cosim_study_invalid", error.to_string()))?;
        let intent: Value = serde_json::from_str(&aggregate.study.intent_json)
            .map_err(|error| CosimStudyError::new("cosim_study_invalid", error.to_string()))?;
        Ok(CosimStudyView {
            id: aggregate.study.id,
            session_id: aggregate.study.session_id,
            status: aggregate.study.status,
            revision: aggregate.study.revision,
            template_case_id: aggregate.study.template_case_id,
            snapshot_id: aggregate.study.helics_snapshot_id,
            intent,
            config,
            created_at_ms: aggregate.study.created_at_ms,
            updated_at_ms: aggregate.study.updated_at_ms,
            confirmed_at_ms: aggregate.study.confirmed_at_ms,
            validation_errors: Vec::new(),
        })
    }
}

fn invalid(message: impl Into<String>) -> CosimStudyError {
    CosimStudyError::new("cosim_study_invalid", message)
}

fn validate_data(
    binding: &CosimDataBinding,
    schema: &arrow_schema::Schema,
    rows: &[Vec<Value>],
    case: Option<&HelicsCase>,
    errors: &mut Vec<String>,
) {
    use arrow_schema::DataType;
    let expected = match binding.input_name.as_str() {
        "scenario.distribution_load_multiplier" => vec![
            ("tick", DataType::UInt64, false, None),
            ("multiplier", DataType::Float64, false, Some("pu")),
        ],
        "scenario.microgrid_load_multiplier" => vec![
            ("microgrid", DataType::Utf8, false, None),
            ("tick", DataType::UInt64, false, None),
            ("multiplier", DataType::Float64, false, Some("pu")),
        ],
        "scenario.events" => vec![
            ("federate_id", DataType::Utf8, false, None),
            ("event_id", DataType::Utf8, false, None),
            ("tick", DataType::UInt64, false, None),
            ("element", DataType::Utf8, true, None),
            ("phase", DataType::Utf8, true, None),
            ("action", DataType::Utf8, false, None),
            ("value", DataType::Float64, true, None),
        ],
        _ => return,
    };
    if schema.fields().len() != expected.len()
        || schema.fields().iter().zip(&expected).enumerate().any(
            |(index, (actual, (name, dtype, nullable, unit)))| {
                let dtype_matches = actual.data_type() == dtype
                    || *dtype == DataType::Utf8
                        && matches!(actual.data_type(), DataType::LargeUtf8 | DataType::Utf8View);
                let unit_conflicts = actual
                    .metadata()
                    .get("unit")
                    .is_some_and(|actual| Some(actual.as_str()) != *unit);
                // Arrow 可空标记不表示本次存在空值；单位缺失时使用已校验输入类型的注册表单位。
                actual.name() != name
                    || !dtype_matches
                    || unit_conflicts
                    || !*nullable && rows.iter().any(|row| row[index].is_null())
            },
        )
    {
        errors.push(format!(
            "资源 {} 的列顺序、类型、空值约束或单位与 {} 不一致",
            binding.resource_id, binding.input_name
        ));
        return;
    }
    if binding.input_name == "scenario.events" {
        if !rows.is_empty() {
            errors.push("当前引擎尚不支持非空 scenario.events".into());
        }
        return;
    }
    let Some(case) = case else { return };
    let ticks = u64::from(case.tick_count.unwrap_or(0));
    let microgrid = binding.input_name == "scenario.microgrid_load_multiplier";
    let mut keys = BTreeSet::new();
    for row in rows {
        let (network, tick, multiplier) = if microgrid {
            (row[0].as_str(), row[1].as_u64(), row[2].as_f64())
        } else {
            (Some(""), row[0].as_u64(), row[1].as_f64())
        };
        match (network, tick, multiplier) {
            (Some(network), Some(tick), Some(multiplier))
                if tick < ticks
                    && multiplier.is_finite()
                    && multiplier >= 0.0
                    && (!microgrid || case.microgrids.iter().any(|id| id == network))
                    && keys.insert((network.to_owned(), tick)) => {}
            _ => {
                errors.push(format!(
                    "资源 {} 存在无效倍率、tick、微电网外键或重复主键",
                    binding.resource_id
                ));
                return;
            }
        }
    }
    let networks = if microgrid { case.microgrids.len() } else { 1 };
    if keys.len() as u64 != ticks.saturating_mul(networks as u64) {
        errors.push(format!(
            "资源 {} 未覆盖全部网络与 tick",
            binding.resource_id
        ));
    }
}

fn config_json(config: &CosimStudyConfig) -> Result<String, CosimStudyError> {
    serde_json::to_string(config)
        .map_err(|error| CosimStudyError::new("cosim_study_invalid", error.to_string()))
}

fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn map_repo(error: RepoError) -> CosimStudyError {
    match error {
        RepoError::NotFound => CosimStudyError::new("not_found", "研究配置不存在"),
        RepoError::VersionConflict => {
            CosimStudyError::new("cosim_revision_stale", "研究配置 revision 已变化")
        }
        RepoError::InvalidState(message) => CosimStudyError::new("cosim_study_state", message),
        other => CosimStudyError::new("internal_error", other.to_string()),
    }
}
