//! Frozen HELICS result identity and bounded, one-to-one alignment validation.

use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::ComparisonError;
use crate::{
    application::{
        ArtifactService,
        dataframe_reader::{
            DataFrameReadError, DataFrameReadSource, ParquetDataFrameReader, value,
        },
        datasets::DatasetColumn,
    },
    auth::CurrentUser,
    db::repositories::RunDataset,
};

const MAX_CONTRACT_BYTES: u64 = 1024 * 1024;
const MAX_IDENTITY_ROWS: usize = 1_000_000;
const MAX_IDENTITY_BYTES: usize = 64 * 1024 * 1024;
const RESULT_SCHEMA: &str = "dss/docs/catalog/helics-results.json";

fn incompatible() -> ComparisonError {
    ComparisonError::new(
        "comparison_incompatible",
        "结果身份合同缺失、无效、超出比较限制或主键不唯一",
    )
}

#[derive(Deserialize)]
struct Contract {
    engine_contract: String,
    results: Vec<ResultIdentity>,
}

#[derive(Deserialize)]
struct ResultIdentity {
    schema_id: String,
    dataset: String,
    columns: Vec<IdentityColumn>,
    primary_key: Vec<String>,
}

#[derive(Deserialize)]
struct IdentityColumn {
    name: String,
    dtype: String,
    nullable: bool,
    unit: Option<String>,
}

fn bounded_read(path: &Path) -> Result<Vec<u8>, ComparisonError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| incompatible())?
        .take(MAX_CONTRACT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| incompatible())?;
    if bytes.len() as u64 > MAX_CONTRACT_BYTES {
        return Err(incompatible());
    }
    Ok(bytes)
}

pub(super) struct FrozenIdentity {
    pub keys: Vec<String>,
    pub columns: Vec<DatasetColumn>,
}

pub(super) fn frozen_identity(
    data_dir: &Path,
    snapshot_id: &str,
    dataset: &RunDataset,
) -> Result<FrozenIdentity, ComparisonError> {
    if snapshot_id.len() != 64 || !snapshot_id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(incompatible());
    }
    let root = data_dir.join("helics-resources").join(snapshot_id);
    let manifest: Value = serde_json::from_slice(&bounded_read(&root.join("manifest.json"))?)
        .map_err(|_| incompatible())?;
    let bytes = bounded_read(&root.join("source").join(RESULT_SCHEMA))?;
    let entry = &manifest["files"][RESULT_SCHEMA];
    if manifest["id"] != snapshot_id
        || manifest["engine_contract"] != "psa-helics-parquet-v1"
        || entry["byte_size"].as_u64() != Some(bytes.len() as u64)
        || entry["sha256"] != hex::encode(Sha256::digest(&bytes))
    {
        return Err(incompatible());
    }
    let contract: Contract = serde_json::from_slice(&bytes).map_err(|_| incompatible())?;
    if contract.engine_contract != "psa-helics-parquet-v1" {
        return Err(incompatible());
    }
    let matches = contract
        .results
        .iter()
        .filter(|identity| identity.dataset == dataset.result_name)
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(incompatible());
    }
    let identity = matches[0];
    let mut columns: Vec<DatasetColumn> =
        serde_json::from_str(&dataset.schema_json).map_err(|_| incompatible())?;
    if identity.schema_id != format!("psa-helics.result.{}/1", dataset.result_name)
        || identity.primary_key.is_empty()
        || identity.columns.len() != columns.len()
    {
        return Err(incompatible());
    }
    for (expected, actual) in identity.columns.iter().zip(&mut columns) {
        let dtype_matches = match expected.dtype.as_str() {
            "string" => matches!(actual.dtype.as_str(), "Utf8" | "LargeUtf8" | "Utf8View"),
            "u64" => actual.dtype == "UInt64",
            "i64" => actual.dtype == "Int64",
            "f64" => actual.dtype == "Float64",
            "bool" => actual.dtype == "Boolean",
            _ => false,
        };
        if expected.name != actual.name
            || !dtype_matches
            || actual
                .unit
                .as_ref()
                .is_some_and(|unit| Some(unit) != expected.unit.as_ref())
        {
            return Err(incompatible());
        }
        // The immutable stored schema may reflect Polars' physical metadata: units
        // omitted and fields nullable even though the adapter validated every row.
        // Restore semantics only in this comparison's frozen facts.
        actual.unit.clone_from(&expected.unit);
        actual.nullable = expected.nullable;
    }
    let mut seen = HashSet::new();
    for key in &identity.primary_key {
        let mut characters = key.chars();
        if !characters
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            || !characters.all(|c| c.is_ascii_alphanumeric() || c == '_')
            || !seen.insert(key)
            || !identity
                .columns
                .iter()
                .any(|column| &column.name == key && !column.nullable)
        {
            return Err(incompatible());
        }
    }
    Ok(FrozenIdentity {
        keys: identity.primary_key.clone(),
        columns,
    })
}

#[derive(Default)]
struct UniqueKeys {
    seen: HashSet<String>,
    bytes: usize,
}

pub(super) async fn validate_unique(
    artifacts: &ArtifactService,
    principal: &CurrentUser,
    dataset: &RunDataset,
    keys: &[String],
) -> Result<(), ComparisonError> {
    if dataset.row_count < 0 || dataset.row_count as u64 > MAX_IDENTITY_ROWS as u64 {
        return Err(incompatible());
    }
    let source = DataFrameReadSource {
        resource_key: format!("dataset:{}", dataset.id),
        artifact_id: dataset.artifact_id.ok_or_else(incompatible)?,
        schema_json: dataset.schema_json.clone(),
        row_count: dataset.row_count,
        content_hash: dataset.schema_hash.clone(),
    };
    let unique = ParquetDataFrameReader::new(artifacts.clone())
        .scan_projected(
            principal,
            &source,
            keys,
            UniqueKeys::default(),
            |batch, state| {
                let failure = || DataFrameReadError::Storage("结果主键无效或不唯一".into());
                let mut diagnostics = BTreeMap::new();
                for row in 0..batch.num_rows() {
                    let mut key = Vec::with_capacity(batch.num_columns());
                    for column in batch.columns() {
                        let mut scalar = value(column.as_ref(), row, &mut diagnostics)?;
                        if scalar.is_null() || scalar.is_array() || scalar.is_object() {
                            return Err(failure());
                        }
                        // Full joins treat negative and positive floating zero as the same identity.
                        if scalar.is_f64() && scalar.as_f64() == Some(0.0) {
                            scalar = Value::from(0.0);
                        }
                        key.push(scalar);
                    }
                    let key = serde_json::to_string(&key).map_err(|_| failure())?;
                    state.bytes = state.bytes.saturating_add(key.len());
                    if state.seen.len() >= MAX_IDENTITY_ROWS
                        || state.bytes > MAX_IDENTITY_BYTES
                        || !state.seen.insert(key)
                    {
                        return Err(failure());
                    }
                }
                Ok(())
            },
        )
        .await
        .map_err(|_| incompatible())?;
    if unique.seen.len() as i64 != dataset.row_count {
        return Err(incompatible());
    }
    Ok(())
}
