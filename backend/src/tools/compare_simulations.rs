use crate::tools::{
    ToolServices,
    support::{DomainToolError, object_schema},
};
use rig::completion::ToolAnnotations;
use rig::tool::{Tool, ToolContext};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Args {
    baseline_run_id: Option<i32>,
    candidate_run_id: Option<i32>,
    baseline_dataset_id: Option<i32>,
    candidate_dataset_id: Option<i32>,
}
#[derive(Debug)]
enum TargetMode {
    Runs { baseline: i32, candidate: i32 },
    Datasets { baseline: i32, candidate: i32 },
}

fn target_mode(args: &Args) -> Result<TargetMode, DomainToolError> {
    let has_runs = args.baseline_run_id.is_some() || args.candidate_run_id.is_some();
    let has_datasets = args.baseline_dataset_id.is_some() || args.candidate_dataset_id.is_some();
    match (has_runs, has_datasets) {
        (true, false) => {
            let (Some(baseline), Some(candidate)) = (args.baseline_run_id, args.candidate_run_id)
            else {
                return Err(DomainToolError::new(
                    "comparison_targets_invalid",
                    "运行 ID 必须成对提供",
                ));
            };
            Ok(TargetMode::Runs {
                baseline,
                candidate,
            })
        }
        (false, true) => {
            let (Some(baseline), Some(candidate)) =
                (args.baseline_dataset_id, args.candidate_dataset_id)
            else {
                return Err(DomainToolError::new(
                    "comparison_targets_invalid",
                    "数据集 ID 必须成对提供",
                ));
            };
            Ok(TargetMode::Datasets {
                baseline,
                candidate,
            })
        }
        _ => Err(DomainToolError::new(
            "comparison_targets_invalid",
            "必须提供一组运行 ID 或一组数据集 ID",
        )),
    }
}

pub struct CompareSimulationsTool {
    services: Arc<ToolServices>,
}
impl CompareSimulationsTool {
    pub fn new(services: Arc<ToolServices>) -> Self {
        Self { services }
    }
}
impl Tool for CompareSimulationsTool {
    const NAME: &'static str = "compare_simulations";
    type Args = Args;
    type Output = Value;
    type Error = DomainToolError;
    fn description(&self) -> String {
        "比较当前会话中两个已完成运行或两个结果数据集；服务端选择兼容数据集、稳定键和单位并生成可追溯分析。运行 ID 与数据集 ID 必须二选一且成对提供。调用前必须加载 comparison。".into()
    }
    fn parameters(&self) -> Value {
        object_schema(
            json!({
                "baselineRunId":{"type":"integer","minimum":1},
                "candidateRunId":{"type":"integer","minimum":1},
                "baselineDatasetId":{"type":"integer","minimum":1},
                "candidateDatasetId":{"type":"integer","minimum":1}
            }),
            &[],
        )
    }
    fn annotations(&self) -> ToolAnnotations {
        ToolAnnotations::default().with_destructive(true)
    }
    async fn call(&self, _: &mut ToolContext, args: Args) -> Result<Value, Self::Error> {
        self.services.require_skill("comparison").await?;
        let skill = self.services.agent_knowledge.skill("comparison").unwrap();
        let skill_refs = vec![
            json!({"id":skill.metadata.id,"version":skill.metadata.version,"sha256":skill.metadata.sha256}),
        ];
        let c = match target_mode(&args)? {
            TargetMode::Runs {
                baseline,
                candidate,
            } => {
                self.services
                    .comparisons
                    .compare(
                        &self.services.principal,
                        self.services.session_id,
                        baseline,
                        candidate,
                        Some(self.services.request_message_id),
                        skill_refs,
                    )
                    .await?
            }
            TargetMode::Datasets {
                baseline,
                candidate,
            } => {
                self.services
                    .comparisons
                    .compare_datasets(
                        &self.services.principal,
                        self.services.session_id,
                        baseline,
                        candidate,
                        Some(self.services.request_message_id),
                        skill_refs,
                    )
                    .await?
            }
        };
        Ok(json!({"comparisonId":c.id.to_string(),"analysisRunId":c.analysis_run_id.to_string()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(
        baseline_run_id: Option<i32>,
        candidate_run_id: Option<i32>,
        baseline_dataset_id: Option<i32>,
        candidate_dataset_id: Option<i32>,
    ) -> Args {
        Args {
            baseline_run_id,
            candidate_run_id,
            baseline_dataset_id,
            candidate_dataset_id,
        }
    }

    #[test]
    fn accepts_exactly_one_complete_target_pair() {
        assert!(matches!(
            target_mode(&args(Some(1), Some(2), None, None)),
            Ok(TargetMode::Runs { .. })
        ));
        assert!(matches!(
            target_mode(&args(None, None, Some(3), Some(4))),
            Ok(TargetMode::Datasets { .. })
        ));
    }

    #[test]
    fn rejects_partial_or_mixed_targets() {
        for invalid in [
            args(None, None, None, None),
            args(Some(1), None, None, None),
            args(None, Some(2), None, None),
            args(None, None, Some(3), None),
            args(None, None, None, Some(4)),
            args(Some(1), Some(2), Some(3), None),
            args(Some(1), Some(2), None, Some(4)),
        ] {
            let error = target_mode(&invalid).unwrap_err();
            assert_eq!(error.code, "comparison_targets_invalid");
        }
    }
}
