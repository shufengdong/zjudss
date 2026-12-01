//! 从当前发行二进制读取的 QSTS 结果合同与实际 Parquet 数据校验。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use arrow_array::{
    Array, BooleanArray, Int64Array, LargeStringArray, StringArray, StringViewArray, UInt64Array,
};
use arrow_schema::DataType;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use serde::Deserialize;
use tokio::process::Command;

use super::contract::{HELICS_ENGINE_CONTRACT, HELICS_ENGINE_KIND};
use super::process::{CosimNamedInput, manifest_error};
use crate::adapters::process::control::run_command;
use crate::adapters::{AdapterError, EngineDatasetOutput};

#[derive(Clone, Debug, Deserialize)]
pub(super) struct ResultColumn {
    pub name: String,
    pub dtype: String,
    pub unit: Option<String>,
    pub nullable: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct ResultSchema {
    pub schema_id: String,
    pub dataset: String,
    pub columns: Vec<ResultColumn>,
    pub primary_key: Vec<String>,
    pub min_rows: u64,
}

#[derive(Clone, Debug)]
pub(super) struct ResultContract {
    pub results: BTreeMap<String, ResultSchema>,
}

impl ResultContract {
    pub async fn load(binary: &Path, retained_limit: usize) -> Result<Self, AdapterError> {
        let mut command = Command::new(binary);
        command.args(["cosim", "contract", "--json"]);
        let output = run_command(&mut command, retained_limit, None).await?;
        if !output.status.success() || output.stdout.truncated {
            return Err(manifest_error(
                "无法有界读取当前二进制的 cosim contract --json",
            ));
        }
        let value = serde_json::from_slice(&output.stdout.retained)
            .map_err(|error| manifest_error(format!("机器合同 JSON 无效：{error}")))?;
        Self::parse(value)
    }

    fn parse(value: serde_json::Value) -> Result<Self, AdapterError> {
        if value["engine_kind"] != HELICS_ENGINE_KIND
            || value["engine_contract"] != HELICS_ENGINE_CONTRACT
            || value["contract_version"] != 1
            || value["case_schema"]["id"] != "psa-helics.case"
            || value["case_schema"]["version"] != 1
            || value["helics_version"] != "3.7.1"
        {
            return Err(manifest_error("机器结果合同版本或引擎身份不匹配"));
        }
        let studies = value["studies"]
            .as_array()
            .ok_or_else(|| manifest_error("机器合同缺少 studies"))?;
        let qsts = studies
            .iter()
            .filter(|study| study["study_id"] == "qsts")
            .collect::<Vec<_>>();
        if qsts.len() != 1 || qsts[0]["status"] != "available" {
            return Err(manifest_error("当前二进制没有唯一可用 QSTS 合同"));
        }
        let schemas: Vec<ResultSchema> = serde_json::from_value(qsts[0]["results"].clone())
            .map_err(|error| manifest_error(format!("机器结果 schema 无效：{error}")))?;
        let mut results = BTreeMap::new();
        for schema in schemas {
            let columns: BTreeSet<_> = schema.columns.iter().map(|column| &column.name).collect();
            if schema.schema_id != format!("psa-helics.result.{}/1", schema.dataset)
                || schema.columns.is_empty()
                || columns.len() != schema.columns.len()
                || schema.primary_key.is_empty()
                || schema.primary_key.iter().any(|key| !columns.contains(key))
                || schema.columns.iter().any(|column| {
                    !matches!(
                        column.dtype.as_str(),
                        "string" | "bool" | "i64" | "u64" | "f64"
                    )
                })
                || results.insert(schema.dataset.clone(), schema).is_some()
            {
                return Err(manifest_error("机器结果 schema 身份、列、主键或类型无效"));
            }
        }
        if results.is_empty() {
            return Err(manifest_error("机器结果合同为空"));
        }
        Ok(Self { results })
    }

    pub fn selected(
        &self,
        input_tree: &Path,
        named_inputs: &[CosimNamedInput],
    ) -> Result<BTreeSet<String>, AdapterError> {
        let Some(selection) = named_inputs
            .iter()
            .find(|input| input.name == "study.result_selection")
        else {
            return Ok(self.results.keys().cloned().collect());
        };
        let file = std::fs::File::open(input_tree.join(&selection.relative_path))
            .map_err(|error| manifest_error(error.to_string()))?;
        let builder = ParquetRecordBatchReaderBuilder::try_new(file)
            .map_err(|error| manifest_error(error.to_string()))?;
        if builder.schema().fields().len() != 2
            || builder.schema().field(0).name() != "dataset"
            || builder.schema().field(1).name() != "selected"
            || builder.schema().field(1).data_type() != &DataType::Boolean
        {
            return Err(manifest_error(
                "结果选择必须为 [dataset:string, selected:bool]",
            ));
        }
        let mut seen = BTreeSet::new();
        let mut selected = BTreeSet::new();
        for batch in builder
            .build()
            .map_err(|error| manifest_error(error.to_string()))?
        {
            let batch = batch.map_err(|error| manifest_error(error.to_string()))?;
            let flags = batch
                .column(1)
                .as_any()
                .downcast_ref::<BooleanArray>()
                .ok_or_else(|| manifest_error("结果选择 selected 不是 bool"))?;
            for row in 0..batch.num_rows() {
                let name = string_value(batch.column(0).as_ref(), row)?;
                if flags.is_null(row)
                    || !self.results.contains_key(&name)
                    || !seen.insert(name.clone())
                {
                    return Err(manifest_error("结果选择包含空值、未知或重复 dataset"));
                }
                if flags.value(row) {
                    selected.insert(name);
                }
            }
        }
        // 当前协议中所有非空电气结果都必须保留；允许用户取消空事件表。
        if self
            .results
            .values()
            .any(|schema| schema.min_rows > 0 && !selected.contains(&schema.dataset))
        {
            return Err(manifest_error("结果选择缺少必需非空 dataset"));
        }
        Ok(selected)
    }

    pub fn validate(
        &self,
        manifest: &serde_json::Value,
        selected: &BTreeSet<String>,
        datasets: &mut [EngineDatasetOutput],
    ) -> Result<(), AdapterError> {
        if manifest["schema_id"] != "psa-helics.result-manifest"
            || manifest["schema_version"] != 1
            || manifest["study"] != "qsts"
        {
            return Err(manifest_error("结果清单协议身份无效"));
        }
        let entries = manifest["datasets"]
            .as_array()
            .ok_or_else(|| manifest_error("结果清单缺少 datasets"))?;
        let actual: BTreeSet<_> = datasets
            .iter()
            .map(|dataset| dataset.name.clone())
            .collect();
        if &actual != selected || entries.len() != selected.len() {
            return Err(manifest_error("实际 dataset 集合与本次结果选择不一致"));
        }
        for dataset in datasets {
            let schema = self
                .results
                .get(&dataset.name)
                .ok_or_else(|| manifest_error("未知结果 dataset"))?;
            let entry = entries
                .iter()
                .filter(|entry| entry["dataset"] == dataset.name)
                .collect::<Vec<_>>();
            if entry.len() != 1
                || entry[0]["schema_id"] != schema.schema_id
                || entry[0]["file"] != format!("{}.parquet", dataset.name)
                || entry[0]["byte_size"].as_u64() != Some(dataset.metadata.size_bytes)
            {
                return Err(manifest_error(format!(
                    "{} 缺少唯一 schema 身份",
                    dataset.name
                )));
            }
            validate_dataset(dataset, schema)?;
        }
        Ok(())
    }
}

fn validate_dataset(
    dataset: &mut EngineDatasetOutput,
    schema: &ResultSchema,
) -> Result<(), AdapterError> {
    if dataset.metadata.row_count < schema.min_rows
        || dataset.metadata.columns.len() != schema.columns.len()
    {
        return Err(manifest_error(format!(
            "{} 行数或列数不符合合同",
            dataset.name
        )));
    }
    for (actual, expected) in dataset.metadata.columns.iter_mut().zip(&schema.columns) {
        if actual.name != expected.name
            || !dtype_matches(&actual.dtype, &expected.dtype)
            || actual
                .unit
                .as_ref()
                .is_some_and(|unit| Some(unit) != expected.unit.as_ref())
        {
            return Err(manifest_error(format!(
                "{} 列 {} 的名称、顺序、类型或单位不符合合同",
                dataset.name, expected.name
            )));
        }
        // 引擎以 SI 数值导出；无物理单位 metadata 时从同二进制的权威 schema 恢复单位。
        actual.unit.clone_from(&expected.unit);
        actual.nullable = expected.nullable;
    }
    let file =
        std::fs::File::open(&dataset.path).map_err(|error| manifest_error(error.to_string()))?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)
        .map_err(|error| manifest_error(error.to_string()))?;
    let keys = schema
        .primary_key
        .iter()
        .map(|name| {
            builder
                .schema()
                .index_of(name)
                .map_err(|error| manifest_error(error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut seen = BTreeSet::new();
    for batch in builder
        .build()
        .map_err(|error| manifest_error(error.to_string()))?
    {
        let batch = batch.map_err(|error| manifest_error(error.to_string()))?;
        for (column, expected) in batch.columns().iter().zip(&schema.columns) {
            if !expected.nullable && column.null_count() != 0 {
                return Err(manifest_error(format!(
                    "{} 列 {} 不允许 null",
                    dataset.name, expected.name
                )));
            }
        }
        for row in 0..batch.num_rows() {
            let key = keys
                .iter()
                .map(|index| scalar_key(batch.column(*index).as_ref(), row))
                .collect::<Result<Vec<_>, _>>()?;
            if !seen.insert(key) {
                return Err(manifest_error(format!("{} 主键重复", dataset.name)));
            }
        }
    }
    Ok(())
}

fn dtype_matches(actual: &str, expected: &str) -> bool {
    match expected {
        "string" => matches!(actual, "Utf8" | "LargeUtf8" | "Utf8View"),
        "bool" => actual == "Boolean",
        "i64" => actual == "Int64",
        "u64" => actual == "UInt64",
        "f64" => actual == "Float64",
        _ => false,
    }
}

fn string_value(array: &dyn Array, row: usize) -> Result<String, AdapterError> {
    if array.is_null(row) {
        return Err(manifest_error("字符串身份不得为 null"));
    }
    if let Some(values) = array.as_any().downcast_ref::<StringArray>() {
        return Ok(values.value(row).into());
    }
    if let Some(values) = array.as_any().downcast_ref::<LargeStringArray>() {
        return Ok(values.value(row).into());
    }
    if let Some(values) = array.as_any().downcast_ref::<StringViewArray>() {
        return Ok(values.value(row).into());
    }
    Err(manifest_error("身份列必须是逻辑 string"))
}

fn scalar_key(array: &dyn Array, row: usize) -> Result<String, AdapterError> {
    if array.is_null(row) {
        return Err(manifest_error("主键不得为 null"));
    }
    if let Some(values) = array.as_any().downcast_ref::<UInt64Array>() {
        return Ok(format!("u:{}", values.value(row)));
    }
    if let Some(values) = array.as_any().downcast_ref::<Int64Array>() {
        return Ok(format!("i:{}", values.value(row)));
    }
    if let Some(values) = array.as_any().downcast_ref::<BooleanArray>() {
        return Ok(format!("b:{}", values.value(row)));
    }
    string_value(array, row).map(|value| format!("s:{value}"))
}
