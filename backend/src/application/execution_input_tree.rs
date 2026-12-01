use std::collections::HashSet;
use std::path::{Path, PathBuf};

use std::sync::Arc;

use crate::adapters::NamedInput;
use crate::auth::CurrentUser;
use crate::ingestion::{
    ArchiveExtractor, ArchiveLimits, validate_aoe_bundle, write_canonical_aoe_bundle,
};
use arrow_array::{
    ArrayRef, BooleanArray, RecordBatch, RecordBatchReader, StringArray, StringViewArray,
};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;

use super::{ArtifactError, ArtifactService};

#[derive(Debug, Clone)]
pub(crate) struct ExecutionInputArtifact {
    pub alias: String,
    pub artifact_id: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct ExecutionInputStrategy {
    pub alias: String,
    pub bundle_artifact_id: i32,
    pub content_hash: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ExecutionInputSpec {
    pub script_artifact_id: i32,
    pub model_frames: Vec<ExecutionInputArtifact>,
    pub resources: Vec<ExecutionInputArtifact>,
    pub strategy: Option<ExecutionInputStrategy>,
}

#[derive(Debug)]
pub(crate) struct ExecutionInputTree {
    pub root: PathBuf,
    pub input_dir: PathBuf,
    pub result_dir: PathBuf,
    pub script_path: PathBuf,
    pub named_inputs: Vec<NamedInput>,
    keep: bool,
}

impl ExecutionInputTree {
    pub fn keep(&mut self) {
        self.keep = true;
    }
}

impl Drop for ExecutionInputTree {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

#[derive(Debug)]
pub(crate) enum ExecutionInputError {
    Invalid(&'static str, String),
    Artifact(ArtifactError),
    Io(std::io::Error),
}

impl std::fmt::Display for ExecutionInputError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(code, message) => write!(formatter, "{code}: {message}"),
            Self::Artifact(error) => write!(formatter, "{error}"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for ExecutionInputError {}

pub(crate) async fn build_execution_input_tree(
    user: &CurrentUser,
    artifacts: &ArtifactService,
    data_dir: &Path,
    owner_kind: &str,
    owner_id: i32,
    spec: ExecutionInputSpec,
) -> Result<ExecutionInputTree, ExecutionInputError> {
    if !valid_segment(owner_kind) {
        return Err(ExecutionInputError::Invalid(
            "input_owner_invalid",
            "执行输入 owner kind 非法".into(),
        ));
    }
    let mut aliases = HashSet::new();
    for input in spec.model_frames.iter().chain(&spec.resources) {
        if !valid_alias(&input.alias) {
            return Err(ExecutionInputError::Invalid(
                "input_alias_invalid",
                format!("非法 input alias: {}", input.alias),
            ));
        }
        if !aliases.insert(input.alias.clone()) {
            return Err(ExecutionInputError::Invalid(
                "input_alias_duplicate",
                format!("重复 input alias: {}", input.alias),
            ));
        }
    }
    let root = data_dir.join(owner_kind).join(owner_id.to_string());
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(ExecutionInputError::Io)?;
    }
    let input_dir = root.join("input");
    let result_dir = root.join("result");
    std::fs::create_dir_all(&input_dir).map_err(ExecutionInputError::Io)?;
    std::fs::create_dir_all(&result_dir).map_err(ExecutionInputError::Io)?;
    let tree = ExecutionInputTree {
        root,
        input_dir,
        result_dir,
        script_path: PathBuf::from("script.rss"),
        named_inputs: Vec::new(),
        keep: false,
    };
    populate_tree(user, artifacts, tree, spec).await
}

async fn populate_tree(
    user: &CurrentUser,
    artifacts: &ArtifactService,
    mut tree: ExecutionInputTree,
    spec: ExecutionInputSpec,
) -> Result<ExecutionInputTree, ExecutionInputError> {
    copy_artifact(
        user,
        artifacts,
        spec.script_artifact_id,
        &tree.input_dir.join(&tree.script_path),
    )
    .await?;
    for (directory, input) in spec
        .model_frames
        .into_iter()
        .map(|value| ("model", value))
        .chain(spec.resources.into_iter().map(|value| ("inputs", value)))
    {
        let relative = PathBuf::from(directory).join(format!("{}.parquet", input.alias));
        copy_artifact(
            user,
            artifacts,
            input.artifact_id,
            &tree.input_dir.join(&relative),
        )
        .await?;
        if input.alias == "para" {
            enforce_para_line_model_exact(&tree.input_dir.join(&relative))?;
        }
        tree.named_inputs.push(NamedInput {
            alias: input.alias,
            relative_path: relative,
        });
    }
    if let Some(strategy) = spec.strategy {
        if !valid_alias(&strategy.alias) {
            return Err(ExecutionInputError::Invalid(
                "strategy_input_invalid",
                "策略输入 alias 非法".into(),
            ));
        }
        let staging_zip = tree.input_dir.join(".strategy-bundle.zip");
        copy_artifact(user, artifacts, strategy.bundle_artifact_id, &staging_zip).await?;
        let strategy_dir = tree.input_dir.join("strategies").join(&strategy.alias);
        let extracted =
            ArchiveExtractor::extract(&staging_zip, &strategy_dir, ArchiveLimits::default())
                .map_err(|error| {
                    ExecutionInputError::Invalid("strategy_extract_failed", error.to_string())
                })?;
        let _ = std::fs::remove_file(&staging_zip);
        let bundle = validate_aoe_bundle(&extracted).map_err(|error| {
            ExecutionInputError::Invalid("strategy_bundle_invalid", error.to_string())
        })?;
        verify_strategy_artifact_hash(
            &tree.input_dir,
            &extracted,
            &bundle,
            &strategy.content_hash,
        )?;
        let relative = PathBuf::from("inputs").join(format!("{}.parquet", strategy.alias));
        write_strategy_table(
            &tree.input_dir.join(&relative),
            &format!("strategies/{}", strategy.alias),
        )?;
        tree.named_inputs.push(NamedInput {
            alias: strategy.alias,
            relative_path: relative,
        });
    }
    Ok(tree)
}

/// 冻结身份是发布时 canonical ZIP artifact 的 SHA-256；执行前由解包内容重建 canonical ZIP
/// 并比对，确保运行使用的字节与研究确认时冻结的资源完全一致。
fn verify_strategy_artifact_hash(
    input_dir: &Path,
    extracted: &crate::ingestion::ExtractedTree,
    bundle: &crate::ingestion::ValidatedAoeBundle,
    expected_sha256: &str,
) -> Result<(), ExecutionInputError> {
    use sha2::{Digest, Sha256};

    let canonical = input_dir.join(".strategy-canonical.zip");
    write_canonical_aoe_bundle(extracted, bundle, &canonical).map_err(|error| {
        ExecutionInputError::Invalid("strategy_bundle_invalid", error.to_string())
    })?;
    let bytes = std::fs::read(&canonical).map_err(ExecutionInputError::Io)?;
    let _ = std::fs::remove_file(&canonical);
    let actual = hex::encode(Sha256::digest(&bytes));
    if actual != expected_sha256 {
        return Err(ExecutionInputError::Invalid(
            "strategy_bundle_hash_mismatch",
            "策略包内容与冻结 artifact 身份不一致".into(),
        ));
    }
    Ok(())
}

fn write_strategy_table(path: &Path, strategy_dir: &str) -> Result<(), ExecutionInputError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(ExecutionInputError::Io)?;
    }
    let schema = Arc::new(Schema::new(vec![
        Field::new("strategy_dir", DataType::Utf8, false),
        Field::new("enabled", DataType::Boolean, false),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(vec![strategy_dir])) as ArrayRef,
            Arc::new(BooleanArray::from(vec![true])) as ArrayRef,
        ],
    )
    .map_err(|error| ExecutionInputError::Invalid("strategy_input_invalid", error.to_string()))?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let mut writer = ArrowWriter::try_new(
        std::fs::File::create(path).map_err(ExecutionInputError::Io)?,
        schema,
        Some(properties),
    )
    .map_err(|error| ExecutionInputError::Invalid("strategy_input_invalid", error.to_string()))?;
    writer.write(&batch).map_err(|error| {
        ExecutionInputError::Invalid("strategy_input_invalid", error.to_string())
    })?;
    writer.close().map_err(|error| {
        ExecutionInputError::Invalid("strategy_input_invalid", error.to_string())
    })?;
    Ok(())
}

fn enforce_para_line_model_exact(path: &Path) -> Result<(), ExecutionInputError> {
    let file = std::fs::File::open(path).map_err(ExecutionInputError::Io)?;
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| ExecutionInputError::Invalid("para_read_error", e.to_string()))?
        .build()
        .map_err(|e| ExecutionInputError::Invalid("para_read_error", e.to_string()))?;
    let schema = reader.schema();
    let batches: Vec<RecordBatch> = reader
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ExecutionInputError::Invalid("para_read_error", e.to_string()))?;

    let line_model_idx = schema.index_of("line_model").map_err(|e| {
        ExecutionInputError::Invalid(
            "para_missing_line_model",
            format!("para 缺少 line_model 列: {e}"),
        )
    })?;

    let mut new_batches = Vec::with_capacity(batches.len());
    for batch in &batches {
        let columns: Vec<ArrayRef> = (0..batch.num_columns())
            .map(|i| {
                if i == line_model_idx {
                    Arc::new(StringViewArray::from(vec!["exact"; batch.num_rows()])) as ArrayRef
                } else {
                    batch.column(i).clone()
                }
            })
            .collect();
        let new_batch = RecordBatch::try_new(schema.clone(), columns)
            .map_err(|e| ExecutionInputError::Invalid("para_rewrite_error", e.to_string()))?;
        new_batches.push(new_batch);
    }

    let file = std::fs::File::create(path).map_err(ExecutionInputError::Io)?;
    let mut writer = ArrowWriter::try_new(file, schema, None)
        .map_err(|e| ExecutionInputError::Invalid("para_rewrite_error", e.to_string()))?;
    for batch in &new_batches {
        writer
            .write(batch)
            .map_err(|e| ExecutionInputError::Invalid("para_rewrite_error", e.to_string()))?;
    }
    writer
        .close()
        .map_err(|e| ExecutionInputError::Invalid("para_rewrite_error", e.to_string()))?;
    Ok(())
}

async fn copy_artifact(
    user: &CurrentUser,
    artifacts: &ArtifactService,
    artifact_id: i32,
    target: &Path,
) -> Result<(), ExecutionInputError> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(ExecutionInputError::Io)?;
    }
    let mut source = artifacts
        .open_owned(user.storage_scope_id, artifact_id)
        .await
        .map_err(ExecutionInputError::Artifact)?;
    let mut target = std::fs::File::create(target).map_err(ExecutionInputError::Io)?;
    std::io::copy(&mut source, &mut target).map_err(ExecutionInputError::Io)?;
    Ok(())
}

fn valid_alias(value: &str) -> bool {
    let mut chars = value.chars();
    chars
        .next()
        .is_some_and(|value| value.is_ascii_alphabetic() || value == '_')
        && chars.all(|value| value.is_ascii_alphanumeric() || value == '_')
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, '-' | '_'))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{ExecutionInputTree, valid_alias, valid_segment};

    #[test]
    fn rejects_unsafe_segments_and_aliases_before_tree_creation() {
        assert!(valid_segment("managed-workflows"));
        assert!(!valid_segment("../managed"));
        assert!(valid_alias("bus_1"));
        assert!(!valid_alias("../bus"));
        assert!(!valid_alias("bus/load"));
    }

    #[test]
    fn tree_drop_removes_private_execution_root() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("execution");
        std::fs::create_dir_all(root.join("input")).unwrap();
        std::fs::create_dir_all(root.join("result")).unwrap();
        let tree = ExecutionInputTree {
            root: root.clone(),
            input_dir: root.join("input"),
            result_dir: root.join("result"),
            script_path: PathBuf::from("script.rss"),
            named_inputs: Vec::new(),
            keep: false,
        };
        drop(tree);
        assert!(!root.exists());
    }
}
