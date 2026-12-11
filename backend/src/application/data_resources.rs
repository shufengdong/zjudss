use std::collections::BTreeMap;
use std::fs::File;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::auth::{CurrentUser, UserId};
use crate::db::repositories::{
    DataResourceRepo, NewStrategyResourceInput, PromoteDatasetInput, RepoError, ResourcePageRow,
};
use crate::engine_resources::EngineResourceSnapshot;
use crate::ingestion::{ExtractedTree, validate_aoe_bundle, write_canonical_aoe_bundle};

use super::dataframe_reader::{DataFrameReadError, DataFrameReadSource, ParquetDataFrameReader};
use super::resource_alias::{
    AliasError, AliasPurpose, ResourceAliasPolicy, default_alias, normalize_alias,
};
use super::{
    ArtifactError, ArtifactMetadata, ArtifactService, CandidatePurpose, UploadBatchError, now_ms,
};

#[path = "data_resource_deletion.rs"]
mod data_resource_deletion;
#[path = "data_resource_parquet.rs"]
pub(crate) mod data_resource_parquet;
#[path = "data_resource_replacement.rs"]
mod data_resource_replacement;

pub use self::data_resource_deletion::{DataResourceDeletionPreview, DeletedDataResource};
pub use self::data_resource_replacement::StructuredReplacementPreview;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataResourceView {
    pub id: String,
    pub session_id: String,
    pub display_name: String,
    pub alias: String,
    pub status: String,
    pub declared_schema_ref: Option<String>,
    pub source_kind: String,
    pub resource_kind: String,
    pub schema: Value,
    pub schema_hash: String,
    pub content_hash: String,
    pub row_count: i64,
    pub size_bytes: i64,
    pub original_available: bool,
    pub source_batch_id: Option<String>,
    pub source_model_version_id: Option<String>,
    pub replaced_by_resource_id: Option<String>,
    pub lineage: Value,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataResourcePage {
    pub resources: Vec<DataResourceView>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataResourceRows {
    pub resource_id: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub next_cursor: Option<String>,
    pub diagnostics: BTreeMap<String, u64>,
}

pub struct DataResourceDownload {
    pub file: File,
    pub file_name: String,
    pub media_type: &'static str,
}

#[derive(Debug)]
pub enum DataResourceError {
    NotFound,
    Invalid(&'static str, String),
    Stale,
    Repository(RepoError),
    Artifact(ArtifactError),
    Upload(UploadBatchError),
    Read(&'static str, String),
    Io(std::io::Error),
}

impl DataResourceError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Invalid(code, _) => code,
            Self::Stale => "resource_stale",
            Self::Repository(RepoError::NotFound) => "not_found",
            Self::Repository(RepoError::QuotaExceeded)
            | Self::Artifact(ArtifactError::QuotaExceeded) => "storage_quota_exceeded",
            Self::Repository(RepoError::InvalidState(message))
                if message == "deletion_impact_changed" =>
            {
                "deletion_impact_changed"
            }
            Self::Repository(RepoError::InvalidState(message))
                if message == "invalid_deletion_impact_token" =>
            {
                "invalid_deletion_impact_token"
            }
            Self::Repository(RepoError::InvalidState(message))
                if message == "resource_alias_conflict" =>
            {
                "resource_alias_conflict"
            }
            Self::Repository(RepoError::InvalidState(message)) if message == "resource_stale" => {
                "resource_stale"
            }
            Self::Repository(RepoError::InvalidState(message))
                if message == "draft_revision_conflict" =>
            {
                "draft_revision_conflict"
            }
            Self::Repository(RepoError::InvalidState(message))
                if message == "idempotency_conflict" =>
            {
                "idempotency_conflict"
            }
            Self::Repository(RepoError::InvalidState(message))
                if message == "upload_state_invalid" =>
            {
                "upload_state_invalid"
            }
            Self::Repository(RepoError::InvalidState(message))
                if message == "replacement_preview_invalid" =>
            {
                "replacement_preview_invalid"
            }
            Self::Upload(error) => match error.code() {
                "not_found" => "not_found",
                "upload_batch_expired" => "upload_batch_expired",
                "upload_candidate_invalid" => "upload_candidate_invalid",
                "upload_state_invalid" => "upload_state_invalid",
                "idempotency_conflict" => "idempotency_conflict",
                "storage_quota_exceeded" => "storage_quota_exceeded",
                _ => "upload_invalid",
            },
            Self::Read(code, _) => code,
            _ => "data_resource_error",
        }
    }
}

impl std::fmt::Display for DataResourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(formatter, "资源不存在"),
            Self::Invalid(_, message) => write!(formatter, "{message}"),
            Self::Stale => write!(formatter, "资源内容已变化，请重新预览"),
            Self::Repository(error) => write!(formatter, "{error}"),
            Self::Artifact(error) => write!(formatter, "{error}"),
            Self::Upload(error) => write!(formatter, "{error}"),
            Self::Read(_, error) => write!(formatter, "{error}"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for DataResourceError {}
impl From<RepoError> for DataResourceError {
    fn from(value: RepoError) -> Self {
        if matches!(value, RepoError::NotFound) {
            Self::NotFound
        } else {
            Self::Repository(value)
        }
    }
}
impl From<ArtifactError> for DataResourceError {
    fn from(value: ArtifactError) -> Self {
        Self::Artifact(value)
    }
}
impl From<UploadBatchError> for DataResourceError {
    fn from(value: UploadBatchError) -> Self {
        Self::Upload(value)
    }
}
impl From<DataFrameReadError> for DataResourceError {
    fn from(value: DataFrameReadError) -> Self {
        let code = match value {
            DataFrameReadError::InvalidCursor | DataFrameReadError::InvalidPage(_) => {
                "invalid_page"
            }
            DataFrameReadError::NotFound => "not_found",
            DataFrameReadError::TooManyRows(_) => "dataframe_read_failed",
            DataFrameReadError::Storage(_) => "dataframe_read_failed",
        };
        Self::Read(code, value.to_string())
    }
}
impl From<std::io::Error> for DataResourceError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

#[derive(Clone)]
pub struct DataResourceService {
    repo: DataResourceRepo,
    artifacts: ArtifactService,
    reader: ParquetDataFrameReader,
    snapshot: Arc<EngineResourceSnapshot>,
}

impl DataResourceService {
    pub(crate) fn artifact_store(&self) -> &crate::storage::ArtifactStore {
        self.artifacts.store()
    }

    pub fn new(
        repo: DataResourceRepo,
        artifacts: ArtifactService,
        snapshot: Arc<EngineResourceSnapshot>,
    ) -> Self {
        Self {
            repo,
            reader: ParquetDataFrameReader::new(artifacts.clone()),
            artifacts,
            snapshot,
        }
    }

    pub async fn revalidate_user_aliases(&self, user: &UserId) -> Result<usize, DataResourceError> {
        let resources = self.repo.list_current_for_user(user).await?;
        let mut marked = 0;
        for resource in resources {
            if resource.status == "live"
                && matches!(
                    self.validate_alias(
                        &resource.alias,
                        CandidatePurpose::DataResource,
                        resource.declared_schema_ref.as_deref(),
                    ),
                    Err(DataResourceError::Invalid("resource_alias_reserved", _))
                )
            {
                self.repo
                    .mark_needs_rename(user, &resource.id, now_ms())
                    .await?;
                marked += 1;
            }
        }
        Ok(marked)
    }

    pub async fn list(
        &self,
        user: &CurrentUser,
        session_id: i32,
        cursor: Option<String>,
        limit: u16,
    ) -> Result<DataResourcePage, DataResourceError> {
        if !(1..=100).contains(&limit) {
            return Err(Self::invalid("invalid_page", "limit 必须在 1..=100"));
        }
        let before = cursor.as_deref().map(decode_cursor).transpose()?;
        let mut rows = self
            .repo
            .list(&user.id, session_id, before, i64::from(limit) + 1)
            .await?;
        for row in &mut rows {
            self.revalidate_alias(user, row).await?;
        }
        let has_more = rows.len() > usize::from(limit);
        let selected = rows
            .into_iter()
            .take(usize::from(limit))
            .collect::<Vec<_>>();
        let next_cursor = has_more
            .then(|| {
                selected
                    .last()
                    .map(|row| encode_cursor(row.resource.created_at_ms, &row.resource.id))
            })
            .flatten();
        Ok(DataResourcePage {
            resources: selected.into_iter().map(view).collect(),
            next_cursor,
        })
    }

    pub async fn get(
        &self,
        user: &CurrentUser,
        id: &str,
    ) -> Result<DataResourceView, DataResourceError> {
        let mut row = self.repo.find(&user.id, id, false).await?;
        self.revalidate_alias(user, &mut row).await?;
        Ok(view(row))
    }
    pub async fn historical(
        &self,
        user: &CurrentUser,
        id: &str,
    ) -> Result<DataResourceView, DataResourceError> {
        Ok(view(self.repo.find(&user.id, id, true).await?))
    }

    /// 当前会话可绑定的 AOE 策略包（只含 live 资源）。
    pub async fn strategy_bundles(
        &self,
        user: &UserId,
        session_id: i32,
    ) -> Result<Vec<crate::db::models::DataResourceRecord>, DataResourceError> {
        Ok(self
            .repo
            .compatible_for_session(user, session_id, "frames.strategy")
            .await?
            .into_iter()
            .filter(|resource| resource.resource_kind == "aoe_strategy_bundle")
            .collect())
    }

    /// Agent 读取策略包内一个受控文本文件，最多 64 KiB。
    pub async fn read_strategy_file(
        &self,
        user: &CurrentUser,
        id: &str,
        logical_name: &str,
    ) -> Result<String, DataResourceError> {
        let row = self.repo.find(&user.id, id, false).await?;
        if row.resource.resource_kind != "aoe_strategy_bundle" {
            return Err(Self::invalid(
                "strategy_resource_invalid",
                "资源不是 AOE 策略包",
            ));
        }
        let artifact_id = row
            .resource
            .normalized_artifact_id
            .ok_or_else(|| Self::invalid("strategy_resource_invalid", "策略包 artifact 不存在"))?;
        let file = self
            .artifacts
            .open_owned(user.storage_scope_id, artifact_id)
            .await?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|error| Self::invalid("strategy_resource_invalid", &error.to_string()))?;
        let mut read = |name: &str| -> Result<String, DataResourceError> {
            let mut entry = archive
                .by_name(name)
                .map_err(|_| Self::invalid("strategy_file_invalid", "策略包内不存在该文件"))?;
            use std::io::Read;
            let mut bytes = Vec::new();
            entry
                .by_ref()
                .take(64 * 1024 + 1)
                .read_to_end(&mut bytes)
                .map_err(DataResourceError::Io)?;
            if bytes.len() > 64 * 1024 {
                return Err(Self::invalid(
                    "strategy_file_too_large",
                    "策略文件超过 64 KiB 读取上限",
                ));
            }
            String::from_utf8(bytes)
                .map_err(|_| Self::invalid("strategy_file_invalid", "策略文件不是 UTF-8"))
        };
        let manifest_text = read("manifest.json")?;
        if logical_name == "manifest" {
            return Ok(manifest_text);
        }
        let manifest: Value = serde_json::from_str(&manifest_text)
            .map_err(|error| Self::invalid("strategy_resource_invalid", &error.to_string()))?;
        let name = if logical_name == "points" {
            let path = manifest["points"]["path"].as_str().ok_or_else(|| {
                Self::invalid("strategy_resource_invalid", "manifest 缺少 points")
            })?;
            crate::ingestion::safe_relative(path)
                .map_err(|error| Self::invalid(error.code(), &error.to_string()))?
        } else {
            let relative = crate::ingestion::safe_relative(logical_name)
                .map_err(|error| Self::invalid(error.code(), &error.to_string()))?;
            let declared = manifest["control_models"].as_array().is_some_and(|models| {
                models
                    .iter()
                    .filter_map(|model| model["path"].as_str())
                    .filter_map(|path| crate::ingestion::safe_relative(path).ok())
                    .any(|path| path == relative)
            });
            if !declared {
                return Err(Self::invalid(
                    "strategy_file_invalid",
                    "只允许读取 manifest、points 或已声明模型",
                ));
            }
            relative
        };
        read(&name)
    }

    pub async fn rename_alias(
        &self,
        user: &CurrentUser,
        id: &str,
        alias: &str,
    ) -> Result<DataResourceView, DataResourceError> {
        let current = self.repo.find(&user.id, id, false).await?;
        self.validate_alias(
            alias,
            CandidatePurpose::DataResource,
            current.resource.declared_schema_ref.as_deref(),
        )?;
        self.repo
            .rename(
                &user.id,
                id,
                None,
                Some((alias.trim().into(), normalize_alias(alias))),
                now_ms(),
            )
            .await?;
        self.get(user, id).await
    }

    pub async fn promote_dataset(
        &self,
        user: &CurrentUser,
        session_id: i32,
        dataset_id: i32,
        display_name: String,
    ) -> Result<DataResourceView, DataResourceError> {
        let display_name = display_name.trim();
        if display_name.is_empty() {
            return Err(Self::invalid(
                "data_resource_invalid",
                "displayName 不能为空",
            ));
        }
        let resource_id =
            stable_resource_id(dataset_id, &format!("dataset:{}:{}", dataset_id, now_ms()));
        let alias = default_alias(display_name);
        let record = self
            .repo
            .promote_dataset(
                &user.id,
                PromoteDatasetInput {
                    session_id,
                    dataset_id,
                    resource_id,
                    display_name: display_name.into(),
                    alias: alias.clone(),
                    normalized_alias: normalize_alias(&alias),
                    now_ms: now_ms(),
                },
            )
            .await?;
        self.get(user, &record.id).await
    }

    /// Agent 生成 AOE 策略包：服务端生成 manifest/canonical ZIP 并发布不可变资源。
    #[allow(clippy::too_many_arguments)]
    pub async fn publish_strategy_bundle_from_parts(
        &self,
        user: &CurrentUser,
        session_id: i32,
        display_name: String,
        alias: String,
        models: Vec<(String, String)>,
        points_csv: String,
        case_json: Option<String>,
    ) -> Result<DataResourceView, DataResourceError> {
        let display_name = display_name.trim();
        if display_name.is_empty() {
            return Err(Self::invalid(
                "strategy_resource_invalid",
                "displayName 不能为空",
            ));
        }
        self.validate_alias(
            &alias,
            CandidatePurpose::DataResource,
            Some("frames.strategy"),
        )?;
        if models.is_empty() || models.len() > 64 {
            return Err(Self::invalid(
                "strategy_limit_exceeded",
                "策略模型文件数量必须在 1..=64",
            ));
        }
        if points_csv.trim().is_empty() {
            return Err(Self::invalid(
                "strategy_bundle_invalid",
                "points.csv 不能为空",
            ));
        }
        let work = self
            .artifacts
            .store()
            .data_dir()
            .join("strategy-work")
            .join(format!("{}-{}", now_ms(), std::process::id()));
        if work.exists() {
            std::fs::remove_dir_all(&work).map_err(DataResourceError::Io)?;
        }
        let files_root = work.join("files");
        std::fs::create_dir_all(files_root.join("aoes")).map_err(DataResourceError::Io)?;
        let result = async {
            let mut model_entries = Vec::new();
            let mut paths = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            for (name, csv) in &models {
                let name = name.trim();
                if name.is_empty()
                    || name.contains(['/', '\\'])
                    || name.starts_with('.')
                    || !name.to_ascii_lowercase().ends_with(".csv")
                    || !seen.insert(name.to_ascii_lowercase())
                {
                    return Err(Self::invalid(
                        "strategy_bundle_invalid",
                        "模型文件名必须是唯一的单元格 CSV 文件名",
                    ));
                }
                let relative = format!("aoes/{name}");
                let path = files_root.join(&relative);
                std::fs::write(&path, csv.as_bytes()).map_err(DataResourceError::Io)?;
                let sha = hex::encode(Sha256::digest(csv.as_bytes()));
                model_entries.push(serde_json::json!({
                    "path": relative,
                    "sha256": sha,
                }));
                paths.push((relative, path));
            }
            let points_path = files_root.join("points.csv");
            std::fs::write(&points_path, points_csv.as_bytes()).map_err(DataResourceError::Io)?;
            paths.push(("points.csv".into(), points_path));
            let mut manifest = serde_json::json!({
                "schema": "psa.aoe.strategy.bundle",
                "schema_version": 1,
                "policy_version": crate::ingestion::AOE_STRATEGY_POLICY_VERSION,
                "points": {"path": "points.csv", "sha256": hex::encode(Sha256::digest(points_csv.as_bytes()))},
                "control_models": model_entries,
            });
            if let Some(case_json) = &case_json {
                let case_path = files_root.join("case.json");
                std::fs::write(&case_path, case_json.as_bytes()).map_err(DataResourceError::Io)?;
                paths.push(("case.json".into(), case_path));
                manifest["case"] = serde_json::json!({
                    "path": "case.json", "sha256": hex::encode(Sha256::digest(case_json.as_bytes())),
                });
            }
            let manifest_path = files_root.join("manifest.json");
            std::fs::write(
                &manifest_path,
                serde_json::to_vec(&manifest)
                    .map_err(|error| Self::invalid("strategy_bundle_invalid", &error.to_string()))?,
            )
            .map_err(DataResourceError::Io)?;
            paths.push(("manifest.json".into(), manifest_path));
            let tree = ExtractedTree::from_files(files_root.clone(), paths)
                .map_err(|error| Self::invalid(error.code(), &error.to_string()))?;
            let bundle = validate_aoe_bundle(&tree)
                .map_err(|error| Self::invalid(error.code(), &error.to_string()))?;
            let canonical = work.join("bundle.zip");
            write_canonical_aoe_bundle(&tree, &bundle, &canonical)
                .map_err(|error| Self::invalid(error.code(), &error.to_string()))?;
            let staged = self
                .artifacts
                .store()
                .stage(
                    File::open(&canonical).map_err(DataResourceError::Io)?,
                    crate::storage::StageLimits::default(),
                )
                .map_err(ArtifactError::from)?;
            let artifact = self
                .artifacts
                .commit(
                    user.storage_scope_id,
                    staged,
                    ArtifactMetadata {
                        format: "aoe-strategy-bundle".into(),
                        media_type: Some("application/zip".into()),
                    },
                )
                .await?;
            let mut schema = serde_json::json!({
                "kind": "aoe_strategy_bundle",
                "manifestSchema": &bundle.manifest_schema,
                "schemaVersion": bundle.schema_version,
                "policyVersion": bundle.policy_version,
                "manifestSha256": &bundle.manifest_sha256,
                "contentHash": &bundle.content_hash,
                "rootPrefix": &bundle.root_prefix,
                "models": bundle.models.iter().map(|file| serde_json::json!({
                    "path": file.path,
                    "sha256": file.sha256,
                    "sizeBytes": file.size_bytes,
                })).collect::<Vec<_>>(),
                "points": {"path": &bundle.points.path, "sha256": &bundle.points.sha256, "sizeBytes": bundle.points.size_bytes},
                "case": bundle.case.as_ref().map(|file| serde_json::json!({"path": &file.path, "sha256": &file.sha256, "sizeBytes": file.size_bytes})),
                "totalBytes": bundle.total_bytes,
            });
            if bundle.case.is_none() {
                schema.as_object_mut().expect("strategy schema object").remove("case");
            }
            let schema_json = schema.to_string();
            let schema_hash = hex::encode(Sha256::digest(schema_json.as_bytes()));
            let resource_id = format!(
                "dr_{}",
                &hex::encode(Sha256::digest(
                    format!("{session_id}:{alias}:{}", bundle.content_hash).as_bytes()
                ))[..24]
            );
            let result = self
                .repo
                .publish_strategy_bundle(
                    &user.id,
                    NewStrategyResourceInput {
                        session_id,
                        resource_id: resource_id.clone(),
                        display_name: display_name.to_string(),
                        alias: alias.clone(),
                        normalized_alias: normalize_alias(&alias),
                        artifact_id: artifact.id,
                        schema_json,
                        schema_hash,
                        lineage_json: serde_json::json!({
                            "origin": "agent",
                            "manifestSchema": &bundle.manifest_schema,
                            "schemaVersion": bundle.schema_version,
                            "contentHash": &bundle.content_hash,
                            "models": bundle.models.len(),
                        })
                        .to_string(),
                        now_ms: now_ms(),
                    },
                )
                .await;
            if result.is_err() {
                let _ = self.artifacts.release(user.storage_scope_id, artifact.id).await;
            }
            result.map_err(DataResourceError::from)
        }
        .await;
        let _ = std::fs::remove_dir_all(&work);
        let record = result?;
        self.get(user, &record.id).await
    }

    pub async fn update(
        &self,
        user: &CurrentUser,
        id: &str,
        display_name: Option<String>,
        alias: Option<String>,
    ) -> Result<DataResourceView, DataResourceError> {
        if display_name
            .as_deref()
            .is_some_and(|name| name.trim().is_empty())
        {
            return Err(Self::invalid(
                "data_resource_invalid",
                "displayName 不能为空",
            ));
        }
        let current = self.repo.find(&user.id, id, false).await?;
        let alias = alias
            .map(|alias| -> Result<(String, String), DataResourceError> {
                self.validate_alias(
                    &alias,
                    CandidatePurpose::DataResource,
                    current.resource.declared_schema_ref.as_deref(),
                )?;
                Ok((alias.trim().into(), normalize_alias(&alias)))
            })
            .transpose()?;
        self.repo
            .rename(
                &user.id,
                id,
                display_name.map(|name| name.trim().to_string()),
                alias,
                now_ms(),
            )
            .await?;
        self.get(user, id).await
    }

    pub async fn rows(
        &self,
        user: &CurrentUser,
        id: &str,
        limit: Option<usize>,
        cursor: Option<&str>,
        columns: Vec<String>,
    ) -> Result<DataResourceRows, DataResourceError> {
        let row = self.repo.find(&user.id, id, false).await?;
        if row.resource.resource_kind == "aoe_strategy_bundle" {
            return Err(Self::invalid(
                "data_resource_not_tabular",
                "AOE 策略包不是表格资源，请使用策略包预览或下载",
            ));
        }
        let source = read_source(&row);
        let page = self
            .reader
            .page(user, &source, limit, cursor, &columns)
            .await?;
        Ok(DataResourceRows {
            resource_id: id.into(),
            columns: page.columns,
            rows: page.rows,
            next_cursor: page.next_cursor,
            diagnostics: page.diagnostics,
        })
    }

    pub async fn download(
        &self,
        user: &CurrentUser,
        id: &str,
        original: bool,
    ) -> Result<DataResourceDownload, DataResourceError> {
        let row = self.repo.find(&user.id, id, false).await?;
        if row.resource.resource_kind == "aoe_strategy_bundle" {
            let artifact = if original {
                row.resource
                    .source_artifact_id
                    .or(row.resource.normalized_artifact_id)
            } else {
                row.resource.normalized_artifact_id
            }
            .ok_or_else(|| {
                Self::invalid("data_resource_artifact_missing", "策略包 artifact 不存在")
            })?;
            let file = self
                .artifacts
                .open_owned(user.storage_scope_id, artifact)
                .await?;
            return Ok(DataResourceDownload {
                file,
                file_name: format!("{}.zip", safe_name(&row.resource.display_name, "strategy")),
                media_type: "application/zip",
            });
        }
        if original {
            let artifact = row
                .resource
                .source_artifact_id
                .ok_or_else(|| Self::invalid("original_unavailable", "该资源没有原文件"))?;
            let file = self
                .artifacts
                .open_owned(user.storage_scope_id, artifact)
                .await?;
            Ok(DataResourceDownload {
                file,
                file_name: safe_name(&row.resource.display_name, "original"),
                media_type: "application/octet-stream",
            })
        } else {
            let download = self
                .reader
                .download(user, &read_source(&row), row.resource.alias.clone())
                .await?;
            Ok(DataResourceDownload {
                file: download.file,
                file_name: download.file_name,
                media_type: download.media_type,
            })
        }
    }

    pub(super) fn validate_alias(
        &self,
        alias: &str,
        purpose: CandidatePurpose,
        schema_ref: Option<&str>,
    ) -> Result<(), DataResourceError> {
        let purpose = if purpose == CandidatePurpose::ModelTable {
            AliasPurpose::ModelTable
        } else {
            AliasPurpose::DataResource
        };
        match ResourceAliasPolicy::new(&self.snapshot).validate(alias, purpose, schema_ref) {
            Ok(()) => Ok(()),
            Err(AliasError::Invalid) => Err(Self::invalid(
                "resource_alias_invalid",
                "alias 必须是合法 RSS 标识符",
            )),
            Err(AliasError::Reserved) => Err(Self::invalid(
                "resource_alias_reserved",
                "alias 与模型、函数、结果或临时命名空间冲突",
            )),
        }
    }

    async fn revalidate_alias(
        &self,
        user: &CurrentUser,
        row: &mut ResourcePageRow,
    ) -> Result<(), DataResourceError> {
        if row.resource.status != "live" {
            return Ok(());
        }
        if matches!(
            self.validate_alias(
                &row.resource.alias,
                CandidatePurpose::DataResource,
                row.resource.declared_schema_ref.as_deref(),
            ),
            Err(DataResourceError::Invalid("resource_alias_reserved", _))
        ) {
            self.repo
                .mark_needs_rename(&user.id, &row.resource.id, now_ms())
                .await?;
            row.resource.status = "needs_rename".into();
        }
        Ok(())
    }
    fn invalid(code: &'static str, message: &str) -> DataResourceError {
        DataResourceError::Invalid(code, message.into())
    }
}

pub(super) fn view(row: ResourcePageRow) -> DataResourceView {
    DataResourceView {
        id: row.resource.id,
        session_id: row.resource.session_id.to_string(),
        display_name: row.resource.display_name,
        alias: row.resource.alias,
        status: row.resource.status,
        declared_schema_ref: row.resource.declared_schema_ref,
        source_kind: row.resource.source_kind,
        resource_kind: row.resource.resource_kind,
        schema: serde_json::from_str(&row.resource.schema_json).unwrap_or(Value::Null),
        schema_hash: row.resource.schema_hash,
        content_hash: row.normalized_sha256,
        row_count: row.resource.row_count,
        size_bytes: row.normalized_size_bytes,
        original_available: row.resource.source_artifact_id.is_some(),
        source_batch_id: row.resource.source_batch_id.map(|id| id.to_string()),
        source_model_version_id: row
            .resource
            .source_model_version_id
            .map(|id| id.to_string()),
        replaced_by_resource_id: row.resource.replaced_by_resource_id,
        lineage: serde_json::from_str(&row.resource.lineage_json).unwrap_or(Value::Null),
        created_at_ms: row.resource.created_at_ms,
    }
}
fn read_source(row: &ResourcePageRow) -> DataFrameReadSource {
    DataFrameReadSource {
        resource_key: format!("data-resource:{}", row.resource.id),
        artifact_id: row
            .resource
            .normalized_artifact_id
            .expect("live data resource has a normalized artifact"),
        schema_json: row.resource.schema_json.clone(),
        row_count: row.resource.row_count,
        content_hash: row.normalized_sha256.clone(),
    }
}
pub(super) fn stable_resource_id(batch: i32, candidate: &str) -> String {
    format!(
        "dr_{}",
        &hex::encode(Sha256::digest(format!("{batch}:{candidate}").as_bytes()))[..24]
    )
}
fn encode_cursor(created: i64, id: &str) -> String {
    hex::encode(format!("{created}\0{id}"))
}
fn decode_cursor(value: &str) -> Result<(i64, String), DataResourceError> {
    let bytes = hex::decode(value)
        .map_err(|_| DataResourceService::invalid("invalid_page", "cursor 无效"))?;
    let decoded = String::from_utf8(bytes)
        .map_err(|_| DataResourceService::invalid("invalid_page", "cursor 无效"))?;
    let (created, id) = decoded
        .split_once('\0')
        .ok_or_else(|| DataResourceService::invalid("invalid_page", "cursor 无效"))?;
    Ok((
        created
            .parse()
            .map_err(|_| DataResourceService::invalid("invalid_page", "cursor 无效"))?,
        id.into(),
    ))
}
fn safe_name(name: &str, fallback: &str) -> String {
    let safe = name.replace(['/', '\\', '\r', '\n'], "_");
    if safe.trim().is_empty() {
        fallback.into()
    } else {
        safe
    }
}
