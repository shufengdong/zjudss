#![cfg(feature = "release-test")]
//! Z7：当前 sparrowzz 发布资源 + 真实发行二进制的全案例旅程。
//!
//! 发现全部已发布 QSTS 案例，逐例执行 project→命名输入 validate→run→
//! 5 类 Parquet 结果、联邦接受时步与角色终态、模型/执行身份和 replay。

use std::fs;
use std::path::{Path, PathBuf};

use zjudss::adapters::helics::{
    CosimEngine, CosimNamedInput, CosimProjectSpec, CosimRunSpec, CosimValidateSpec,
    HelicsProcessEngine,
};
use zjudss::engine_resources::HelicsResourceSnapshot;

fn required_path(name: &str) -> PathBuf {
    let value = std::env::var_os(name).unwrap_or_else(|| panic!("release_helics_missing:{name}"));
    PathBuf::from(value).canonicalize().unwrap()
}

fn copy_tree(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let destination = target.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &destination);
        } else {
            fs::copy(entry.path(), &destination).unwrap();
        }
    }
}

#[tokio::test]
async fn published_cases_project_validate_run_and_replay() {
    let binary = required_path("PSA_HELICS_BIN");
    let sparrowzz = required_path("SPARROWZZ_DIR");
    let engine = HelicsProcessEngine::from_bin(binary, &sparrowzz).expect("HELICS 预检");
    let snapshot =
        HelicsResourceSnapshot::load(&sparrowzz, engine.capabilities()).expect("资源快照");
    assert!(snapshot.cases.len() >= 2);
    for case in &snapshot.cases {
        if case.study != "qsts" {
            continue;
        }
        let root = std::env::temp_dir().join(format!(
            "zjudss-release-case-{}-{}-{}",
            case.case_id,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let input = root.join("input");
        copy_tree(&case.root, &input.join("case"));
        let projected = engine
            .project(CosimProjectSpec {
                input_tree: input.clone(),
                case_relative: PathBuf::from("case"),
                result_dir: root.join("projected"),
                report_dir: root.join("project-report"),
            })
            .await
            .unwrap_or_else(|error| panic!("{} project 失败: {error}", case.case_id));
        assert!(!projected.datasets.is_empty());
        let inputs_dir = input.join("inputs");
        fs::create_dir_all(&inputs_dir).unwrap();
        let entries: Vec<serde_json::Value> = projected.manifest["inputs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut named = Vec::new();
        for entry in entries {
            let name = entry["name"].as_str().unwrap().to_string();
            let file = entry["file"].as_str().unwrap().to_string();
            let source = projected
                .datasets
                .iter()
                .find(|dataset| {
                    dataset
                        .path
                        .file_name()
                        .is_some_and(|value| value == file.as_str())
                })
                .unwrap_or_else(|| panic!("{} 缺少投影文件 {file}", case.case_id));
            let target = inputs_dir.join(&file);
            fs::copy(&source.path, &target).unwrap();
            named.push(CosimNamedInput {
                name,
                relative_path: PathBuf::from("inputs").join(file),
            });
        }
        engine
            .validate(CosimValidateSpec {
                input_tree: input.clone(),
                case_relative: PathBuf::from("case"),
                named_inputs: named.clone(),
            })
            .await
            .unwrap_or_else(|error| panic!("{} validate 失败: {error}", case.case_id));
        let result_dir = root.join("result");
        let report_dir = root.join("report");
        let run = engine
            .run(CosimRunSpec {
                input_tree: input.clone(),
                case_relative: PathBuf::from("case"),
                named_inputs: named,
                result_dir: result_dir.clone(),
                report_dir: report_dir.clone(),
            })
            .await
            .unwrap_or_else(|error| panic!("{} run 失败: {error}", case.case_id));
        let names: Vec<_> = run
            .datasets
            .iter()
            .map(|dataset| dataset.name.as_str())
            .collect();
        for expected in [
            "bus_voltage",
            "pcc_exchange",
            "coupling_status",
            "event",
            "summary",
        ] {
            assert!(
                names.contains(&expected),
                "{} 缺少 {expected}",
                case.case_id
            );
        }
        // Current production QSTS runs publish accepted-state evidence. The
        // independent monolithic reference comparison is an upstream development test.
        let read_report = |relative: &str| -> serde_json::Value {
            serde_json::from_slice(&fs::read(report_dir.join(relative)).unwrap()).unwrap()
        };
        let tick_count = case
            .tick_count
            .expect("QSTS template must declare tick count");
        let run_report = read_report("run-report.json");
        assert_eq!(run_report["case_id"], case.case_id);
        assert_eq!(run_report["last_accepted_tick"], tick_count - 1);
        let roles = run_report["roles"].as_array().unwrap();
        assert_eq!(roles.len(), case.networks.len() + 2);
        for role in roles {
            assert_eq!(role["success"], true, "{role}");
            assert_eq!(role["exit_code"], 0, "{role}");
            assert_eq!(role["last_accepted_tick"], tick_count - 1, "{role}");
        }
        let accepted = read_report("replay.json");
        assert_eq!(
            accepted["accepted_ticks"],
            serde_json::json!((0..tick_count).collect::<Vec<_>>())
        );
        let manifest = read_report("manifest.json");
        let evidence = read_report("report/evidence.json");
        assert_eq!(evidence["schema_version"], 2);
        assert_eq!(manifest["tick_count"], tick_count);
        for field in ["model_hash", "execution_hash"] {
            let hash = evidence[field].as_str().expect("QSTS evidence identity");
            assert!(hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert_eq!(evidence[field], manifest[field]);
        }
        assert_eq!(evidence["source_lock"], manifest["source_lock"]);
        let coupling = run
            .datasets
            .iter()
            .find(|dataset| dataset.name == "coupling_status")
            .unwrap();
        assert_eq!(coupling.metadata.row_count, u64::from(tick_count));
        let replay = engine.replay(&report_dir).await.expect("replay");
        assert_eq!(
            replay["matched"],
            serde_json::json!(true),
            "{}",
            case.case_id
        );
        let result_manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(report_dir.join("result-manifest.json")).unwrap())
                .unwrap();
        assert_eq!(
            result_manifest["datasets"].as_array().map(Vec::len),
            Some(5)
        );
        let _ = fs::remove_dir_all(root);
    }
}
