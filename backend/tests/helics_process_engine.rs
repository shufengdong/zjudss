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
    let named_dir = input_tree.join("inputs");
    std::fs::create_dir_all(&named_dir).unwrap();
    let named = projected.manifest["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let file = entry["file"].as_str().unwrap();
            let dataset = projected
                .datasets
                .iter()
                .find(|dataset| dataset.path.file_name() == Path::new(file).file_name())
                .unwrap();
            std::fs::copy(&dataset.path, named_dir.join(file)).unwrap();
            CosimNamedInput {
                name: entry["name"].as_str().unwrap().into(),
                relative_path: PathBuf::from("inputs").join(file),
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(named.len(), projected.datasets.len());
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
    assert_eq!(run.datasets.len(), 5);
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
    for dataset in &run.datasets {
        if dataset.name != "event" {
            assert!(dataset.metadata.row_count > 0);
        }
    }
    let bus = run
        .datasets
        .iter()
        .find(|dataset| dataset.name == "bus_voltage")
        .unwrap();
    assert_eq!(
        bus.metadata
            .columns
            .iter()
            .find(|column| column.name == "v_re_v")
            .unwrap()
            .unit
            .as_deref(),
        Some("V")
    );
    assert!(
        run.result_manifest["datasets"]
            .as_array()
            .is_some_and(|items| items.len() == 5)
    );
}
