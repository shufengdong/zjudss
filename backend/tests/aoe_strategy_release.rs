#![cfg(feature = "release-test")]
//! 真实 tensoreval AOE 策略发布门禁：运行 sparrowzz 两个可运行案例并核对侧车结果。

use std::path::{Path, PathBuf};

use arrow_array::builder::{ListBuilder, StringBuilder};
use arrow_array::{Array, Float64Array, RecordBatch, StringViewArray, UInt32Array, UInt64Array};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::Arc;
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
    dataframe_catalog_sha256: String,
    cases: Vec<AoeCaseReport>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AoeCaseReport {
    case_id: String,
    strategy_bundle_sha256: String,
    script_sha256: String,
    control_mode: String,
    fault_and_trace: bool,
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
    expected_final_qsts: (u64, usize),
    expected_summary: (u64, u64, u64),
    expected_step_rows: u64,
    expected_step_kinds: (usize, usize, usize),
    expected_times: &'static [f64],
    expected_final_loadbus_voltage: f64,
}

const CASES: &[CaseSpec] = &[
    CaseSpec {
        id: "aoe_low_voltage_cap_qsts",
        script: "basic/aoe_low_voltage_cap_qsts.rss",
        model_dir: "basic/aoe_low_voltage_cap",
        strategy_dir: "strategies/low_voltage_cap",
        expected_final_qsts: (2, 9),
        expected_summary: (1, 4, 0),
        expected_step_rows: 16,
        expected_step_kinds: (4, 8, 4),
        expected_times: &[30.0, 60.0, 90.0, 120.0],
        expected_final_loadbus_voltage: 226.209936,
    },
    CaseSpec {
        id: "aoe_switch_control_qsts",
        script: "basic/aoe_switch_control_qsts.rss",
        model_dir: "basic/aoe_switch_control",
        strategy_dir: "strategies/switch_control",
        expected_final_qsts: (3, 9),
        expected_summary: (1, 5, 0),
        expected_step_rows: 10,
        expected_step_kinds: (4, 5, 1),
        expected_times: &[30.0, 60.0, 90.0, 120.0],
        expected_final_loadbus_voltage: 224.650188,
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
            if command.is_valid(row) {
                commands += command.value(row);
            }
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

// These column orders are the current dataframes.json / qsts_output.rs contract.
const STEP_COLUMNS: &[&str] = &[
    "step_index",
    "planned_time_s",
    "control_time_s",
    "candidate_version",
    "model_id",
    "row_kind",
    "scan_status",
    "skip_reason",
    "command_count",
    "event_id",
    "happened",
    "action_index",
    "source_event_id",
    "target_event_id",
    "action_status",
    "strategy_id",
];
const AUDIT_COLUMNS: &[&str] = &[
    "step_index",
    "alias",
    "command_id",
    "aoe_id",
    "action_index",
    "candidate_version",
    "due_time_s",
    "applied_time_s",
    "state",
    "reason",
    "strategy_id",
];
const SOURCE_COLUMNS: &[&str] = &[
    "strategy_index",
    "strategy_id",
    "source_kind",
    "source_locator",
    "source_location_sha256",
    "manifest_sha256",
    "bundle_schema",
    "policy_version",
];

fn columns(output: &zjudss::adapters::EngineDatasetOutput, expected: &[&str]) {
    assert_eq!(
        output
            .metadata
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        expected,
        "{} fixed column order",
        output.name,
    );
}

fn batches(output: &zjudss::adapters::EngineDatasetOutput) -> Vec<RecordBatch> {
    ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(&output.path).unwrap())
        .unwrap()
        .build()
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn string<'a>(batch: &'a RecordBatch, name: &str) -> &'a StringViewArray {
    batch
        .column_by_name(name)
        .unwrap()
        .as_any()
        .downcast_ref()
        .unwrap()
}

fn uint<'a>(batch: &'a RecordBatch, name: &str) -> &'a UInt64Array {
    batch
        .column_by_name(name)
        .unwrap()
        .as_any()
        .downcast_ref()
        .unwrap()
}

fn float<'a>(batch: &'a RecordBatch, name: &str) -> &'a Float64Array {
    batch
        .column_by_name(name)
        .unwrap()
        .as_any()
        .downcast_ref()
        .unwrap()
}

fn verify_source(output: &zjudss::adapters::EngineDatasetOutput, tree: &Path, spec: &CaseSpec) {
    columns(output, SOURCE_COLUMNS);
    assert_eq!(output.metadata.row_count, 1);
    let batches = batches(output);
    let batch = &batches[0];
    for column in batch.columns() {
        assert_eq!(column.null_count(), 0);
    }
    assert_eq!(uint(batch, "strategy_index").value(0), 0);
    assert_eq!(string(batch, "strategy_id").value(0), "");
    assert_eq!(string(batch, "source_kind").value(0), "local");
    assert_eq!(
        string(batch, "source_locator").value(0),
        format!("sparrowzz/dss/{}", spec.strategy_dir)
    );
    let manifest = tree
        .join("sparrowzz/dss")
        .join(spec.strategy_dir)
        .join("manifest.json");
    assert_eq!(
        string(batch, "manifest_sha256").value(0),
        hex::encode(Sha256::digest(std::fs::read(&manifest).unwrap()))
    );
    let manifest = manifest.canonicalize().unwrap();
    assert_eq!(
        string(batch, "source_location_sha256").value(0),
        hex::encode(Sha256::digest(manifest.to_string_lossy().as_bytes()))
    );
    assert_eq!(
        string(batch, "bundle_schema").value(0),
        "psa.aoe.strategy.bundle"
    );
    assert_eq!(
        batch
            .column_by_name("policy_version")
            .unwrap()
            .as_any()
            .downcast_ref::<UInt32Array>()
            .unwrap()
            .value(0),
        1
    );
}

fn verify_audit(output: &zjudss::adapters::EngineDatasetOutput, spec: &CaseSpec, fault: bool) {
    columns(output, AUDIT_COLUMNS);
    if spec.id == "aoe_low_voltage_cap_qsts" {
        assert_eq!(
            output.metadata.row_count, 0,
            "NONE actions must not create command audits"
        );
        return;
    }
    let mut pending = Vec::new();
    let mut applied = Vec::new();
    let mut canceled = Vec::new();
    for batch in batches(output) {
        for row in 0..batch.num_rows() {
            assert_eq!(string(&batch, "strategy_id").value(row), "");
            assert_eq!(string(&batch, "alias").value(row), "sw_states");
            assert_eq!(uint(&batch, "aoe_id").value(row), 70001);
            let id = uint(&batch, "command_id").value(row);
            let state = string(&batch, "state").value(row);
            match state {
                "pending" => pending.push(id),
                "applied" => {
                    applied.push(id);
                    assert_eq!(float(&batch, "due_time_s").value(row), 60.0);
                    assert_eq!(float(&batch, "applied_time_s").value(row), 60.0);
                }
                "canceled" => {
                    canceled.push(id);
                    assert_eq!(string(&batch, "reason").value(row), "fault");
                    assert_eq!(
                        uint(&batch, "step_index").value(row),
                        1,
                        "fault cancellation is observed on the 60-second planned step"
                    );
                    assert!(
                        float(&batch, "due_time_s").is_null(row),
                        "cancellation audit carries the command identity rather than the pending deadline"
                    );
                    assert!(float(&batch, "applied_time_s").is_null(row));
                }
                other => panic!("unexpected switch command state {other}"),
            }
        }
    }
    // Delayed commands enter the current runtime audit as pending; requested is
    // an allowed state, but this fixture does not emit a separate requested row.
    assert_eq!(
        pending.len(),
        if fault { 1 } else { 2 },
        "pending at initial consultation and, absent fault, at the due-time consultation"
    );
    assert!(
        pending.iter().all(|id| *id == pending[0]),
        "all pending observations retain one command identity"
    );
    if fault {
        assert_eq!(
            canceled,
            vec![pending[0]],
            "fault cancels the same pending command exactly once"
        );
        assert!(applied.is_empty(), "canceled command cannot be applied");
    } else {
        assert_eq!(
            applied,
            vec![pending[0]],
            "same command applied exactly once"
        );
        assert!(canceled.is_empty());
    }
}

// Authority: upstream mems/.../qsts_output.rs::qsts_result_projection and
// QstsOutputAccumulator::push_frame, backed by psa/.../result_projection.rs.
// Ordinary electrical snapshots report the final execution position; strategy
// sidecars and the opt-in execution trace retain history. bus_phase is not a
// four-point voltage log, including when all four solves executed successfully.
fn final_loadbus_voltage(output: &zjudss::adapters::EngineRunOutput, spec: &CaseSpec) -> f64 {
    let qsts = dataset(&output.datasets, "qsts_voltage");
    assert_eq!(
        (qsts.metadata.row_count, qsts.metadata.columns.len()),
        spec.expected_final_qsts,
        "{} final qsts shape",
        spec.id
    );
    let final_time = *spec.expected_times.last().unwrap();
    let mut buses = std::collections::BTreeSet::new();
    for batch in batches(qsts) {
        for row in 0..batch.num_rows() {
            assert_eq!(
                float(&batch, "time").value(row),
                final_time,
                "every ordinary electrical row belongs to the final solve"
            );
            assert!(float(&batch, "v_mag").value(row).is_finite());
            assert!(
                buses.insert(string(&batch, "bus").value(row).to_string()),
                "one final row per single-phase bus"
            );
        }
    }
    let expected_buses = if spec.id == "aoe_low_voltage_cap_qsts" {
        vec!["loadbus", "sourcebus"]
    } else {
        vec!["loadbus", "sourcebus", "swbus"]
    };
    assert_eq!(buses.into_iter().collect::<Vec<_>>(), expected_buses);
    let loadbus = qsts_loadbus_voltage(qsts);
    assert_eq!(loadbus.len(), 1, "exactly one final loadbus observation");
    assert_eq!(loadbus[0].0, final_time);
    loadbus[0].1
}

fn verify_strategy_timeline(
    output: &zjudss::adapters::EngineDatasetOutput,
    spec: &CaseSpec,
    fault: bool,
) {
    let mut model_rows = vec![0usize; spec.expected_times.len()];
    for batch in batches(output) {
        for row in 0..batch.num_rows() {
            let index = usize::try_from(uint(&batch, "step_index").value(row)).unwrap();
            assert!(
                index < spec.expected_times.len(),
                "unknown strategy step {index}"
            );
            assert_eq!(
                float(&batch, "planned_time_s").value(row),
                spec.expected_times[index]
            );
            let control_time = float(&batch, "control_time_s").value(row);
            assert!(control_time.is_finite());
            if !fault {
                assert_eq!(control_time, spec.expected_times[index]);
            }
            assert_eq!(string(&batch, "strategy_id").value(row), "");
            if string(&batch, "row_kind").value(row) == "model" {
                model_rows[index] += 1;
                assert_eq!(string(&batch, "scan_status").value(row), "sampled");
            }
        }
    }
    if fault {
        // Upstream time_series/runner.rs cancels pending strategy commands when a
        // fault leaves no verifiable candidate, and resumes consultation only
        // after recovery. Native solve history remains complete in the trace.
        assert_eq!(
            model_rows,
            vec![1, 0, 0, 0],
            "only the 30-second prefault strategy consultation is valid"
        );
    } else {
        assert_eq!(
            model_rows,
            vec![1; spec.expected_times.len()],
            "strategy history keeps one model report at each of all four scheduled solves"
        );
    }
}

fn verify_final_state_and_strategy_history(
    output: &zjudss::adapters::EngineRunOutput,
    spec: &CaseSpec,
) {
    let voltage = final_loadbus_voltage(output, spec);
    assert!(
        (voltage - spec.expected_final_loadbus_voltage).abs() < 1e-6,
        "{} final loadbus voltage {} != {}",
        spec.id,
        voltage,
        spec.expected_final_loadbus_voltage
    );
    let summary = dataset(&output.datasets, "strategy_summary");
    columns(summary, &["scan_count", "skipped_count"]);
    assert_eq!(summary.metadata.row_count, spec.expected_summary.0);
    assert_eq!(
        summary_counts(summary),
        (spec.expected_summary.1, spec.expected_summary.2),
        "{} scan/skipped",
        spec.id
    );
    let step = dataset(&output.datasets, "strategy_step");
    columns(step, STEP_COLUMNS);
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
    assert_eq!(
        commands,
        u64::from(spec.id == "aoe_switch_control_qsts"),
        "exact requested command count"
    );
    verify_strategy_timeline(step, spec, false);
}

// The fault schema and on_time=40 boundary follow mems strategy_tests.rs. With the
// documented switch delay, the command requested at 30 is canceled at the
// first postfault scheduled step, before its due-time application at 60. The
// trace need not invent a separate event at the unsampled 40-second onset.
fn write_fault(path: &Path) {
    let mut terminals = ListBuilder::new(StringBuilder::new());
    terminals.values().append_value("1");
    terminals.append(true);
    let batch = RecordBatch::try_from_iter(vec![
        (
            "bus",
            Arc::new(StringViewArray::from(vec!["loadbus"])) as arrow_array::ArrayRef,
        ),
        ("terminal_map", Arc::new(terminals.finish())),
        ("kind", Arc::new(StringViewArray::from(vec!["slg"]))),
        ("zf", Arc::new(Float64Array::from(vec![0.0]))),
        ("on_time", Arc::new(Float64Array::from(vec![40.0]))),
    ])
    .unwrap();
    let mut writer =
        ArrowWriter::try_new(std::fs::File::create(path).unwrap(), batch.schema(), None).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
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
        let dss_strategy = dss.join(spec.strategy_dir);
        let validated =
            validate_aoe_bundle(&extracted_tree(&dss_strategy)).unwrap_or_else(|error| {
                panic!("release_aoe_bundle_invalid:{}:{}", spec.id, error.code())
            });
        assert_eq!(validated.policy_version, 1);
        assert_eq!(validated.schema_version, 1);
        assert_eq!(validated.models.len(), 1);
        // Keep the published streaming examples, then exercise the audit collection
        // path. Read-only STATIC/EVENT preserve the documented electrical outputs.
        let mut variants = vec![("TIME", false, false), ("TIME", true, false)];
        if spec.id == "aoe_low_voltage_cap_qsts" {
            variants.extend([("STATIC", true, false), ("EVENT", true, false)]);
        } else {
            variants.push(("TIME", true, true));
        }
        for (mode, audited, fault) in variants {
            let case_id = format!(
                "{}-{}-{}",
                spec.id,
                mode.to_ascii_lowercase(),
                if fault {
                    "fault-trace"
                } else if audited {
                    "audit"
                } else {
                    "published"
                }
            );
            let tree = temp.path().join(&case_id);
            let target_dss = tree.join("sparrowzz/dss");
            std::fs::create_dir_all(&target_dss).unwrap();
            copy_dir(&dss.join(spec.model_dir), &target_dss.join(spec.model_dir));
            copy_dir(&dss_strategy, &target_dss.join(spec.strategy_dir));
            let mut script = std::fs::read_to_string(dss.join(spec.script)).unwrap();
            assert!(script.contains("alias(\"TIME\", control_mode)"));
            script = script.replace(
                "alias(\"TIME\", control_mode)",
                &format!("alias(\"{mode}\", control_mode)"),
            );
            if audited {
                script = script.replace("bus_phase,strategy_summary,strategy_step", if fault {
                    "bus_phase,strategy_summary,strategy_step,strategy_audit,strategy_source,execution_trace"
                } else {
                    "bus_phase,strategy_summary,strategy_step,strategy_audit,strategy_source"
                });
                script = script.replace("[qsts_voltage, strategy_summary, strategy_step]", if fault {
                    "[qsts_voltage, strategy_summary, strategy_step, strategy_audit, strategy_source, execution_trace]"
                } else {
                    "[qsts_voltage, strategy_summary, strategy_step, strategy_audit, strategy_source]"
                });
            }
            let named_inputs = if fault {
                assert!(script.contains("spectrum, spectrum, spectrum, qsts_para, strategy"));
                script = script.replace(
                    "spectrum, spectrum, spectrum, qsts_para, strategy",
                    "spectrum, spectrum, aoe_fault, qsts_para, strategy",
                );
                write_fault(&tree.join("aoe_fault.parquet"));
                vec![NamedInput {
                    alias: "aoe_fault".into(),
                    relative_path: PathBuf::from("aoe_fault.parquet"),
                }]
            } else {
                Vec::new()
            };
            std::fs::write(target_dss.join(spec.script), &script).unwrap();
            let result_dir = temp.path().join(format!("results-{case_id}"));
            std::fs::create_dir_all(&result_dir).unwrap();
            let output = engine
                .run_dataframe(RunSpec {
                    mode: RunMode::Dataframe,
                    input_tree: tree.clone(),
                    script_path: PathBuf::from(format!("sparrowzz/dss/{}", spec.script)),
                    named_inputs,
                    result_dir,
                })
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "release_aoe_engine_failed:{case_id}:{}; diagnostics={:?}",
                        error.code, error.diagnostics
                    )
                });
            assert_eq!(
                output.datasets.len(),
                if fault {
                    6
                } else if audited {
                    5
                } else {
                    3
                },
                "{case_id} exact selected outputs"
            );
            if !fault {
                verify_final_state_and_strategy_history(&output, spec);
            }
            if audited {
                verify_source(dataset(&output.datasets, "strategy_source"), &tree, spec);
                verify_audit(dataset(&output.datasets, "strategy_audit"), spec, fault);
            }
            if fault {
                let trace = dataset(&output.datasets, "execution_trace");
                assert!(
                    trace.metadata.row_count > 0,
                    "fault + strategy must record native execution trace"
                );
                assert!(
                    trace
                        .metadata
                        .columns
                        .iter()
                        .any(|column| column.name == "event_time_s")
                );
                let mut completed_steps = std::collections::BTreeSet::new();
                let mut previous_sequence = None;
                for batch in batches(trace) {
                    for row in 0..batch.num_rows() {
                        let index = usize::try_from(uint(&batch, "step_index").value(row)).unwrap();
                        assert!(index < spec.expected_times.len());
                        assert_eq!(
                            float(&batch, "planned_time_s").value(row),
                            spec.expected_times[index]
                        );
                        let time = float(&batch, "event_time_s").value(row);
                        assert!(time.is_finite() && (0.0..=120.0).contains(&time));
                        let sequence = uint(&batch, "sequence").value(row);
                        assert!(previous_sequence.is_none_or(|previous| sequence > previous));
                        previous_sequence = Some(sequence);
                        if string(&batch, "action").value(row) == "solve"
                            && string(&batch, "lifecycle").value(row) == "solve_completed"
                        {
                            completed_steps.insert(index);
                        }
                    }
                }
                assert_eq!(
                    completed_steps,
                    (0..spec.expected_times.len()).collect(),
                    "trace retains completed solves across all four steps"
                );
                verify_strategy_timeline(dataset(&output.datasets, "strategy_step"), spec, true);
                assert_eq!(
                    summary_counts(dataset(&output.datasets, "strategy_summary")),
                    (1, 0),
                    "fault suppresses further strategy consultations"
                );
                assert_eq!(
                    step_kinds(dataset(&output.datasets, "strategy_step")),
                    ((1, 2, 1), true, 1),
                    "prefault report keeps its model, two events and one requested action"
                );
                let voltage = final_loadbus_voltage(&output, spec);
                assert!(
                    voltage.abs() < 1e-5,
                    "solid loadbus fault leaves less than 10 microvolts at the final step: {voltage}"
                );
            }
            for dataset in &output.datasets {
                assert!(
                    ParquetInspector::metadata(&dataset.path).unwrap().snappy,
                    "{} must stay Snappy Parquet",
                    dataset.name
                );
            }
            reports.push(AoeCaseReport {
                case_id,
                strategy_bundle_sha256: sha256_tree(&dss_strategy),
                script_sha256: hex::encode(Sha256::digest(script.as_bytes())),
                control_mode: mode.into(),
                fault_and_trace: fault,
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
        }
    }
    let report = AoeReleaseReport {
        schema_version: 2,
        binary_sha256: config.binary_sha256,
        engine_contract: ENGINE_CONTRACT_VERSION.into(),
        aoe_docs_sha256: aoe_docs_sha256(&sparrowzz),
        dataframe_catalog_sha256: hex::encode(Sha256::digest(
            std::fs::read(dss.join("docs/catalog/dataframes.json")).unwrap(),
        )),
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
