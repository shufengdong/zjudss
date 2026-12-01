use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use crate::auth::CurrentUser;
use crate::db::repositories::{
    ArtifactDraft, NewRunDataset, RepoError, RunArtifactOutputs, RunDataset, RunRepo,
};
use crate::engine_resources::EngineResourceSnapshot;
use crate::storage::{ArtifactStore, StageLimits};

use super::execution_results::InspectedExecutionOutput;
use super::{ArtifactError, ArtifactService, FrozenResultContract, RunError, now_ms};

pub(crate) struct OpenResultPolicy;

impl OpenResultPolicy {
    pub fn validate(outputs: &[InspectedExecutionOutput]) -> Result<(), RunError> {
        if outputs.is_empty() {
            return Err(RunError::ResultContract(
                "no_result_dataset",
                "脚本没有生成结果数据集".into(),
            ));
        }
        let names = outputs
            .iter()
            .map(|output| output.name.as_str())
            .collect::<BTreeSet<_>>();
        if names.len() != outputs.len() || names.iter().any(|name| !valid_result_name(name)) {
            return Err(RunError::ResultContract(
                "result_contract_invalid",
                "结果名称不合法或重复".into(),
            ));
        }
        Ok(())
    }
}

pub(crate) struct FrozenResultPolicy<'a> {
    pub snapshot: &'a EngineResourceSnapshot,
    pub contract: &'a [FrozenResultContract],
}

impl FrozenResultPolicy<'_> {
    pub fn validate(&self, outputs: &[InspectedExecutionOutput]) -> Result<(), RunError> {
        OpenResultPolicy::validate(outputs)?;
        if outputs.len() != self.contract.len() {
            return Err(RunError::ResultContract(
                "result_contract_invalid",
                "引擎返回的结果数量与冻结结果合同不一致".into(),
            ));
        }
        let by_name = outputs
            .iter()
            .map(|output| (output.name.as_str(), output))
            .collect::<std::collections::BTreeMap<_, _>>();
        for expected in self.contract {
            let output = by_name.get(expected.name.as_str()).ok_or_else(|| {
                RunError::ResultContract(
                    "result_contract_invalid",
                    "引擎结果名称与冻结合同不一致".into(),
                )
            })?;
            if output.metadata.columns.is_empty() {
                return Err(RunError::ResultContract(
                    "result_contract_invalid",
                    "结果 DataFrame 没有列".into(),
                ));
            }
            let schema = self
                .snapshot
                .schemas
                .resolve(&expected.schema_ref)
                .map_err(|error| {
                    RunError::ResultContract("result_contract_invalid", error.to_string())
                })?;
            super::workflow_result_contract::validate_schema(&output.metadata, &schema.fields)
                .and_then(|_| {
                    super::workflow_result_contract::validate_row_count(
                        output.metadata.row_count,
                        &schema.row_count,
                    )
                })
                .and_then(|_| {
                    super::workflow_result_contract::validate_non_null_values(
                        &output.path,
                        &schema.fields,
                    )
                })
                .map_err(|message| RunError::ResultContract("result_contract_invalid", message))?;
        }
        Ok(())
    }
}

pub(crate) async fn publish_run_results(
    repo: &RunRepo,
    artifacts: &ArtifactService,
    user: &CurrentUser,
    run_id: i32,
    max_file_bytes: u64,
    outputs: Vec<InspectedExecutionOutput>,
) -> Result<Vec<RunDataset>, RunError> {
    let mut staged_artifacts = Vec::new();
    let mut drafts = Vec::new();
    let mut datasets = Vec::new();
    for output in outputs {
        let metadata = output.metadata;
        let staged = artifacts
            .store()
            .stage(
                std::fs::File::open(&output.path).map_err(RunError::Io)?,
                StageLimits {
                    max_bytes: max_file_bytes,
                },
            )
            .map_err(ArtifactError::from)?;
        let size_bytes =
            i64::try_from(staged.size_bytes).map_err(|_| RunError::Invalid("结果过大".into()))?;
        drafts.push(ArtifactDraft {
            sha256: staged.sha256.clone(),
            size_bytes,
            storage_path: ArtifactStore::relative_path(&staged.sha256),
            format: "parquet".into(),
            media_type: Some("application/vnd.apache.parquet".into()),
            created_at_ms: now_ms(),
        });
        staged_artifacts.push(staged);
        let (schema_json, schema_hash) =
            crate::application::datasets::schema_json_and_hash(&metadata);
        datasets.push(NewRunDataset {
            artifact_id: 0,
            result_name: output.name,
            schema_json,
            schema_hash,
            row_count: metadata.row_count as i64,
            size_bytes: metadata.size_bytes as i64,
            created_at_ms: now_ms(),
        });
    }
    let repo = repo.clone();
    let artifacts = artifacts.clone();
    let user = user.clone();
    tokio::spawn(async move {
        let store = artifacts.store().clone();
        #[cfg(feature = "e2e-test")]
        crate::testing::pause_result_publication(store.data_dir(), run_id).await;
        let _publication_guard = artifacts.exclusive_publication_guard().await;
        let publish_store = store.clone();
        let published_new = Arc::new(Mutex::new(Vec::<String>::new()));
        let published_by_callback = published_new.clone();
        let publication = repo
            .complete_with_artifact_outputs(
                &user.id,
                RunArtifactOutputs {
                    scope_id: user.storage_scope_id,
                    run_id,
                    drafts,
                    datasets,
                    finished_at_ms: now_ms(),
                },
                move |index, path| {
                    let existed = publish_store
                        .resolve(path)
                        .map_err(|error| RepoError::Storage(error.to_string()))?
                        .is_file();
                    publish_store
                        .publish(&mut staged_artifacts[index], path)
                        .map_err(|error| RepoError::Storage(error.to_string()))?;
                    if !existed {
                        published_by_callback
                            .lock()
                            .expect("published run paths")
                            .push(path.to_string());
                    }
                    Ok(())
                },
            )
            .await;
        if publication.is_err() {
            for path in published_new.lock().expect("published run paths").iter() {
                let _ = store.remove(path);
            }
        }
        #[cfg(feature = "e2e-test")]
        crate::testing::finish_result_publication(store.data_dir(), run_id);
        publication.map_err(Into::into)
    })
    .await
    .map_err(|error| RunError::Repository(RepoError::Join(error)))?
}

fn valid_result_name(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some('a'..='z' | 'A'..='Z' | '_'))
        && chars
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.'))
        && !value.contains("..")
        && !value.starts_with('.')
        && !value.ends_with('.')
}

#[cfg(test)]
mod tests {
    use super::valid_result_name;

    #[test]
    fn open_policy_result_names_are_stable_and_path_free() {
        assert!(valid_result_name("bus_voltage"));
        assert!(!valid_result_name("../bus"));
        assert!(!valid_result_name("bus-voltage"));
    }
}
