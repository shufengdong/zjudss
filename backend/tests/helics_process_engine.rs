#![cfg(feature = "release-test")]
//! Z3：真实 `psa-helics-federate` 发行二进制的适配器回归。
//!
//! 需要 `PSA_HELICS_BIN` 与 `SPARROWZZ_DIR`；覆盖功能性 probe、project、
//! named-Parquet validate 和一次真实 one-MG 联合仿真。

use std::path::{Path, PathBuf};

use zjudss::adapters::helics::{
    CosimEngine, CosimNamedInput, CosimProjectSpec, CosimRunSpec, CosimValidateSpec,
    HelicsProcessEngine,
};

fn required_path(name: &str) -> PathBuf {
    let value = std::env::var_os(name).unwrap_or_else(|| panic!("release_helics_missing:{name}"));
    PathBuf::from(value)
        .canonicalize()
        .unwrap_or_else(|_| panic!("release_helics_path_invalid:{name}"))
}

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "zjudss-helics-release-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy_tree(source: &Path, target: &Path) {
    std::fs::create_dir_all(target).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let destination = target.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &destination);
        } else {
            std::fs::copy(entry.path(), &destination).unwrap();
        }
    }
}

#[tokio::test]
async fn real_engine_projects_validates_and_runs_one_microgrid() {
    let binary = required_path("PSA_HELICS_BIN");
    let sparrowzz = required_path("SPARROWZZ_DIR");
    let engine = HelicsProcessEngine::from_bin(binary, &sparrowzz).expect("HELICS 预检");
    assert_eq!(engine.capabilities().engine_kind, "psa_helics");
    assert_eq!(
        engine.capabilities().engine_contract,
        "psa-helics-parquet-v1"
    );
    assert_eq!(
        engine.capabilities().helics_version.as_deref(),
        Some("3.7.1")
    );

    let work = TempRoot::new("one-mg");
    let input_tree = work.path().join("input");
    let case_relative = PathBuf::from("case");
    let case_root = input_tree.join(&case_relative);
    copy_tree(
        &sparrowzz.join("dss/helics/ieee34_one_microgrid"),
        &case_root,
    );

    let projected = engine
        .project(CosimProjectSpec {
            input_tree: input_tree.clone(),
            case_relative: case_relative.clone(),
            result_dir: work.path().join("projected"),
            report_dir: work.path().join("project-report"),
        })
        .await
        .expect("project");
    assert!(!projected.datasets.is_empty());
    let first = &projected.datasets[0];
    let named_dir = input_tree.join("inputs");
    std::fs::create_dir_all(&named_dir).unwrap();
    let named_file = named_dir.join(format!("{}.parquet", first.name));
    std::fs::copy(&first.path, &named_file).unwrap();
    let named = vec![CosimNamedInput {
        name: first.name.clone(),
        relative_path: PathBuf::from(format!("inputs/{}.parquet", first.name)),
    }];
    engine
        .validate(CosimValidateSpec {
            input_tree: input_tree.clone(),
            case_relative: case_relative.clone(),
            named_inputs: named.clone(),
        })
        .await
        .expect("named input validate");

    let run = engine
        .run(CosimRunSpec {
            input_tree: input_tree.clone(),
            case_relative,
            named_inputs: named,
            result_dir: work.path().join("result"),
            report_dir: work.path().join("report"),
        })
        .await
        .expect("run");
    assert_eq!(run.exit_code, 0);
    assert_eq!(run.datasets.len(), 7);
    assert_eq!(run.result_manifest["last_accepted_tick"], 60);
    let names: Vec<_> = run
        .datasets
        .iter()
        .map(|dataset| dataset.name.as_str())
        .collect();
    for required in [
        "bus_voltage",
        "pcc_exchange",
        "coupling_status",
        "event",
        "summary",
    ] {
        assert!(names.contains(&required), "缺少结果 {required}: {names:?}");
    }
    assert!(
        run.result_manifest["datasets"]
            .as_array()
            .is_some_and(|items| items.len() == 7)
    );
}
