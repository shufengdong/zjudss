//! 运行比较门面：推导兼容性、冻结比较快照，并通过分析服务执行受控比较脚本。
//!
//! 比较拥有独立记录和幂等发布，不与分析共享状态机。

use std::{collections::HashMap, path::PathBuf};

use serde_json::{Value, json};

use crate::application::{
    AnalysisInput, AnalysisRequest, AnalysisService, EventBus, EventWriter, ResultOutputRef, now_ms,
};
use crate::auth::CurrentUser;
use crate::db::models::{NewRunComparison, RunComparison};
use crate::db::repositories::{
    ComparisonRepo, CosimRunRepo, MessageRepo, ResultRepo, RunDataset, RunRepo,
};

mod compatibility;
mod identity;
mod script;

use compatibility::Compatibility;
use script::render_script;

#[derive(Debug)]
pub struct ComparisonError {
    pub code: &'static str,
    pub message: String,
}

impl ComparisonError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}
impl std::fmt::Display for ComparisonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for ComparisonError {}

#[derive(Clone, Copy)]
enum ComparisonTargets {
    Runs {
        baseline_run_id: i32,
        candidate_run_id: i32,
    },
    Datasets {
        baseline_dataset_id: i32,
        candidate_dataset_id: i32,
    },
}

impl ComparisonTargets {
    fn columns(&self) -> (Option<i32>, Option<i32>, Option<i32>, Option<i32>) {
        match *self {
            Self::Runs {
                baseline_run_id,
                candidate_run_id,
            } => (Some(baseline_run_id), Some(candidate_run_id), None, None),
            Self::Datasets {
                baseline_dataset_id,
                candidate_dataset_id,
            } => (
                None,
                None,
                Some(baseline_dataset_id),
                Some(candidate_dataset_id),
            ),
        }
    }

    fn intent(&self, compatibility: &Value) -> Value {
        match *self {
            Self::Runs {
                baseline_run_id,
                candidate_run_id,
            } => {
                json!({"kind":"run_comparison","baselineRunId":baseline_run_id.to_string(),"candidateRunId":candidate_run_id.to_string(),"compatibility":compatibility})
            }
            Self::Datasets {
                baseline_dataset_id,
                candidate_dataset_id,
            } => {
                json!({"kind":"dataset_comparison","baselineDatasetId":baseline_dataset_id.to_string(),"candidateDatasetId":candidate_dataset_id.to_string(),"compatibility":compatibility})
            }
        }
    }
}

pub struct ComparisonDependencies {
    pub repo: ComparisonRepo,
    pub runs: RunRepo,
    pub datasets: ResultRepo,
    pub analysis: AnalysisService,
    pub messages: MessageRepo,
    pub events: EventBus,
    pub artifacts: crate::application::ArtifactService,
    pub cosim_runs: CosimRunRepo,
    pub data_dir: PathBuf,
}

#[derive(Clone)]
/// 校验两个运行或结果数据集的结果兼容性并发布独立比较快照的应用门面。
pub struct ComparisonService {
    repo: ComparisonRepo,
    runs: RunRepo,
    datasets: ResultRepo,
    analysis: AnalysisService,
    messages: MessageRepo,
    events: EventBus,
    artifacts: crate::application::ArtifactService,
    cosim_runs: CosimRunRepo,
    data_dir: PathBuf,
}

impl ComparisonService {
    pub fn new(dependencies: ComparisonDependencies) -> Self {
        Self {
            repo: dependencies.repo,
            runs: dependencies.runs,
            datasets: dependencies.datasets,
            analysis: dependencies.analysis,
            messages: dependencies.messages,
            events: dependencies.events,
            artifacts: dependencies.artifacts,
            cosim_runs: dependencies.cosim_runs,
            data_dir: dependencies.data_dir,
        }
    }

    pub async fn compare(
        &self,
        principal: &CurrentUser,
        session_id: i32,
        baseline_run_id: i32,
        candidate_run_id: i32,
        request_message_id: Option<i32>,
        skill_refs: Vec<Value>,
    ) -> Result<RunComparison, ComparisonError> {
        if baseline_run_id == candidate_run_id {
            return Err(ComparisonError::new(
                "comparison_incompatible",
                "不能比较同一次运行",
            ));
        }
        let baseline = self
            .runs
            .find(&principal.id, baseline_run_id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        let candidate = self
            .runs
            .find(&principal.id, candidate_run_id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        if baseline.session_id != session_id
            || candidate.session_id != session_id
            || baseline.status != "succeeded"
            || candidate.status != "succeeded"
        {
            return Err(ComparisonError::new("not_found", "资源不存在"));
        }
        let left = self
            .datasets
            .list_run(&principal.id, baseline_run_id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        let right = self
            .datasets
            .list_run(&principal.id, candidate_run_id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        let snapshots = (run_snapshot(&baseline), run_snapshot(&candidate));
        self.publish(
            principal,
            session_id,
            left,
            right,
            ComparisonTargets::Runs {
                baseline_run_id,
                candidate_run_id,
            },
            snapshots,
            request_message_id,
            skill_refs,
        )
        .await
    }

    pub async fn compare_datasets(
        &self,
        principal: &CurrentUser,
        session_id: i32,
        baseline_dataset_id: i32,
        candidate_dataset_id: i32,
        request_message_id: Option<i32>,
        skill_refs: Vec<Value>,
    ) -> Result<RunComparison, ComparisonError> {
        if baseline_dataset_id == candidate_dataset_id {
            return Err(ComparisonError::new(
                "comparison_incompatible",
                "不能比较同一个数据集",
            ));
        }
        let baseline = self
            .datasets
            .find_live_in_session(&principal.id, session_id, baseline_dataset_id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        let candidate = self
            .datasets
            .find_live_in_session(&principal.id, session_id, candidate_dataset_id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        if baseline.result_name != candidate.result_name {
            return Err(ComparisonError::new(
                "comparison_incompatible",
                "只能比较同名结果",
            ));
        }
        let snapshots = (dataset_snapshot(&baseline), dataset_snapshot(&candidate));
        self.publish(
            principal,
            session_id,
            vec![baseline],
            vec![candidate],
            ComparisonTargets::Datasets {
                baseline_dataset_id,
                candidate_dataset_id,
            },
            snapshots,
            request_message_id,
            skill_refs,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn publish(
        &self,
        principal: &CurrentUser,
        session_id: i32,
        left: Vec<RunDataset>,
        right: Vec<RunDataset>,
        targets: ComparisonTargets,
        snapshots: (String, String),
        request_message_id: Option<i32>,
        skill_refs: Vec<Value>,
    ) -> Result<RunComparison, ComparisonError> {
        let mut identities = HashMap::new();
        for dataset in left.iter().chain(&right) {
            if let Some(run_id) = dataset.cosim_run_id {
                let run = self
                    .cosim_runs
                    .find(&principal.id, run_id)
                    .await
                    .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
                if run.run.session_id != session_id || run.run.status != "succeeded" {
                    return Err(ComparisonError::new("not_found", "资源不存在"));
                }
                let frozen_identity = identity::frozen_identity(
                    &self.data_dir,
                    &run.run.helics_snapshot_id,
                    dataset,
                )?;
                identities.insert(dataset.id, frozen_identity);
            }
        }
        let pair = Compatibility::select(left, right, &identities)?;
        identity::validate_unique(
            &self.artifacts,
            principal,
            &pair.baseline,
            &pair.facts.stable_keys,
        )
        .await?;
        identity::validate_unique(
            &self.artifacts,
            principal,
            &pair.candidate,
            &pair.facts.stable_keys,
        )
        .await?;
        let compatibility =
            serde_json::to_value(&pair.facts).expect("compatibility facts are serializable");
        let analysis = self
            .analysis
            .run(AnalysisRequest {
                principal: principal.clone(),
                session_id,
                request_message_id,
                intent: targets.intent(&compatibility),
                script: render_script(&pair.facts),
                inputs: vec![
                    AnalysisInput {
                        source: crate::application::AnalysisInputSource::DatasetId(
                            pair.baseline.id,
                        ),
                        alias: "baseline".into(),
                    },
                    AnalysisInput {
                        source: crate::application::AnalysisInputSource::DatasetId(
                            pair.candidate.id,
                        ),
                        alias: "candidate".into(),
                    },
                ],
                expected_outputs: vec!["result".into()],
                skill_refs,
            })
            .await
            .map_err(|error| ComparisonError::new(error.code, error.to_string()))?;
        let (baseline_run_id, candidate_run_id, baseline_dataset_id, candidate_dataset_id) =
            targets.columns();
        let comparison = self
            .repo
            .create(
                &principal.id,
                NewRunComparison {
                    session_id,
                    baseline_run_id,
                    candidate_run_id,
                    baseline_dataset_id,
                    candidate_dataset_id,
                    baseline_snapshot_json: snapshots.0,
                    candidate_snapshot_json: snapshots.1,
                    compatibility_json: crate::application::canonical_json(&compatibility),
                    analysis_run_id: analysis.run.id,
                    created_at_ms: now_ms(),
                },
            )
            .await
            .map_err(|error| {
                ComparisonError::new("comparison_publish_failed", error.to_string())
            })?;
        let writer = EventWriter::new(
            principal.id.clone(),
            session_id,
            self.messages.clone(),
            self.events.clone(),
        );
        match targets {
            ComparisonTargets::Runs { .. } => writer
                .comparison(
                    comparison.id,
                    baseline_run_id.expect("run mode baseline"),
                    candidate_run_id.expect("run mode candidate"),
                    analysis.run.id,
                    "运行结果对比",
                    analysis.datasets.iter().map(result_ref).collect(),
                )
                .await
                .map_err(|error| {
                    ComparisonError::new("comparison_event_failed", error.to_string())
                })?,
            ComparisonTargets::Datasets { .. } => writer
                .comparison_datasets(
                    comparison.id,
                    baseline_dataset_id.expect("dataset mode baseline"),
                    candidate_dataset_id.expect("dataset mode candidate"),
                    analysis.run.id,
                    "结果数据集对比",
                    analysis.datasets.iter().map(result_ref).collect(),
                )
                .await
                .map_err(|error| {
                    ComparisonError::new("comparison_event_failed", error.to_string())
                })?,
        };
        Ok(comparison)
    }

    pub async fn find(
        &self,
        principal: &CurrentUser,
        id: i32,
    ) -> Result<(RunComparison, Value, Vec<RunDataset>), ComparisonError> {
        let comparison = self
            .repo
            .find(&principal.id, id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        let (_, datasets) = self
            .analysis
            .find(principal, comparison.analysis_run_id)
            .await
            .map_err(|_| ComparisonError::new("not_found", "资源不存在"))?;
        let compatibility =
            serde_json::from_str(&comparison.compatibility_json).unwrap_or(Value::Null);
        Ok((comparison, compatibility, datasets))
    }
}

fn run_snapshot(run: &crate::db::models::SimulationRun) -> String {
    json!({
        "runId": run.id.to_string(),
        "modelVersionId": run.model_version_id.map(|id| id.to_string()),
        "modelContentHash": run.model_content_hash,
        "scriptResourceId": run.script_resource_id.map(|id| id.to_string()),
        "scriptContentHash": run.script_content_hash,
        "engineContractVersion": run.engine_contract_version,
    })
    .to_string()
}

fn dataset_snapshot(dataset: &RunDataset) -> String {
    json!({
        "datasetId": dataset.id.to_string(),
        "resultName": &dataset.result_name,
        "runId": dataset.run_id.map(|id| id.to_string()),
        "analysisRunId": dataset.analysis_run_id.map(|id| id.to_string()),
        "cosimRunId": dataset.cosim_run_id.map(|id| id.to_string()),
        "schemaHash": &dataset.schema_hash,
        "rowCount": dataset.row_count,
        "sizeBytes": dataset.size_bytes,
    })
    .to_string()
}

fn result_ref(dataset: &RunDataset) -> ResultOutputRef {
    ResultOutputRef::from_dataset(dataset)
}
