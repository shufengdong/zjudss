//! Z6：确认后的 HELICS 研究配置执行与结果读取。
//!
//! 执行器把每网络 model version 的 Parquet artifact 导出到私有工作树，调用
//! `cosim compose` 生成 QSTS 案例，再通过 `CosimEngine::run` 启动联邦。结果保留在
//! `DATA_DIR/cosim-runs/<run>`，成功后才写入 dataset 行。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::RecordBatch;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, Notify, Semaphore};

use crate::adapters::AdapterError;
use crate::adapters::helics::{CosimComposeSpec, CosimEngine, CosimNetworkDir, CosimRunSpec};
use crate::auth::{CurrentUser, UserId};
use crate::db::repositories::{
    CosimRunAggregate, CosimRunRepo, CosimStudyRepo, DataResourceRepo, NewCosimDataset,
    NewCosimRun, RepoError, VersionRepo,
};
use crate::engine_resources::HelicsResourceSnapshot;
use crate::storage::ParquetInspector;

use super::{ArtifactService, now_ms};

#[derive(Debug)]
pub struct CosimRunError {
    code: &'static str,
    message: String,
}

impl CosimRunError {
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
impl std::fmt::Display for CosimRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for CosimRunError {}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartCosimRunRequest {
    pub client_run_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimDatasetView {
    pub name: String,
    pub file_name: String,
    pub schema: Value,
    pub schema_hash: String,
    pub row_count: i64,
    pub size_bytes: i64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimRunView {
    pub id: i32,
    pub session_id: i32,
    pub study_id: i32,
    pub study_revision: i64,
    pub client_run_id: String,
    pub status: String,
    pub stage: String,
    pub helics_snapshot_id: String,
    pub config_sha256: String,
    pub created_at_ms: i64,
    pub started_at_ms: Option<i64>,
    pub finished_at_ms: Option<i64>,
    pub error: Option<Value>,
    pub datasets: Vec<CosimDatasetView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimDatasetPage {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub offset: usize,
    pub next_offset: Option<usize>,
}

#[derive(Clone)]
pub struct CosimExecutionService {
    runs: CosimRunRepo,
    studies: CosimStudyRepo,
    versions: VersionRepo,
    resources: DataResourceRepo,
    artifacts: ArtifactService,
    engine: Arc<dyn CosimEngine>,
    snapshot: Arc<HelicsResourceSnapshot>,
    data_dir: PathBuf,
    semaphore: Arc<Semaphore>,
    cancellations: Arc<Mutex<HashMap<i32, Arc<Notify>>>>,
}

impl CosimExecutionService {
    pub fn new(
        runs: CosimRunRepo,
        studies: CosimStudyRepo,
        versions: VersionRepo,
        resources: DataResourceRepo,
        artifacts: ArtifactService,
        engine: Arc<dyn CosimEngine>,
        snapshot: Arc<HelicsResourceSnapshot>,
        data_dir: PathBuf,
    ) -> Self {
        Self {
            runs,
            studies,
            versions,
            resources,
            artifacts,
            engine,
            snapshot,
            data_dir,
            semaphore: Arc::new(Semaphore::new(4)),
            cancellations: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn start(
        &self,
        user: &CurrentUser,
        study_id: i32,
        request: StartCosimRunRequest,
    ) -> Result<CosimRunView, CosimRunError> {
        if request.client_run_id.trim().is_empty() {
            return Err(CosimRunError::new(
                "cosim_run_invalid",
                "clientRunId 不能为空",
            ));
        }
        let study = self
            .studies
            .find(&user.id, study_id)
            .await
            .map_err(map_repo)?;
        if study.study.status != "confirmed" {
            return Err(CosimRunError::new("cosim_study_state", "研究配置尚未确认"));
        }
        let config_sha = hex::encode(Sha256::digest(study.study.config_json.as_bytes()));
        let nonce = format!(
            "{}-r{}-{}-{}",
            study_id,
            study.study.revision,
            now_ms(),
            std::process::id()
        );
        let work_dir = self.data_dir.join("cosim-runs").join(&nonce);
        let input = work_dir.join("input");
        std::fs::create_dir_all(&input).map_err(io_error)?;
        let (aggregate, replayed) = self
            .runs
            .create_or_find(
                &user.id,
                NewCosimRun {
                    session_id: study.study.session_id,
                    study_id,
                    study_revision: study.study.revision,
                    client_run_id: request.client_run_id.clone(),
                    helics_snapshot_id: study.study.helics_snapshot_id.clone(),
                    config_sha256: config_sha,
                    work_dir: work_dir.to_string_lossy().to_string(),
                    result_dir: work_dir.join("result").to_string_lossy().to_string(),
                    report_dir: work_dir.join("report").to_string_lossy().to_string(),
                    now_ms: now_ms(),
                },
            )
            .await
            .map_err(map_repo)?;
        if !replayed {
            let notify = Arc::new(Notify::new());
            self.cancellations
                .lock()
                .await
                .insert(aggregate.run.id, notify.clone());
            let service = self.clone();
            let user = user.clone();
            let run_id = aggregate.run.id;
            tokio::spawn(async move {
                let _permit = service.semaphore.acquire().await;
                let outcome = service.execute(&user, run_id, notify).await;
                if let Err(error) = outcome {
                    let already_cancelled = service
                        .runs
                        .find(&user.id, run_id)
                        .await
                        .is_ok_and(|aggregate| aggregate.run.status == "cancelled");
                    if !already_cancelled {
                        let _ = service
                            .runs
                            .fail(
                                &user.id,
                                run_id,
                                &json!({"code": error.code, "message": error.message}).to_string(),
                                now_ms(),
                            )
                            .await;
                    }
                }
                service.cancellations.lock().await.remove(&run_id);
            });
        }
        self.view(aggregate)
    }

    pub async fn get(&self, user: &UserId, id: i32) -> Result<CosimRunView, CosimRunError> {
        self.view(self.runs.find(user, id).await.map_err(map_repo)?)
    }

    pub async fn list_for_study(
        &self,
        user: &UserId,
        study_id: i32,
    ) -> Result<Vec<CosimRunView>, CosimRunError> {
        let aggregates = self
            .runs
            .list_for_study(user, study_id)
            .await
            .map_err(map_repo)?;
        aggregates
            .into_iter()
            .map(|aggregate| self.view(aggregate))
            .collect()
    }

    pub async fn cancel(&self, user: &UserId, id: i32) -> Result<(), CosimRunError> {
        self.runs
            .cancel(user, id, now_ms())
            .await
            .map_err(map_repo)?;
        if let Some(notify) = self.cancellations.lock().await.get(&id) {
            notify.notify_one();
        }
        Ok(())
    }

    pub async fn dataset_page(
        &self,
        user: &UserId,
        run_id: i32,
        dataset: &str,
        offset: usize,
        limit: usize,
    ) -> Result<CosimDatasetPage, CosimRunError> {
        let aggregate = self.runs.find(user, run_id).await.map_err(map_repo)?;
        let record = aggregate
            .datasets
            .iter()
            .find(|record| record.dataset == dataset)
            .ok_or_else(|| CosimRunError::new("not_found", "结果 dataset 不存在"))?;
        let path = Path::new(&aggregate.run.result_dir).join(&record.file_name);
        let limit = limit.clamp(1, 500);
        let batches = ParquetInspector::projection(&path, &[], offset, limit)
            .map_err(|error| CosimRunError::new("cosim_result_invalid", error.to_string()))?;
        let columns = batches
            .first()
            .map(|batch| {
                batch
                    .schema()
                    .fields()
                    .iter()
                    .map(|field| field.name().clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut rows = Vec::new();
        for batch in &batches {
            for row in 0..batch.num_rows() {
                rows.push(record_values(batch, row)?);
            }
        }
        let next_offset = offset.saturating_add(rows.len());
        Ok(CosimDatasetPage {
            columns,
            rows,
            offset,
            next_offset: (next_offset < record.row_count as usize).then_some(next_offset),
        })
    }

    pub async fn dataset_path(
        &self,
        user: &UserId,
        run_id: i32,
        dataset: &str,
    ) -> Result<PathBuf, CosimRunError> {
        let aggregate = self.runs.find(user, run_id).await.map_err(map_repo)?;
        let record = aggregate
            .datasets
            .iter()
            .find(|record| record.dataset == dataset)
            .ok_or_else(|| CosimRunError::new("not_found", "结果 dataset 不存在"))?;
        let path = Path::new(&aggregate.run.result_dir).join(&record.file_name);
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|_| CosimRunError::new("not_found", "结果文件不存在"))?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(CosimRunError::new(
                "cosim_result_invalid",
                "结果文件必须是普通文件",
            ));
        }
        Ok(path)
    }

    async fn execute(
        &self,
        user: &CurrentUser,
        run_id: i32,
        cancel: Arc<Notify>,
    ) -> Result<(), CosimRunError> {
        let aggregate = self.runs.find(&user.id, run_id).await.map_err(map_repo)?;
        let work = PathBuf::from(&aggregate.run.work_dir);
        let input = work.join("input");
        let template_id = self.study_template(aggregate.run.study_id, user).await?;
        let template = self
            .snapshot
            .cases
            .iter()
            .find(|case| case.case_id == template_id)
            .ok_or_else(|| CosimRunError::new("cosim_template_missing", "模板案例不存在"))?;
        copy_tree(&template.root, &input.join("template")).map_err(io_error)?;
        self.export_networks(user, &aggregate.run, &input).await?;
        let (distribution, microgrid) = self
            .export_data_bindings(user, &aggregate.run, &input)
            .await?;
        self.runs
            .set_stage(&user.id, run_id, "composing")
            .await
            .map_err(map_repo)?;
        let compose = CosimComposeSpec {
            input_tree: input.clone(),
            template_case_relative: PathBuf::from("template"),
            case_out_relative: PathBuf::from("case"),
            report_relative: PathBuf::from("compose-report"),
            networks: self.network_dirs(user, &aggregate.run).await?,
            distribution_multiplier: distribution,
            microgrid_multiplier: microgrid,
        };
        let composed = cancellable(cancel.clone(), self.engine.compose(compose))
            .await?
            .map_err(adapter_error)?;
        self.runs
            .set_stage(&user.id, run_id, "running")
            .await
            .map_err(map_repo)?;
        let result_dir = work.join("result");
        let report_dir = work.join("report");
        std::fs::create_dir_all(&report_dir).map_err(io_error)?;
        let run = CosimRunSpec {
            input_tree: input,
            case_relative: composed.case_relative,
            named_inputs: Vec::new(),
            result_dir: result_dir.clone(),
            report_dir: report_dir.clone(),
        };
        let execution = cancellable(cancel, self.engine.run(run))
            .await?
            .map_err(adapter_error)?;
        let mut datasets = Vec::new();
        for output in &execution.datasets {
            let metadata = ParquetInspector::metadata(&output.path)
                .map_err(|error| CosimRunError::new("cosim_result_invalid", error.to_string()))?;
            let (schema_json, schema_hash) = super::datasets::schema_json_and_hash(&metadata);
            let sha = file_sha256(&output.path)?;
            datasets.push(NewCosimDataset {
                dataset: output.name.clone(),
                file_name: output
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_string(),
                schema_json,
                schema_hash,
                row_count: i64::try_from(metadata.row_count).unwrap_or(i64::MAX),
                size_bytes: i64::try_from(metadata.size_bytes).unwrap_or(i64::MAX),
                sha256: sha,
            });
        }
        if datasets.is_empty() {
            return Err(CosimRunError::new(
                "cosim_result_invalid",
                "运行没有产生结果",
            ));
        }
        let manifest = execution.result_manifest.to_string();
        self.runs
            .succeed(&user.id, run_id, &manifest, datasets, now_ms())
            .await
            .map_err(map_repo)?;
        Ok(())
    }

    async fn study_template(
        &self,
        study_id: i32,
        user: &CurrentUser,
    ) -> Result<String, CosimRunError> {
        let study = self
            .studies
            .find(&user.id, study_id)
            .await
            .map_err(map_repo)?;
        Ok(study.study.template_case_id)
    }

    async fn network_dirs(
        &self,
        user: &CurrentUser,
        run: &crate::db::models::CosimRunRecord,
    ) -> Result<Vec<CosimNetworkDir>, CosimRunError> {
        let study = self
            .studies
            .find(&user.id, run.study_id)
            .await
            .map_err(map_repo)?;
        let config: super::CosimStudyConfig = serde_json::from_str(&study.study.config_json)
            .map_err(|error| CosimRunError::new("cosim_study_invalid", error.to_string()))?;
        Ok(config
            .federates
            .iter()
            .map(|federate| CosimNetworkDir {
                id: federate.federate_id.clone(),
                relative_path: PathBuf::from("networks").join(&federate.federate_id),
            })
            .collect())
    }

    async fn export_networks(
        &self,
        user: &CurrentUser,
        run: &crate::db::models::CosimRunRecord,
        input: &Path,
    ) -> Result<(), CosimRunError> {
        let study = self
            .studies
            .find(&user.id, run.study_id)
            .await
            .map_err(map_repo)?;
        let config: super::CosimStudyConfig = serde_json::from_str(&study.study.config_json)
            .map_err(|error| CosimRunError::new("cosim_study_invalid", error.to_string()))?;
        let versions = self
            .versions
            .list_versions(&user.id, study.study.session_id)
            .await
            .map_err(|error| CosimRunError::new("internal_error", format!("{error:?}")))?;
        for federate in &config.federates {
            let version_id = federate
                .model_version_id
                .ok_or_else(|| CosimRunError::new("cosim_study_invalid", "缺少模型版本"))?;
            let version = versions
                .iter()
                .find(|version| version.version.id == version_id)
                .ok_or_else(|| CosimRunError::new("cosim_study_invalid", "模型版本不存在"))?;
            let dir = input.join("networks").join(&federate.federate_id);
            std::fs::create_dir_all(&dir).map_err(io_error)?;
            for table in &version.dataframes {
                let target = dir.join(format!("{}.parquet", table.table_name));
                self.copy_artifact(user, table.artifact_id, &target).await?;
            }
        }
        Ok(())
    }

    async fn export_data_bindings(
        &self,
        user: &CurrentUser,
        run: &crate::db::models::CosimRunRecord,
        input: &Path,
    ) -> Result<(Option<PathBuf>, Option<PathBuf>), CosimRunError> {
        let study = self
            .studies
            .find(&user.id, run.study_id)
            .await
            .map_err(map_repo)?;
        let config: super::CosimStudyConfig = serde_json::from_str(&study.study.config_json)
            .map_err(|error| CosimRunError::new("cosim_study_invalid", error.to_string()))?;
        let dir = input.join("data");
        std::fs::create_dir_all(&dir).map_err(io_error)?;
        let mut distribution = None;
        let mut microgrid = None;
        for binding in &config.data_bindings {
            let resource = self
                .resources
                .find_record(&user.id, &binding.resource_id)
                .await
                .map_err(map_repo)?;
            if resource.session_id != study.study.session_id {
                return Err(CosimRunError::new(
                    "cosim_study_invalid",
                    "资源不属于当前会话",
                ));
            }
            let artifact = resource
                .normalized_artifact_id
                .ok_or_else(|| CosimRunError::new("cosim_study_invalid", "资源缺少 artifact"))?;
            let relative = PathBuf::from("data")
                .join(format!("{}.parquet", binding.input_name.replace('.', "_")));
            self.copy_artifact(user, artifact, &input.join(&relative))
                .await?;
            match binding.input_name.as_str() {
                "scenario.distribution_load_multiplier" => distribution = Some(relative),
                "scenario.microgrid_load_multiplier" => microgrid = Some(relative),
                "scenario.events" => {}
                _ => {
                    return Err(CosimRunError::new(
                        "cosim_study_invalid",
                        "不支持的 Data 输入",
                    ));
                }
            }
        }
        Ok((distribution, microgrid))
    }

    async fn copy_artifact(
        &self,
        user: &CurrentUser,
        artifact: i32,
        target: &Path,
    ) -> Result<(), CosimRunError> {
        let mut source = self
            .artifacts
            .open_owned(user.storage_scope_id, artifact)
            .await
            .map_err(|error| CosimRunError::new("internal_error", error.to_string()))?;
        let mut file = std::fs::File::create(target).map_err(io_error)?;
        std::io::copy(&mut source, &mut file).map_err(io_error)?;
        Ok(())
    }

    fn view(&self, aggregate: CosimRunAggregate) -> Result<CosimRunView, CosimRunError> {
        Ok(CosimRunView {
            id: aggregate.run.id,
            session_id: aggregate.run.session_id,
            study_id: aggregate.run.study_id,
            study_revision: aggregate.run.study_revision,
            client_run_id: aggregate.run.client_run_id,
            status: aggregate.run.status,
            stage: aggregate.run.stage,
            helics_snapshot_id: aggregate.run.helics_snapshot_id,
            config_sha256: aggregate.run.config_sha256,
            created_at_ms: aggregate.run.created_at_ms,
            started_at_ms: aggregate.run.started_at_ms,
            finished_at_ms: aggregate.run.finished_at_ms,
            error: aggregate
                .run
                .error_json
                .as_deref()
                .and_then(|text| serde_json::from_str::<Value>(text).ok()),
            datasets: aggregate
                .datasets
                .into_iter()
                .map(|dataset| CosimDatasetView {
                    name: dataset.dataset,
                    file_name: dataset.file_name,
                    schema: serde_json::from_str(&dataset.schema_json).unwrap_or(Value::Null),
                    schema_hash: dataset.schema_hash,
                    row_count: dataset.row_count,
                    size_bytes: dataset.size_bytes,
                    sha256: dataset.sha256,
                })
                .collect(),
        })
    }
}

async fn cancellable<T>(
    cancel: Arc<Notify>,
    future: impl std::future::Future<Output = Result<T, AdapterError>>,
) -> Result<Result<T, AdapterError>, CosimRunError> {
    tokio::select! {
        result = future => Ok(result),
        _ = cancel.notified() => Err(CosimRunError::new("cosim_run_cancelled", "运行已取消")),
    }
}

fn map_repo(error: RepoError) -> CosimRunError {
    match error {
        RepoError::NotFound => CosimRunError::new("not_found", "运行不存在"),
        RepoError::VersionConflict => {
            CosimRunError::new("cosim_revision_stale", "运行 revision 已变化")
        }
        RepoError::InvalidState(message) => CosimRunError::new("cosim_run_state", message),
        RepoError::IdempotencyConflict => {
            CosimRunError::new("idempotency_conflict", "clientRunId 对应的请求不一致")
        }
        other => CosimRunError::new("internal_error", other.to_string()),
    }
}

fn adapter_error(error: AdapterError) -> CosimRunError {
    CosimRunError::new(
        "cosim_run_failed",
        format!("{}: {}", error.code, error.message),
    )
}

fn io_error(error: std::io::Error) -> CosimRunError {
    CosimRunError::new("cosim_run_failed", error.to_string())
}

fn file_sha256(path: &Path) -> Result<String, CosimRunError> {
    let bytes = std::fs::read(path).map_err(io_error)?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

fn record_values(batch: &RecordBatch, row: usize) -> Result<Vec<Value>, CosimRunError> {
    use arrow_array::Array;
    let mut values = Vec::with_capacity(batch.num_columns());
    for column in batch.columns() {
        if column.is_null(row) {
            values.push(Value::Null);
            continue;
        }
        let value = match column.data_type() {
            arrow_schema::DataType::Boolean => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::BooleanArray>()
                    .expect("bool")
                    .value(row)
            ),
            arrow_schema::DataType::Int64 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::Int64Array>()
                    .expect("i64")
                    .value(row)
            ),
            arrow_schema::DataType::UInt64 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::UInt64Array>()
                    .expect("u64")
                    .value(row)
            ),
            arrow_schema::DataType::Float64 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::Float64Array>()
                    .expect("f64")
                    .value(row)
            ),
            arrow_schema::DataType::Utf8 => json!(
                column
                    .as_any()
                    .downcast_ref::<arrow_array::StringArray>()
                    .expect("str")
                    .value(row)
            ),
            _ => Value::String(format!("<unsupported:{:?}>", column.data_type())),
        };
        values.push(value);
    }
    Ok(values)
}

fn copy_tree(source: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let destination = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &destination)?;
        } else {
            std::fs::copy(entry.path(), &destination)?;
        }
    }
    Ok(())
}
