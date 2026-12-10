//! 受控 Struct JSON 到 Snappy Parquet 的编码；非空对象为单行，零列对象须满足零行合同。
//!
//! 资源替换与执行 overlay 均保留调用方提供的完整值：省略不补默认，显式 null 按 nullable 校验。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use arrow_array::types::Float64Type;
use arrow_array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int64Array, ListArray, RecordBatch,
    RecordBatchOptions, StringViewArray, UInt32Array, UInt64Array,
};
use arrow_buffer::{OffsetBuffer, ScalarBuffer};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;
use serde_json::Value;

use crate::catalog::{DataFrameSchemaContract, DataTypeContract, RowCountConstraint};

use super::{DataResourceError, DataResourceService};

pub(crate) struct EncodedStruct {
    pub bytes: Vec<u8>,
    pub columns: Vec<crate::application::dataframe_reader::DataFrameColumn>,
    pub values: serde_json::Map<String, Value>,
}

/// 拒绝未知字段后按合同顺序编码显式值，并返回实际列与规范值供资源元数据/差异使用。
pub(crate) fn struct_parquet(
    contract: &DataFrameSchemaContract,
    values: &serde_json::Map<String, Value>,
) -> Result<EncodedStruct, DataResourceError> {
    encode_struct_parquet(contract, values)
}

/// 编码已解析并冻结的有效值，字段省略必须原样保留，不能在执行前重新插入目录默认值。
pub(crate) fn effective_struct_parquet(
    contract: &DataFrameSchemaContract,
    values: &serde_json::Map<String, Value>,
) -> Result<Vec<u8>, DataResourceError> {
    encode_struct_parquet(contract, values).map(|encoded| encoded.bytes)
}

fn encode_struct_parquet(
    contract: &DataFrameSchemaContract,
    values: &serde_json::Map<String, Value>,
) -> Result<EncodedStruct, DataResourceError> {
    let known = contract
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect::<BTreeSet<_>>();
    if values.keys().any(|name| !known.contains(name.as_str())) {
        return Err(DataResourceService::invalid(
            "structured_values_invalid",
            "values 包含 schema 未声明字段",
        ));
    }
    let mut fields = Vec::new();
    let mut arrays = Vec::<ArrayRef>::new();
    let mut columns = Vec::new();
    let mut effective_values = serde_json::Map::new();
    for field in &contract.fields {
        let effective_value = values.get(&field.name).cloned();
        if field.required && effective_value.is_none() {
            return Err(DataResourceService::invalid(
                "structured_values_invalid",
                &format!("缺少必填字段 {}", field.name),
            ));
        }
        // 缺省可选字段保持无列；否则 null 列会在模板比较中伪造用户删除覆盖。
        if !field.required && effective_value.is_none() {
            continue;
        }
        let (dtype, array) = struct_array(
            &field.dtype,
            effective_value.as_ref(),
            field.nullable,
            &field.name,
        )?;
        let effective =
            crate::application::dataframe_reader::value(array.as_ref(), 0, &mut BTreeMap::new())
                .map_err(|error| {
                    DataResourceService::invalid("structured_values_invalid", &error.to_string())
                })?;
        effective_values.insert(field.name.clone(), effective);
        columns.push(crate::application::dataframe_reader::DataFrameColumn {
            name: field.name.clone(),
            dtype: dtype_label(&field.dtype),
            nullable: field.nullable,
            unit: Some(field.unit.0.clone()),
        });
        fields.push(Field::new(&field.name, dtype, field.nullable));
        arrays.push(array);
    }
    // Parquet 无列时不能表示一行；仅允许合同接受的规范零行零列，不制造占位字段。
    let row_count = usize::from(!fields.is_empty());
    let valid_row_count = match contract.row_count {
        RowCountConstraint::Zero => row_count == 0,
        RowCountConstraint::One | RowCountConstraint::OneOrMore => row_count == 1,
        RowCountConstraint::ZeroOrOne | RowCountConstraint::ZeroOrMore => true,
    };
    if !valid_row_count {
        return Err(DataResourceService::invalid(
            "structured_values_invalid",
            "Struct 行数与合同不符；至少一行的合同不能编码没有列的参数对象",
        ));
    }
    let schema = Arc::new(Schema::new(fields));
    let batch = RecordBatch::try_new_with_options(
        schema.clone(),
        arrays,
        &RecordBatchOptions::new().with_row_count(Some(row_count)),
    )
    .map_err(|error| {
        DataResourceService::invalid("structured_values_invalid", &error.to_string())
    })?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let mut output = Vec::new();
    let mut writer =
        ArrowWriter::try_new(&mut output, schema, Some(properties)).map_err(|error| {
            DataResourceService::invalid("structured_values_invalid", &error.to_string())
        })?;
    writer
        .write(&batch)
        .and_then(|_| writer.close().map(|_| ()))
        .map_err(|error| {
            DataResourceService::invalid("structured_values_invalid", &error.to_string())
        })?;
    Ok(EncodedStruct {
        bytes: output,
        columns,
        values: effective_values,
    })
}
/// 编码一个字段的一行值。整数物理类型归并为 UInt32/UInt64/Int64，
/// constructor 仅支持 list<f64> 和 list<str>；范围、枚举等 card 约束不在此函数校验。
fn struct_array(
    dtype: &DataTypeContract,
    value: Option<&Value>,
    nullable: bool,
    name: &str,
) -> Result<(DataType, ArrayRef), DataResourceError> {
    let null = value.is_none_or(Value::is_null);
    if null && !nullable {
        return Err(DataResourceService::invalid(
            "structured_values_invalid",
            &format!("字段 {name} 不能为空"),
        ));
    }
    match dtype {
        DataTypeContract::Primitive { name: kind } | DataTypeContract::Semantic { name: kind }
            if kind == "str" || kind.contains("string") =>
        {
            let item = if null {
                None
            } else {
                Some(value.unwrap().as_str().ok_or_else(|| {
                    DataResourceService::invalid(
                        "structured_values_invalid",
                        &format!("字段 {name} 必须是字符串"),
                    )
                })?)
            };
            Ok((
                DataType::Utf8View,
                Arc::new(StringViewArray::from(vec![item])),
            ))
        }
        DataTypeContract::Primitive { name: kind } | DataTypeContract::Semantic { name: kind }
            if kind == "bool" =>
        {
            let item = if null {
                None
            } else {
                Some(value.unwrap().as_bool().ok_or_else(|| {
                    DataResourceService::invalid(
                        "structured_values_invalid",
                        &format!("字段 {name} 必须是布尔值"),
                    )
                })?)
            };
            Ok((DataType::Boolean, Arc::new(BooleanArray::from(vec![item]))))
        }
        DataTypeContract::Primitive { name: kind } | DataTypeContract::Semantic { name: kind }
            if kind == "f64" || kind.contains("float") =>
        {
            let item = if null {
                None
            } else {
                Some(value.unwrap().as_f64().ok_or_else(|| {
                    DataResourceService::invalid(
                        "structured_values_invalid",
                        &format!("字段 {name} 必须是数值"),
                    )
                })?)
            };
            Ok((DataType::Float64, Arc::new(Float64Array::from(vec![item]))))
        }
        DataTypeContract::Primitive { name: kind } | DataTypeContract::Semantic { name: kind }
            if matches_u64_kind(kind) =>
        {
            let item = if null {
                None
            } else {
                Some(value.unwrap().as_u64().ok_or_else(|| {
                    DataResourceService::invalid(
                        "structured_values_invalid",
                        &format!("字段 {name} 必须是非负整数"),
                    )
                })?)
            };
            Ok((DataType::UInt64, Arc::new(UInt64Array::from(vec![item]))))
        }
        DataTypeContract::Primitive { name: kind } | DataTypeContract::Semantic { name: kind }
            if matches_uint_kind(kind) =>
        {
            let item = if null {
                None
            } else {
                Some(
                    u32::try_from(value.unwrap().as_u64().ok_or_else(|| {
                        DataResourceService::invalid(
                            "structured_values_invalid",
                            &format!("字段 {name} 必须是非负整数"),
                        )
                    })?)
                    .map_err(|_| {
                        DataResourceService::invalid(
                            "structured_values_invalid",
                            &format!("字段 {name} 超出 u32 范围"),
                        )
                    })?,
                )
            };
            Ok((DataType::UInt32, Arc::new(UInt32Array::from(vec![item]))))
        }
        DataTypeContract::Primitive { name: kind } | DataTypeContract::Semantic { name: kind }
            if matches_int_kind(kind) =>
        {
            let item = if null {
                None
            } else {
                Some(value.unwrap().as_i64().ok_or_else(|| {
                    DataResourceService::invalid(
                        "structured_values_invalid",
                        &format!("字段 {name} 必须是整数"),
                    )
                })?)
            };
            Ok((DataType::Int64, Arc::new(Int64Array::from(vec![item]))))
        }
        DataTypeContract::Constructor {
            name: kind,
            element,
        } if kind == "list"
            && matches!(element.as_ref(),DataTypeContract::Primitive{name} if name=="f64") =>
        {
            let items = if null {
                None
            } else {
                Some(
                    value
                        .unwrap()
                        .as_array()
                        .ok_or_else(|| {
                            DataResourceService::invalid(
                                "structured_values_invalid",
                                &format!("字段 {name} 必须是数组"),
                            )
                        })?
                        .iter()
                        .map(|item| {
                            item.as_f64().ok_or_else(|| {
                                DataResourceService::invalid(
                                    "structured_values_invalid",
                                    &format!("字段 {name} 包含非数值"),
                                )
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                )
            };
            let array = ListArray::from_iter_primitive::<Float64Type, _, _>(vec![
                items.map(|row| row.into_iter().map(Some).collect::<Vec<_>>()),
            ]);
            Ok((array.data_type().clone(), Arc::new(array)))
        }
        DataTypeContract::Constructor {
            name: kind,
            element,
        } if kind == "list"
            && matches!(element.as_ref(),DataTypeContract::Primitive{name} if name=="str") =>
        {
            let items = if null {
                None
            } else {
                Some(
                    value
                        .unwrap()
                        .as_array()
                        .ok_or_else(|| {
                            DataResourceService::invalid(
                                "structured_values_invalid",
                                &format!("字段 {name} 必须是数组"),
                            )
                        })?
                        .iter()
                        .map(|item| {
                            item.as_str().ok_or_else(|| {
                                DataResourceService::invalid(
                                    "structured_values_invalid",
                                    &format!("字段 {name} 包含非字符串项"),
                                )
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                )
            };
            let inner_values = items.clone().unwrap_or_default();
            let inner =
                StringViewArray::from(inner_values.iter().map(|s| Some(*s)).collect::<Vec<_>>());
            let inner_len = inner.len();
            let scalar = ScalarBuffer::<i32>::from(vec![0i32, inner_len as i32]);
            let offsets = OffsetBuffer::<i32>::new(scalar);
            let list_field = Arc::new(Field::new("item", DataType::Utf8View, true));
            let array = ListArray::new(
                list_field,
                offsets,
                Arc::new(inner),
                if items.is_none() {
                    Some(arrow_buffer::NullBuffer::from(vec![false]))
                } else {
                    None
                },
            );
            Ok((array.data_type().clone(), Arc::new(array)))
        }
        _ => Err(DataResourceService::invalid(
            "structured_values_invalid",
            &format!("字段 {name} 的 dtype 暂不支持"),
        )),
    }
}
pub(super) fn matches_int_kind(kind: &str) -> bool {
    matches!(kind, "i8" | "i16" | "i32" | "i64")
        || kind.starts_with("i8_")
        || kind.starts_with("i16_")
        || kind.starts_with("i32_")
        || kind.starts_with("i64_")
        || kind.contains("int")
}

pub(super) fn matches_uint_kind(kind: &str) -> bool {
    matches!(kind, "u8" | "u16" | "u32")
        || kind.starts_with("u8_")
        || kind.starts_with("u16_")
        || kind.starts_with("u32_")
}

fn matches_u64_kind(kind: &str) -> bool {
    kind == "u64" || kind.starts_with("u64_")
}

pub(super) fn dtype_label(dtype: &DataTypeContract) -> String {
    match dtype {
        DataTypeContract::Primitive { name } | DataTypeContract::Semantic { name } => name.clone(),
        DataTypeContract::Constructor { name, element } => {
            format!("{}<{}>", name, dtype_label(element))
        }
    }
}

#[cfg(test)]
mod tests {
    use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
    use serde_json::json;

    use super::{effective_struct_parquet, struct_parquet};
    use crate::catalog::DataFrameSchemaContract;

    fn contract() -> DataFrameSchemaContract {
        let mut contract: DataFrameSchemaContract = serde_json::from_value(json!({
            "schemaRef":"params.test", "kind":"struct", "rowCount":"one", "shape":"uniform",
            "columnPolicy":{"mode":"closed","unknownColumns":"forbidden"},
            "fields":[
                {"name":"name","dtype":{"kind":"primitive","name":"str"},"required":true,"nullable":false,"unit":"not_applicable"},
                {"name":"algorithm","dtype":{"kind":"primitive","name":"str"},"required":false,"nullable":true,"unit":"not_applicable"},
                {"name":"max_iter","dtype":{"kind":"primitive","name":"u32"},"required":false,"nullable":true,"unit":"not_applicable"}
            ],
            "stableKeys":[],"sortKeys":[],"columnAliases":{},"allowedConversions":[],"rules":[],"discriminator":null,"variants":[],"schemaHash":"test"
        })).unwrap();
        contract.fields[2].explicit_default = Some(json!(100));
        contract
    }

    fn columns(bytes: Vec<u8>) -> Vec<String> {
        let mut file = tempfile::tempfile().unwrap();
        std::io::Write::write_all(&mut file, &bytes).unwrap();
        let reader = ParquetRecordBatchReaderBuilder::try_new(file).unwrap();
        reader
            .schema()
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .collect()
    }

    #[test]
    fn omitted_optional_scalar_columns_stay_absent_even_with_catalog_defaults() {
        let values = json!({"name":"parameters"});
        let bytes = struct_parquet(&contract(), values.as_object().unwrap())
            .unwrap()
            .bytes;
        assert_eq!(columns(bytes), vec!["name"]);
    }

    #[test]
    fn explicitly_requested_nullable_scalar_is_preserved_as_null() {
        let values = json!({"name":"parameters", "algorithm":null});
        let bytes = struct_parquet(&contract(), values.as_object().unwrap())
            .unwrap()
            .bytes;
        assert_eq!(columns(bytes), vec!["name", "algorithm"]);
    }

    #[test]
    fn effective_struct_omission_does_not_reinsert_a_default() {
        let values = json!({"name":"parameters"});
        let bytes = effective_struct_parquet(&contract(), values.as_object().unwrap()).unwrap();
        assert_eq!(columns(bytes), vec!["name"]);
    }

    #[test]
    fn effective_struct_missing_required_field_is_not_replaced_with_a_zero_value() {
        let error = effective_struct_parquet(
            &contract(),
            json!({"algorithm":"normal"}).as_object().unwrap(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "structured_values_invalid");
    }

    #[test]
    fn empty_optional_struct_encodes_zero_rows_only_when_the_contract_allows_it() {
        use crate::catalog::RowCountConstraint;
        for row_count in [
            RowCountConstraint::Zero,
            RowCountConstraint::ZeroOrOne,
            RowCountConstraint::ZeroOrMore,
        ] {
            let mut schema = contract();
            schema.fields.remove(0);
            schema.row_count = row_count;
            let bytes = effective_struct_parquet(&schema, json!({}).as_object().unwrap()).unwrap();
            let mut file = tempfile::tempfile().unwrap();
            std::io::Write::write_all(&mut file, &bytes).unwrap();
            let reader = ParquetRecordBatchReaderBuilder::try_new(file).unwrap();
            assert!(reader.schema().fields().is_empty());
            assert_eq!(reader.metadata().file_metadata().num_rows(), 0);
            assert_eq!(
                reader
                    .build()
                    .unwrap()
                    .map(|batch| batch.unwrap().num_rows())
                    .sum::<usize>(),
                0
            );
        }
        for row_count in [RowCountConstraint::One, RowCountConstraint::OneOrMore] {
            let mut schema = contract();
            schema.fields.remove(0);
            schema.row_count = row_count;
            let error =
                effective_struct_parquet(&schema, json!({}).as_object().unwrap()).unwrap_err();
            assert_eq!(error.code(), "structured_values_invalid");
        }
    }

    #[test]
    fn effective_explicit_null_keeps_a_real_nullable_column_and_one_row() {
        let mut schema = contract();
        schema.fields.remove(0);
        let bytes =
            effective_struct_parquet(&schema, json!({"algorithm":null}).as_object().unwrap())
                .unwrap();
        let mut file = tempfile::tempfile().unwrap();
        std::io::Write::write_all(&mut file, &bytes).unwrap();
        let reader = ParquetRecordBatchReaderBuilder::try_new(file).unwrap();
        assert_eq!(reader.schema().fields().len(), 1);
        assert_eq!(reader.metadata().file_metadata().num_rows(), 1);
    }
}
