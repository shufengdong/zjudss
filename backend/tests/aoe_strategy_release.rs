#![cfg(feature = "release-test")]
//! 真实 tensoreval AOE 策略发布门禁：运行 sparrowzz 两个可运行案例并核对侧车结果。

use std::path::{Path, PathBuf};

use arrow_array::{Array, Float64Array, StringViewArray, UInt64Array};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use serde::Serialize;
use sha2::{Digest, Sha256};
use zjudss::adapters::{
    ENGINE_CONTRACT_VERSION, EngineConfig, NamedInput, ProcessEngine, RunMode, RunSpec, SimEngine,
};
use zjudss::ingestion::{ExtractedTree, validate_aoe_bundle};
use zjudss::storage::ParquetInspector;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AoeReleaseReport {
    schema_version: u32,
    binary_sha256: String,
    engine_contract: String,
    aoe_docs_sha256: String,
    cases: Vec<AoeCaseReport>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AoeCaseReport {
    case_id: String,
    strategy_bundle_sha256: String,
    success: bool,
    datasets: Vec<DatasetReport>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DatasetReport {
    name: String,
    row_count: u64,
    columns: usize,
    size_bytes: u64,
}

struct CaseSpec {
    id: &'static str,
    script: &'static str,
    model_dir: &'static str,
    strategy_dir: &'static str,
    expected_qsts: (u64, usize),
    expected_summary: (u64, u64, u64),
    expected_step_rows: u64,
    expected_step_kinds: (usize, usize, usize),
    expected_times: &'static [f64],
    expected_loadbus_voltage: &'static [f64],
}

const CASES: &[CaseSpec] = &[
    CaseSpec {
        id: "aoe_low_voltage_cap_qsts",
        script: "aoe_low_voltage_cap_qsts.rss",
        model_dir: "models/aoe_low_voltage_cap",
        strategy_dir: "strategies/low_voltage_cap",
        expected_qsts: (8, 9),
        expected_summary: (1, 4, 0),
        expected_step_rows: 16,
        expected_step_kinds: (4, 8, 4),
        expected_times: &[30.0, 60.0, 90.0, 120.0],
        expected_loadbus_voltage: &[226.209936, 226.209936, 226.209936, 226.209936],
    },
    CaseSpec {
        id: "aoe_switch_control_qsts",
        script: "aoe_switch_control_qsts.rss",
        model_dir: "models/aoe_switch_control",
        strategy_dir: "strategies/switch_control",
        expected_qsts: (12, 9),
        expected_summary: (1, 5, 0),
        expected_step_rows: 10,
        expected_step_kinds: (4, 5, 1),
        expected_times: &[30.0, 60.0, 90.0, 120.0],
        expected_loadbus_voltage: &[228.941772, 224.650188, 224.650188, 224.650188],
    },
];

fn env_path(name: &str) -> PathBuf {
    let value = std::env::var_os(name).unwrap_or_else(|| panic!("release_aoe_missing:{name}"));
    let path = PathBuf::from(value);
    assert!(
        path.exists(),
        "release_aoe_path_invalid:{name}:{}",
        path.display()
    );
    path
}

fn copy_dir(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let destination = target.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &destination);
        } else {
            std::fs::copy(&path, &destination).unwrap();
        }
    }
}

fn sha256_tree(root: &Path) -> String {
    let mut hasher = Sha256::new();
    let mut files = Vec::new();
    collect(root, root, &mut files);
    files.sort();
    for relative in files {
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        hasher.update(std::fs::read(root.join(&relative)).unwrap());
        hasher.update([0]);
    }
    hex::encode(hasher.finalize())
}

fn collect(root: &Path, directory: &Path, files: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, files);
        } else {
            files.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

fn extracted_tree(root: &Path) -> ExtractedTree {
    let mut paths = Vec::new();
    collect_paths(root, root, &mut paths);
    ExtractedTree::from_files(root.to_path_buf(), paths).unwrap()
}

fn collect_paths(root: &Path, directory: &Path, paths: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect_paths(root, &path, paths);
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            paths.push((relative, path));
        }
    }
}

fn aoe_docs_sha256(sparrowzz: &Path) -> String {
    let bytes = std::fs::read(sparrowzz.join("dss/docs/aoe_custom_strategy.md")).unwrap();
    hex::encode(Sha256::digest(bytes))
}

fn dataset<'a>(
    datasets: &'a [zjudss::adapters::EngineDatasetOutput],
    name: &str,
) -> &'a zjudss::adapters::EngineDatasetOutput {
    datasets
        .iter()
        .find(|dataset| dataset.name == name)
        .unwrap_or_else(|| {
            panic!(
                "release_aoe_dataset_missing:{name}; actual={:?}",
                datasets
                    .iter()
                    .map(|dataset| &dataset.name)
                    .collect::<Vec<_>>()
            )
        })
}

fn qsts_loadbus_voltage(output: &zjudss::adapters::EngineDatasetOutput) -> Vec<(f64, f64)> {
    let file = std::fs::File::open(&output.path).unwrap();
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .unwrap()
        .build()
        .unwrap();
    let mut values = Vec::new();
    for batch in reader {
        let batch = batch.unwrap();
        let bus = batch
            .column_by_name("bus")
            .unwrap()
            .as_any()
            .downcast_ref::<StringViewArray>()
            .unwrap();
        let v_mag = batch
            .column_by_name("v_mag")
            .unwrap()
            .as_any()
            .downcast_ref::<Float64Array>()
            .unwrap();
        let time = batch
            .column_by_name("time")
            .unwrap()
            .as_any()
            .downcast_ref::<Float64Array>()
            .unwrap();
        for row in 0..batch.num_rows() {
            if bus.value(row) == "loadbus" {
                values.push((time.value(row), v_mag.value(row)));
            }
        }
    }
    values
}

/// 返回 (model, event, action) 行数、所有 action 是否成功、command_count 之和。
fn step_kinds(
    output: &zjudss::adapters::EngineDatasetOutput,
) -> ((usize, usize, usize), bool, u64) {
    let file = std::fs::File::open(&output.path).unwrap();
    let reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .unwrap()
        .build()
        .unwrap();
    let mut models = 0;
    let mut events = 0;
    let mut actions = 0;
    let mut actions_ok = true;
    let mut commands = 0;
    for batch in reader {
        let batch = batch.unwrap();
        let kind = batch
            .column_by_name("row_kind")
            .unwrap()
            .as_any()
            .downcast_ref::<StringViewArray>()
            .unwrap();
        let status = batch
            .column_by_name("action_status")
            .unwrap()
            .as_any()
            .downcast_ref::<StringViewArray>()
            .unwrap();
        let command = batch
            .column_by_name("command_count")
            .unwrap()
            .as_any()
            .downcast_ref::<UInt64Array>()
            .unwrap();
        for row in 0..batch.num_rows() {
            match kind.value(row) {
                "model" => models += 1,
                "event" => events += 1,
                "action" => {
                    actions += 1;
                    actions_ok &= status.value(row) == "success";
                }
                other => panic!("unknown strategy_step row_kind {other}"),
            }
            commands += command.value(row);
        }
    }
    ((models, events, actions), actions_ok, commands)
}

fn summary_counts(output: &zjudss::adapters::EngineDatasetOutput) -> (u64, u64) {
    let file = std::fs::File::open(&output.path).unwrap();
    let mut reader = ParquetRecordBatchReaderBuilder::try_new(file)
        .unwrap()
        .build()
        .unwrap();
    let batch = reader.next().unwrap().unwrap();
    let scan = batch
        .column_by_name("scan_count")
        .unwrap()
        .as_any()
        .downcast_ref::<UInt64Array>()
        .unwrap();
    let skipped = batch
        .column_by_name("skipped_count")
        .unwrap()
        .as_any()
        .downcast_ref::<UInt64Array>()
        .unwrap();
    assert_eq!(batch.num_rows(), 1);
    (scan.value(0), skipped.value(0))
}

#[tokio::test]
async fn real_tensoreval_runs_aoe_strategy_examples_and_publishes_sidecars() {
    let binary = env_path("TENSOREVAL_BIN");
    let sparrowzz = env_path("SPARROWZZ_DIR");
    let config = EngineConfig::probe(binary)
        .unwrap_or_else(|error| panic!("release_aoe_engine_probe:{}", error.code));
    let engine = ProcessEngine::new(config.clone());
    let dss = sparrowzz.join("dss");
    let temp = tempfile::tempdir().unwrap();
    let mut reports = Vec::new();

    for spec in CASES {
        let tree = temp.path().join(spec.id);
        let target_dss = tree.join("sparrowzz/dss");
        std::fs::create_dir_all(&target_dss).unwrap();
        std::fs::copy(dss.join(spec.script), target_dss.join(spec.script)).unwrap();
        copy_dir(&dss.join(spec.model_dir), &target_dss.join(spec.model_dir));
        copy_dir(
            &dss.join(spec.strategy_dir),
            &target_dss.join(spec.strategy_dir),
        );
        let dss_strategy = dss.join(spec.strategy_dir);
        let extracted = extracted_tree(&dss_strategy);
        let validated = validate_aoe_bundle(&extracted).unwrap_or_else(|error| {
            panic!("release_aoe_bundle_invalid:{}:{}", spec.id, error.code())
        });
        assert_eq!(validated.policy_version, 1);
        assert_eq!(validated.models.len(), 1);
        let result_dir = temp.path().join(format!("results-{}", spec.id));
        std::fs::create_dir_all(&result_dir).unwrap();
        let output = engine
            .run_dataframe(RunSpec {
                mode: RunMode::Dataframe,
                input_tree: tree,
                script_path: PathBuf::from(format!("sparrowzz/dss/{}", spec.script)),
                named_inputs: Vec::<NamedInput>::new(),
                result_dir: result_dir.clone(),
            })
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "release_aoe_engine_failed:{}:{}; diagnostics={:?}",
                    spec.id, error.code, error.diagnostics
                )
            });
        let qsts = dataset(&output.datasets, "qsts_voltage");
        let loadbus = qsts_loadbus_voltage(qsts);
        assert_eq!(
            loadbus.len(),
            spec.expected_times.len(),
            "{} loadbus rows",
            spec.id
        );
        for (index, (time, voltage)) in loadbus.iter().enumerate() {
            assert!(
                (time - spec.expected_times[index]).abs() < 1e-6,
                "{} time {} != {}",
                spec.id,
                time,
                spec.expected_times[index]
            );
            assert!(
                (voltage - spec.expected_loadbus_voltage[index]).abs() < 1e-6,
                "{} loadbus voltage {} != {}",
                spec.id,
                voltage,
                spec.expected_loadbus_voltage[index]
            );
        }
        assert_eq!(
            (qsts.metadata.row_count, qsts.metadata.columns.len()),
            spec.expected_qsts,
            "{} qsts shape",
            spec.id
        );
        let summary = dataset(&output.datasets, "strategy_summary");
        assert_eq!(
            (summary.metadata.row_count, summary.metadata.columns.len()),
            (spec.expected_summary.0, 2),
            "{} summary shape",
            spec.id
        );
        assert_eq!(
            summary_counts(summary),
            (spec.expected_summary.1, spec.expected_summary.2),
            "{} scan/skipped",
            spec.id
        );
        let step = dataset(&output.datasets, "strategy_step");
        assert_eq!(
            step.metadata.row_count, spec.expected_step_rows,
            "{} step rows",
            spec.id
        );
        let (kinds, actions_ok, commands) = step_kinds(step);
        assert_eq!(
            kinds, spec.expected_step_kinds,
            "{} model/event/action rows",
            spec.id
        );
        assert!(actions_ok, "{} action rows must succeed", spec.id);
        if spec.id == "aoe_low_voltage_cap_qsts" {
            assert_eq!(commands, 0, "read-only case must not request commands");
        } else {
            assert_eq!(commands, 1, "switch case must request exactly one command");
        }
        reports.push(AoeCaseReport {
            case_id: spec.id.into(),
            strategy_bundle_sha256: sha256_tree(&dss_strategy),
            success: true,
            datasets: output
                .datasets
                .iter()
                .map(|dataset| DatasetReport {
                    name: dataset.name.clone(),
                    row_count: dataset.metadata.row_count,
                    columns: dataset.metadata.columns.len(),
                    size_bytes: dataset.metadata.size_bytes,
                })
                .collect(),
        });
        for dataset in &output.datasets {
            assert!(
                ParquetInspector::metadata(&dataset.path).unwrap().snappy,
                "{} must stay Snappy Parquet",
                dataset.name
            );
        }
        assert!(
            !output
                .datasets
                .iter()
                .any(|dataset| dataset.name == "execution_trace"),
            "AOE must not publish execution_trace"
        );
    }

    let report = AoeReleaseReport {
        schema_version: 1,
        binary_sha256: config.binary_sha256,
        engine_contract: ENGINE_CONTRACT_VERSION.into(),
        aoe_docs_sha256: aoe_docs_sha256(&sparrowzz),
        cases: reports,
    };
    if let Some(path) = std::env::var_os("RELEASE_AOE_REPORT") {
        let path = PathBuf::from(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    }
}
