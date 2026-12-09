use std::collections::HashSet;
use std::path::{Path, PathBuf};

use std::sync::Arc;

use crate::adapters::NamedInput;
use crate::auth::CurrentUser;
use crate::catalog::{DataTypeContract, SchemaRegistry};
use crate::ingestion::{
    ArchiveExtractor, ArchiveLimits, validate_aoe_bundle, write_canonical_aoe_bundle,
};
use arrow_array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int8Array, Int16Array, Int32Array, Int64Array,
    NullArray, RecordBatch, RecordBatchReader, StringArray, StringViewArray, UInt8Array,
    UInt16Array, UInt32Array, UInt64Array,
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
    pub schema_ref: Option<String>,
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
    schemas: &SchemaRegistry,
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
    populate_tree(user, artifacts, tree, spec, schemas).await
}

async fn populate_tree(
    user: &CurrentUser,
    artifacts: &ArtifactService,
    mut tree: ExecutionInputTree,
    spec: ExecutionInputSpec,
    schemas: &SchemaRegistry,
) -> Result<ExecutionInputTree, ExecutionInputError> {
    copy_artifact(
        user,
        artifacts,
        spec.script_artifact_id,
        &tree.input_dir.join(&tree.script_path),
    )
    .await?;
    let total_inputs = spec.model_frames.len() + spec.resources.len();
    eprintln!("[populate] START model_frames={} resources={} total={}",
        spec.model_frames.len(), spec.resources.len(), total_inputs);
    for (directory, input) in spec
        .model_frames
        .into_iter()
        .map(|value| ("model", value))
        .chain(spec.resources.into_iter().map(|value| ("inputs", value)))
    {
        let relative = PathBuf::from(directory).join(format!("{}.parquet", input.alias));
        let target_path = &tree.input_dir.join(&relative);
        copy_artifact(
            user,
            artifacts,
            input.artifact_id,
            target_path,
        )
        .await?;
        if input.alias == "para" {
            enforce_para_line_model_exact(target_path)?;
        }
        let effective_schema_ref = input
            .schema_ref
            .as_deref()
            .map(|s| s.to_owned())
            .or_else(|| schemas.try_resolve_ref_by_alias(&input.alias));
        eprintln!("[populate] alias={} artifact_id={} schema_ref={:?} effective={:?}",
            input.alias, input.artifact_id, input.schema_ref, effective_schema_ref);
        if let Some(ref schema_ref) = effective_schema_ref {
            fill_struct_defaults(target_path, schema_ref, schemas)?;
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

fn fill_struct_defaults(
    path: &Path,
    schema_ref: &str,
    schemas: &SchemaRegistry,
) -> Result<(), ExecutionInputError> {
    let contract = schemas.resolve(schema_ref).map_err(|e| {
        ExecutionInputError::Invalid(
            "struct_schema_missing",
            format!("struct 输入缺少 schema: {e}"),
        )
    })?;
    let file = std::fs::File::open(path).map_err(ExecutionInputError::Io)?;
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|e| ExecutionInputError::Invalid("struct_read_error", e.to_string()))?
        .build()
        .map_err(|e| ExecutionInputError::Invalid("struct_read_error", e.to_string()))?;
    let ref_schema = reader.schema();
    let batches: Vec<RecordBatch> = reader
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| ExecutionInputError::Invalid("struct_read_error", e.to_string()))?;
    eprintln!("[fill] schema_ref={} contract.fields={} original.cols={:?} rows={:?}",
        schema_ref, contract.fields.len(),
        ref_schema.fields().iter().map(|f| f.name()).collect::<Vec<_>>(),
        batches.iter().map(|b| b.num_rows()).collect::<Vec<_>>());
    let total_rows: usize = batches.iter().map(|b| b.num_rows()).sum();
    let has_data = total_rows > 0;

    let new_fields: Vec<Field> = contract
        .fields
        .iter()
        .map(|field| -> Result<Field, String> {
            if has_data {
                if let Some(existing_idx) = ref_schema.index_of(&field.name).ok() {
                    eprintln!("[fill] KEEP  col={} original_dt={:?}",
                        field.name, batches[0].column(existing_idx).data_type());
                    return Ok(Field::new(
                        &field.name,
                        batches[0].column(existing_idx).data_type().clone(),
                        field.nullable,
                    ));
                }
            }
            let (arrow_dt, _) = default_array_for_field(field, 0)?;
            eprintln!("[fill] ADD   col={} arrow_dt={:?} card={:?} explicit_default={:?}",
                field.name, arrow_dt, field.card.as_ref().map(|c| &c.default), field.explicit_default);
            Ok(Field::new(&field.name, arrow_dt, field.nullable))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|msg| ExecutionInputError::Invalid("struct_default_error", msg))?;
    let new_schema = Arc::new(Schema::new(new_fields));

    let mut new_batches: Vec<RecordBatch> = Vec::with_capacity(batches.len());
    if has_data {
        for batch in &batches {
            let row_count = batch.num_rows();
            let mut all_arrays: Vec<ArrayRef> = Vec::with_capacity(contract.fields.len());
            for field in &contract.fields {
                if let Some(existing_idx) = ref_schema.index_of(&field.name).ok() {
                    all_arrays.push(batch.column(existing_idx).clone());
                } else {
                    let (_, arr) = default_array_for_field(field, row_count).map_err(|msg| {
                        ExecutionInputError::Invalid("struct_default_error", msg)
                    })?;
                    all_arrays.push(arr);
                }
            }
            let new_batch = RecordBatch::try_new(new_schema.clone(), all_arrays).map_err(|e| {
                ExecutionInputError::Invalid("struct_rewrite_error", e.to_string())
            })?;
            new_batches.push(new_batch);
        }
    } else {
        let mut empty_arrays: Vec<ArrayRef> = Vec::with_capacity(contract.fields.len());
        for field in &contract.fields {
            let (_, arr) = default_array_for_field(field, 0).map_err(|msg| {
                ExecutionInputError::Invalid("struct_default_error", msg)
            })?;
            empty_arrays.push(arr);
        }
        new_batches.push(RecordBatch::try_new(new_schema.clone(), empty_arrays).map_err(|e| {
            ExecutionInputError::Invalid("struct_rewrite_error", e.to_string())
        })?);
    }

    let props = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let file = std::fs::File::create(path).map_err(ExecutionInputError::Io)?;
    let mut writer =
        ArrowWriter::try_new(file, new_schema, Some(props)).map_err(|e| {
            ExecutionInputError::Invalid("struct_rewrite_error", e.to_string())
        })?;
    for batch in new_batches {
        writer
            .write(&batch)
            .map_err(|e| ExecutionInputError::Invalid("struct_rewrite_error", e.to_string()))?;
    }
    writer
        .close()
        .map_err(|e| ExecutionInputError::Invalid("struct_rewrite_error", e.to_string()))?;
    Ok(())
}

fn default_array_for_field(
    field: &crate::catalog::SchemaFieldContract,
    row_count: usize,
) -> Result<(DataType, ArrayRef), String> {
    let card_value = field
        .card
        .as_ref()
        .filter(|card| card.default.state == "value")
        .and_then(|card| card.default.value.clone())
        .or_else(|| field.explicit_default.clone());
    let fallback_zero = !field.nullable;
    let dtype = &field.dtype;
    match dtype {
        DataTypeContract::Primitive { name } | DataTypeContract::Semantic { name } => {
            let arrow_dt = match name.as_str() {
                n if n.starts_with("f64") => DataType::Float64,
                n if n.starts_with("bool") => DataType::Boolean,
                n if n.starts_with("u64") => DataType::UInt64,
                n if n.starts_with("u32") => DataType::UInt32,
                n if n.starts_with("u16") => DataType::UInt16,
                n if n.starts_with("u8") => DataType::UInt8,
                n if n.starts_with("i64") => DataType::Int64,
                n if n.starts_with("i32") => DataType::Int32,
                n if n.starts_with("i16") => DataType::Int16,
                n if n.starts_with("i8") => DataType::Int8,
                "str" | "string" => DataType::Utf8View,
                _ => DataType::Null,
            };
            let arr: ArrayRef = match arrow_dt {
                DataType::Float64 => {
                    let v = card_value.and_then(|v| v.as_f64());
                    let arr = if let Some(v) = v {
                        Float64Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        Float64Array::from(vec![Some(0.0); row_count])
                    } else {
                        Float64Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::Boolean => {
                    let v = card_value.and_then(|v| v.as_bool());
                    let arr = if let Some(v) = v {
                        BooleanArray::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        BooleanArray::from(vec![Some(false); row_count])
                    } else {
                        BooleanArray::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::UInt64 => {
                    let v = card_value.and_then(|v| v.as_u64());
                    let arr = if let Some(v) = v {
                        UInt64Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        UInt64Array::from(vec![Some(0u64); row_count])
                    } else {
                        UInt64Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::UInt32 => {
                    let v = card_value.and_then(|v| v.as_u64().map(|n| n as u32));
                    let arr = if let Some(v) = v {
                        UInt32Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        UInt32Array::from(vec![Some(0u32); row_count])
                    } else {
                        UInt32Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::UInt16 => {
                    let v = card_value.and_then(|v| v.as_u64().map(|n| n as u16));
                    let arr = if let Some(v) = v {
                        UInt16Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        UInt16Array::from(vec![Some(0u16); row_count])
                    } else {
                        UInt16Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::UInt8 => {
                    let v = card_value.and_then(|v| v.as_u64().map(|n| n as u8));
                    let arr = if let Some(v) = v {
                        UInt8Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        UInt8Array::from(vec![Some(0u8); row_count])
                    } else {
                        UInt8Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::Int64 => {
                    let v = card_value.and_then(|v| v.as_i64());
                    let arr = if let Some(v) = v {
                        Int64Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        Int64Array::from(vec![Some(0i64); row_count])
                    } else {
                        Int64Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::Int32 => {
                    let v = card_value.and_then(|v| v.as_i64().map(|n| n as i32));
                    let arr = if let Some(v) = v {
                        Int32Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        Int32Array::from(vec![Some(0i32); row_count])
                    } else {
                        Int32Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::Int16 => {
                    let v = card_value.and_then(|v| v.as_i64().map(|n| n as i16));
                    let arr = if let Some(v) = v {
                        Int16Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        Int16Array::from(vec![Some(0i16); row_count])
                    } else {
                        Int16Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::Int8 => {
                    let v = card_value.and_then(|v| v.as_i64().map(|n| n as i8));
                    let arr = if let Some(v) = v {
                        Int8Array::from(vec![Some(v); row_count])
                    } else if fallback_zero {
                        Int8Array::from(vec![Some(0i8); row_count])
                    } else {
                        Int8Array::from(vec![None; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                DataType::Utf8View => {
                    let v = card_value.and_then(|v| v.as_str().map(|s| s.to_string()));
                    let arr = if let Some(v) = v {
                        StringViewArray::from(vec![Some(v.as_str()); row_count])
                    } else if fallback_zero {
                        StringViewArray::from(vec![Some(""); row_count])
                    } else {
                        StringViewArray::from(vec![None as Option<&str>; row_count])
                    };
                    Arc::new(arr) as ArrayRef
                }
                _ => Arc::new(NullArray::new(row_count)) as ArrayRef,
            };
            Ok((arrow_dt, arr))
        }
        DataTypeContract::Constructor { name: _, element: _ } => {
            let arr = NullArray::new(row_count);
            Ok((DataType::Null, Arc::new(arr) as ArrayRef))
        }
    }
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