//! 浏览器合同测试只替换外部 CosimEngine；配置、HTTP、SQLite 与 CAS 使用生产实现。

use crate::adapters::helics::*;
use crate::adapters::{
    AdapterError, CapturedStream, EngineDatasetOutput, ErrorCategory, InspectOutcome,
};
use crate::engine_resources::{HelicsCase, HelicsPccDefault, HelicsResourceSnapshot};
use crate::storage::ParquetInspector;
use arrow_array::{BooleanArray, Float64Array, Int64Array, RecordBatch, StringArray, UInt64Array};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CosimScenario {
    Success,
    Failure,
    Wait { barrier_id: String },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimCall {
    pub operation: String,
    pub pccs: serde_json::Value,
}

pub struct ScenarioCosimEngine {
    capabilities: HelicsCapabilities,
    scenarios: Mutex<VecDeque<CosimScenario>>,
    barriers: Mutex<HashMap<String, Arc<Notify>>>,
    calls: Mutex<Vec<CosimCall>>,
}
impl Default for ScenarioCosimEngine {
    fn default() -> Self {
        Self { capabilities: serde_json::from_value(json!({"engine_kind":"psa_helics","engine_contract":"psa-helics-parquet-v1","case_schema":{"id":"psa-helics.case","version":1},"helics_version":"3.7.1"})).unwrap(), scenarios: Mutex::default(), barriers: Mutex::default(), calls: Mutex::default() }
    }
}
impl ScenarioCosimEngine {
    pub fn enqueue(&self, scenario: CosimScenario) {
        if let CosimScenario::Wait { barrier_id } = &scenario {
            self.barriers
                .lock()
                .unwrap()
                .insert(barrier_id.clone(), Arc::new(Notify::new()));
        }
        self.scenarios.lock().unwrap().push_back(scenario);
    }
    pub fn release(&self, id: &str) -> bool {
        if let Some(gate) = self.barriers.lock().unwrap().get(id) {
            gate.notify_one();
            true
        } else {
            false
        }
    }
    pub fn calls(&self) -> Vec<CosimCall> {
        self.calls.lock().unwrap().clone()
    }
}
fn failure(message: impl ToString) -> AdapterError {
    AdapterError::new(
        "scenario_cosim_failed",
        ErrorCategory::Internal,
        message.to_string(),
    )
}

#[async_trait]
impl CosimEngine for ScenarioCosimEngine {
    fn capabilities(&self) -> &HelicsCapabilities {
        &self.capabilities
    }
    fn binary_sha256(&self) -> &str {
        "e2e-controlled-cosim-engine"
    }
    async fn project(&self, _: CosimProjectSpec) -> Result<CosimProjected, AdapterError> {
        Err(failure("浏览器合同不调用投影"))
    }
    async fn validate(&self, _: CosimValidateSpec) -> Result<InspectOutcome, AdapterError> {
        Err(failure("浏览器合同不调用外部校验"))
    }
    async fn compose(&self, spec: CosimComposeSpec) -> Result<CosimComposed, AdapterError> {
        let pccs = serde_json::to_value(&spec.pccs).map_err(failure)?;
        self.calls.lock().unwrap().push(CosimCall {
            operation: "compose".into(),
            pccs: pccs.clone(),
        });
        let target = spec.input_tree.join(&spec.case_out_relative);
        std::fs::create_dir_all(&target).map_err(failure)?;
        std::fs::write(
            target.join("manifest.json"),
            json!({"pccs":pccs}).to_string(),
        )
        .map_err(failure)?;
        Ok(CosimComposed {
            case_relative: spec.case_out_relative,
            manifest: json!({"pccs":pccs}),
        })
    }
    async fn run(&self, spec: CosimRunSpec) -> Result<CosimRunOutput, AdapterError> {
        self.calls.lock().unwrap().push(CosimCall {
            operation: "run".into(),
            pccs: json!(null),
        });
        let scenario = self
            .scenarios
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| failure("缺少明确的联仿测试场景"))?;
        match scenario {
            CosimScenario::Failure => return Err(failure("受控联仿失败")),
            CosimScenario::Wait { barrier_id } => {
                let gate = self
                    .barriers
                    .lock()
                    .unwrap()
                    .get(&barrier_id)
                    .cloned()
                    .ok_or_else(|| failure("缺少屏障"))?;
                gate.notified().await;
            }
            CosimScenario::Success => {}
        }
        std::fs::create_dir_all(&spec.result_dir).map_err(failure)?;
        let mut names = vec![
            "bus_voltage".to_string(),
            "pcc_exchange".into(),
            "coupling_status".into(),
            "event".into(),
            "summary".into(),
        ];
        if let Some(input) = spec
            .named_inputs
            .iter()
            .find(|input| input.name == "study.result_selection")
        {
            names.clear();
            let reader = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(
                std::fs::File::open(spec.input_tree.join(&input.relative_path)).map_err(failure)?,
            )
            .map_err(failure)?
            .build()
            .map_err(failure)?;
            for batch in reader {
                let batch = batch.map_err(failure)?;
                let datasets = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .ok_or_else(|| failure("dataset列类型"))?;
                let selected = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<BooleanArray>()
                    .ok_or_else(|| failure("selected列类型"))?;
                for row in 0..batch.num_rows() {
                    if selected.value(row) {
                        names.push(datasets.value(row).to_string());
                    }
                }
            }
        }
        let mut datasets = Vec::new();
        for name in names {
            // 元数据必须来自实际写入、再次读取的 Snappy Parquet，禁止硬填成功行数或字节数。
            let batch = result_batch(&name)?;
            let path = spec.result_dir.join(format!("{name}.parquet"));
            let props = parquet::file::properties::WriterProperties::builder()
                .set_compression(parquet::basic::Compression::SNAPPY)
                .build();
            let mut writer = parquet::arrow::ArrowWriter::try_new(
                std::fs::File::create(&path).map_err(failure)?,
                batch.schema(),
                Some(props),
            )
            .map_err(failure)?;
            writer.write(&batch).map_err(failure)?;
            writer.close().map_err(failure)?;
            datasets.push(EngineDatasetOutput {
                name,
                metadata: ParquetInspector::metadata(&path).map_err(failure)?,
                path,
            });
        }
        let result_manifest = json!({"schema_id":"psa-helics.result-manifest","schema_version":1,"study":"qsts","datasets": datasets.iter().map(|output| json!({"dataset":output.name,"schema_id":format!("psa-helics.result.{}/1",output.name),"file":format!("{}.parquet",output.name),"rows":output.metadata.row_count,"byte_size":output.metadata.size_bytes,"sha256":file_hash(&output.path)})).collect::<Vec<_>>()});
        Ok(CosimRunOutput {
            exit_code: 0,
            stdout: CapturedStream::empty(),
            stderr: CapturedStream::empty(),
            datasets,
            result_manifest,
        })
    }
    async fn replay(&self, _: &Path) -> Result<serde_json::Value, AdapterError> {
        Err(failure("浏览器合同不调用回放"))
    }
}

fn file_hash(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(
        std::fs::read(path).expect("读取已写入的测试结果"),
    ))
}

/// 列、类型、可空性和单位复制自发行机器合同；行值仅用于确定性浏览器读取验收。
fn result_batch(name: &str) -> Result<RecordBatch, AdapterError> {
    let contract: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/cosim-result-schemas.json"
    ))
    .map_err(failure)?;
    let schema = contract["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|schema| schema["dataset"] == name)
        .ok_or_else(|| failure("未知结果"))?;
    let mut fields = Vec::new();
    let mut columns: Vec<arrow_array::ArrayRef> = Vec::new();
    let rows = if name == "summary" { 1 } else { 45 };
    for column in schema["columns"].as_array().unwrap() {
        let label = column["name"].as_str().unwrap();
        let (dtype, array): (arrow_schema::DataType, arrow_array::ArrayRef) =
            match column["dtype"].as_str().unwrap() {
                "string" => {
                    let value = match label {
                        "study" => "qsts",
                        "status" => "succeeded",
                        "phase" => "A",
                        "to_federate" => "mg1",
                        _ => "dn",
                    };
                    (
                        arrow_schema::DataType::Utf8,
                        Arc::new(StringArray::from(vec![value; rows])),
                    )
                }
                "u64" => (
                    arrow_schema::DataType::UInt64,
                    Arc::new(UInt64Array::from_iter_values(0..rows as u64)),
                ),
                "i64" => (
                    arrow_schema::DataType::Int64,
                    Arc::new(Int64Array::from(vec![44; rows])),
                ),
                "bool" => (
                    arrow_schema::DataType::Boolean,
                    Arc::new(BooleanArray::from(vec![true; rows])),
                ),
                "f64" => (
                    arrow_schema::DataType::Float64,
                    Arc::new(Float64Array::from(vec![
                        if label == "v_mag_v" {
                            24000.0
                        } else {
                            0.0
                        };
                        rows
                    ])),
                ),
                _ => return Err(failure("不支持的机器合同列类型")),
            };
        let mut field =
            arrow_schema::Field::new(label, dtype, column["nullable"].as_bool().unwrap());
        if let Some(unit) = column["unit"].as_str() {
            field = field.with_metadata(HashMap::from([("unit".into(), unit.into())]));
        }
        fields.push(field);
        columns.push(array);
    }
    RecordBatch::try_new(Arc::new(arrow_schema::Schema::new(fields)), columns).map_err(failure)
}

/// 构造隔离的模板快照，生产加载器与生产资源树不受影响。
pub fn prepare_cosim_fixture(data_dir: &Path) -> Arc<HelicsResourceSnapshot> {
    let root = data_dir.join("cosim-fixture");
    let case_root = root.join("ieee34_one_microgrid");
    std::fs::create_dir_all(&case_root).unwrap();
    let manifest = b"{\"fixture\":\"controlled-external-engine\"}";
    std::fs::write(case_root.join("manifest.json"), manifest).unwrap();
    use sha2::{Digest, Sha256};
    Arc::new(HelicsResourceSnapshot {
        id: "e2e-cosim-snapshot".into(),
        root: root.clone(),
        docs_root: root.join("docs"),
        catalog_sha256: "0".repeat(64),
        docs_manifest_sha256: "1".repeat(64),
        engine_kind: "psa_helics".into(),
        engine_contract: "psa-helics-parquet-v1".into(),
        sections: Vec::new(),
        cases: vec![HelicsCase {
            case_id: "ieee34_one_microgrid".into(),
            study: "qsts".into(),
            manifest_sha256: hex::encode(Sha256::digest(manifest)),
            required_capabilities: Vec::new(),
            platforms: vec!["linux-x86_64".into()],
            status: "published".into(),
            variant: Some("one_mg".into()),
            networks: vec!["dn".into(), "mg1".into()],
            microgrids: vec!["mg1".into()],
            tick_count: Some(61),
            step_s: Some(60.0),
            pcc_defaults: vec![HelicsPccDefault {
                microgrid: "mg1".into(),
                distribution_bus: "stub".into(),
                microgrid_bus: "stub".into(),
                zb_r: 0.01,
                zb_x: 0.03,
            }],
            root: case_root,
        }],
    })
}
