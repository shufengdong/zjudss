//! `psa-helics-federate` 的独立进程适配器。
//!
//! 每次 project/validate/run 都通过受控参数启动同一个发行二进制；result-dir 只
//! 接受 Snappy Parquet，report-dir 保存运行清单与诊断。进程组由共享 control
//! 边界回收，取消或 future drop 会终止 broker 与全部角色。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::process::Command;

use super::contract::{HelicsCapabilities, binary_sha256, ensure_binary, functional_probe};
use crate::adapters::process::control::{ProcessOutcome, run_command};
use crate::adapters::process::{OutputLimits, validate_outputs};
use crate::adapters::{
    AdapterError, CapturedStream, EngineDatasetOutput, ErrorCategory, InspectOutcome,
};

/// `PSA_HELICS_BIN` 配置与已通过预检的能力。
#[derive(Debug, Clone)]
pub struct HelicsEngineConfig {
    pub bin: PathBuf,
    pub binary_sha256: String,
    pub capabilities: HelicsCapabilities,
    pub process_output_max_bytes: usize,
    pub output_limits: OutputLimits,
}

/// 通过真实发行二进制执行的联合仿真引擎。
#[derive(Clone)]
pub struct HelicsProcessEngine {
    config: HelicsEngineConfig,
}

impl HelicsProcessEngine {
    pub fn new(config: HelicsEngineConfig) -> Self {
        Self { config }
    }

    /// 读取 `PSA_HELICS_BIN`；未配置时返回 `None`，不改变 tensoreval 行为。
    pub fn from_env() -> Result<Option<Self>, AdapterError> {
        let Some(bin) = std::env::var_os("PSA_HELICS_BIN").map(PathBuf::from) else {
            return Ok(None);
        };
        let sparrowzz = std::env::var_os("SPARROWZZ_DIR")
            .map(PathBuf::from)
            .ok_or_else(|| {
                AdapterError::new(
                    "helics_resource_missing",
                    ErrorCategory::Internal,
                    "配置 PSA_HELICS_BIN 时必须同时配置 SPARROWZZ_DIR",
                )
            })?;
        Self::from_bin(bin, &sparrowzz).map(Some)
    }

    /// 用服务端配置的二进制与当前 sparrowzz 资源做启动预检。
    pub fn from_bin(bin: PathBuf, sparrowzz_dir: &Path) -> Result<Self, AdapterError> {
        let capabilities = functional_probe(&bin, sparrowzz_dir)?;
        let sha256 = binary_sha256(&bin)?;
        Ok(Self::new(HelicsEngineConfig {
            bin,
            binary_sha256: sha256,
            capabilities,
            process_output_max_bytes: 1024 * 1024,
            output_limits: OutputLimits::default(),
        }))
    }

    pub fn capabilities(&self) -> &HelicsCapabilities {
        &self.config.capabilities
    }

    pub fn binary_sha256(&self) -> &str {
        &self.config.binary_sha256
    }
}

/// 一个命名输入；名称来自 psa-helics 投影目录，允许点号。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CosimNamedInput {
    pub name: String,
    pub relative_path: PathBuf,
}

impl CosimNamedInput {
    fn validate(&self, input_tree: &Path) -> Result<(), AdapterError> {
        if !valid_name(&self.name) {
            return Err(AdapterError::new(
                "helics_input_name_invalid",
                ErrorCategory::Model,
                format!("非法命名输入：{}", self.name),
            ));
        }
        crate::adapters::validate_tree_file(input_tree, &self.relative_path)?;
        if self
            .relative_path
            .extension()
            .and_then(|value| value.to_str())
            != Some("parquet")
        {
            return Err(AdapterError::new(
                "helics_input_format_invalid",
                ErrorCategory::Model,
                "命名输入必须是 Parquet",
            ));
        }
        Ok(())
    }
}

/// 案例投影规格。
#[derive(Debug, Clone)]
pub struct CosimProjectSpec {
    pub input_tree: PathBuf,
    pub case_relative: PathBuf,
    pub result_dir: PathBuf,
    pub report_dir: PathBuf,
}

/// 命名输入校验规格。
#[derive(Debug, Clone)]
pub struct CosimValidateSpec {
    pub input_tree: PathBuf,
    pub case_relative: PathBuf,
    pub named_inputs: Vec<CosimNamedInput>,
}

/// 联合仿真运行规格。
#[derive(Debug, Clone)]
pub struct CosimRunSpec {
    pub input_tree: PathBuf,
    pub case_relative: PathBuf,
    pub named_inputs: Vec<CosimNamedInput>,
    pub result_dir: PathBuf,
    pub report_dir: PathBuf,
}

impl CosimProjectSpec {
    fn validate(&self) -> Result<PathBuf, AdapterError> {
        validate_tree(&self.input_tree, &self.case_relative)?;
        validate_output_dir(&self.result_dir)?;
        validate_output_dir(&self.report_dir)?;
        ensure_distinct(&self.result_dir, &self.report_dir)?;
        Ok(self.input_tree.join(&self.case_relative))
    }
}

impl CosimValidateSpec {
    fn validate(&self) -> Result<PathBuf, AdapterError> {
        validate_tree(&self.input_tree, &self.case_relative)?;
        for input in &self.named_inputs {
            input.validate(&self.input_tree)?;
        }
        ensure_unique_inputs(&self.named_inputs)?;
        Ok(self.input_tree.join(&self.case_relative))
    }
}

impl CosimRunSpec {
    fn validate(&self) -> Result<PathBuf, AdapterError> {
        validate_tree(&self.input_tree, &self.case_relative)?;
        for input in &self.named_inputs {
            input.validate(&self.input_tree)?;
        }
        ensure_unique_inputs(&self.named_inputs)?;
        validate_output_dir(&self.result_dir)?;
        validate_output_dir(&self.report_dir)?;
        ensure_distinct(&self.result_dir, &self.report_dir)?;
        Ok(self.input_tree.join(&self.case_relative))
    }
}

/// 投影结果。
#[derive(Debug, Clone)]
pub struct CosimProjected {
    pub datasets: Vec<EngineDatasetOutput>,
    pub manifest: serde_json::Value,
}

/// 运行结果。
#[derive(Debug, Clone)]
pub struct CosimRunOutput {
    pub exit_code: i32,
    pub stdout: CapturedStream,
    pub stderr: CapturedStream,
    pub datasets: Vec<EngineDatasetOutput>,
    pub result_manifest: serde_json::Value,
}

#[async_trait]
/// 应用层调用 HELICS 联合仿真的唯一抽象边界。
pub trait CosimEngine: Send + Sync {
    fn capabilities(&self) -> &HelicsCapabilities;
    fn binary_sha256(&self) -> &str;
    async fn project(&self, spec: CosimProjectSpec) -> Result<CosimProjected, AdapterError>;
    async fn validate(&self, spec: CosimValidateSpec) -> Result<InspectOutcome, AdapterError>;
    async fn run(&self, spec: CosimRunSpec) -> Result<CosimRunOutput, AdapterError>;
}

#[async_trait]
impl CosimEngine for HelicsProcessEngine {
    fn capabilities(&self) -> &HelicsCapabilities {
        &self.config.capabilities
    }

    fn binary_sha256(&self) -> &str {
        &self.config.binary_sha256
    }

    async fn project(&self, spec: CosimProjectSpec) -> Result<CosimProjected, AdapterError> {
        let case = spec.validate()?;
        ensure_binary(&self.config.bin)?;
        reset_dir(&spec.result_dir)?;
        reset_dir(&spec.report_dir)?;
        let mut command = Command::new(&self.config.bin);
        command
            .args(["cosim", "project", "--case"])
            .arg(&case)
            .arg("--result-dir")
            .arg(&spec.result_dir)
            .arg("--report-dir")
            .arg(&spec.report_dir)
            .args(["--output-format", "parquet"]);
        let outcome = run_command(
            &mut command,
            self.config.process_output_max_bytes,
            Some((&spec.result_dir, self.config.output_limits)),
        )
        .await?;
        if !outcome.status.success() {
            let _ = std::fs::remove_dir_all(&spec.result_dir);
            return Err(exit_error(&outcome));
        }
        let validated = validate_outputs(&spec.result_dir, self.config.output_limits)?;
        let manifest_path = spec.report_dir.join("project-manifest.json");
        let manifest = read_manifest(&manifest_path)?;
        verify_manifest(
            &manifest,
            "inputs",
            &validated.datasets,
            &spec.result_dir,
            true,
        )?;
        Ok(CosimProjected {
            datasets: validated.datasets,
            manifest,
        })
    }

    async fn validate(&self, spec: CosimValidateSpec) -> Result<InspectOutcome, AdapterError> {
        let case = spec.validate()?;
        ensure_binary(&self.config.bin)?;
        let mut command = Command::new(&self.config.bin);
        command.args(["cosim", "validate", "--case"]).arg(&case);
        for input in &spec.named_inputs {
            command.arg("--input").arg(format!(
                "{}={}",
                input.name,
                spec.input_tree.join(&input.relative_path).display()
            ));
        }
        let outcome = run_command(&mut command, self.config.process_output_max_bytes, None).await?;
        if !outcome.status.success() {
            return Err(exit_error(&outcome));
        }
        Ok(InspectOutcome {
            ok: true,
            summary: String::from_utf8_lossy(&outcome.stdout.retained)
                .trim()
                .to_string(),
            diagnostics: None,
        })
    }

    async fn run(&self, spec: CosimRunSpec) -> Result<CosimRunOutput, AdapterError> {
        let case = spec.validate()?;
        ensure_binary(&self.config.bin)?;
        reset_dir(&spec.result_dir)?;
        reset_dir(&spec.report_dir)?;
        let mut command = Command::new(&self.config.bin);
        command
            .args(["cosim", "run", "--case"])
            .arg(&case)
            .arg("--result-dir")
            .arg(&spec.result_dir)
            .arg("--report-dir")
            .arg(&spec.report_dir)
            .args(["--output-format", "parquet"]);
        for input in &spec.named_inputs {
            command.arg("--input").arg(format!(
                "{}={}",
                input.name,
                spec.input_tree.join(&input.relative_path).display()
            ));
        }
        let outcome = run_command(
            &mut command,
            self.config.process_output_max_bytes,
            Some((&spec.result_dir, self.config.output_limits)),
        )
        .await?;
        if !outcome.status.success() {
            let _ = std::fs::remove_dir_all(&spec.result_dir);
            return Err(exit_error(&outcome));
        }
        let validated = validate_outputs(&spec.result_dir, self.config.output_limits)?;
        let manifest_path = spec.report_dir.join("result-manifest.json");
        let manifest = read_manifest(&manifest_path)?;
        verify_manifest(
            &manifest,
            "datasets",
            &validated.datasets,
            &spec.result_dir,
            false,
        )?;
        Ok(CosimRunOutput {
            exit_code: outcome.status.code().unwrap_or_default(),
            stdout: outcome.stdout,
            stderr: outcome.stderr,
            datasets: validated.datasets,
            result_manifest: manifest,
        })
    }
}

fn validate_tree(input_tree: &Path, case_relative: &Path) -> Result<(), AdapterError> {
    let manifest = case_relative.join("manifest.json");
    crate::adapters::validate_tree_file(input_tree, &manifest)
}

fn validate_output_dir(path: &Path) -> Result<(), AdapterError> {
    if !path.is_absolute() {
        return Err(AdapterError::new(
            "helics_output_dir_invalid",
            ErrorCategory::Io,
            format!("输出目录必须是绝对路径：{}", path.display()),
        ));
    }
    if let Ok(metadata) = std::fs::symlink_metadata(path)
        && (metadata.file_type().is_symlink() || !metadata.is_dir())
    {
        return Err(AdapterError::new(
            "helics_output_dir_invalid",
            ErrorCategory::Io,
            format!("输出目录必须是普通目录：{}", path.display()),
        ));
    }
    Ok(())
}

fn ensure_distinct(result_dir: &Path, report_dir: &Path) -> Result<(), AdapterError> {
    if result_dir == report_dir
        || result_dir.starts_with(report_dir)
        || report_dir.starts_with(result_dir)
    {
        return Err(AdapterError::new(
            "helics_output_dir_invalid",
            ErrorCategory::Io,
            "result-dir 与 report-dir 必须分离",
        ));
    }
    Ok(())
}

fn ensure_unique_inputs(inputs: &[CosimNamedInput]) -> Result<(), AdapterError> {
    let mut names = BTreeSet::new();
    for input in inputs {
        if !names.insert(input.name.as_str()) {
            return Err(AdapterError::new(
                "helics_input_duplicate",
                ErrorCategory::Model,
                format!("命名输入重复：{}", input.name),
            ));
        }
    }
    Ok(())
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|value| value.is_ascii_alphabetic() || value == '_')
        && chars.all(|value| value.is_ascii_alphanumeric() || value == '_' || value == '.')
}

fn reset_dir(path: &Path) -> Result<(), AdapterError> {
    if path.exists() {
        std::fs::remove_dir_all(path).map_err(|error| {
            AdapterError::new(
                "helics_output_dir_invalid",
                ErrorCategory::Io,
                format!("清理 {} 失败：{error}", path.display()),
            )
        })?;
    }
    std::fs::create_dir_all(path).map_err(|error| {
        AdapterError::new(
            "helics_output_dir_invalid",
            ErrorCategory::Io,
            format!("创建 {} 失败：{error}", path.display()),
        )
    })
}

fn read_manifest(path: &Path) -> Result<serde_json::Value, AdapterError> {
    let bytes = std::fs::read(path).map_err(|error| {
        AdapterError::new(
            "helics_result_manifest_missing",
            ErrorCategory::Internal,
            format!("读取 {} 失败：{error}", path.display()),
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        AdapterError::new(
            "helics_result_manifest_invalid",
            ErrorCategory::Internal,
            format!("解析 {} 失败：{error}", path.display()),
        )
    })
}

#[derive(Deserialize)]
struct ManifestEntry {
    file: String,
    rows: u64,
    #[serde(default)]
    byte_size: Option<u64>,
    sha256: String,
}

fn verify_manifest(
    manifest: &serde_json::Value,
    key: &str,
    datasets: &[EngineDatasetOutput],
    result_dir: &Path,
    project: bool,
) -> Result<(), AdapterError> {
    let entries: Vec<ManifestEntry> = serde_json::from_value(
        manifest
            .get(key)
            .cloned()
            .ok_or_else(|| manifest_error(format!("清单缺少 {key}")))?,
    )
    .map_err(|error| manifest_error(format!("清单 {key} 解析失败：{error}")))?;
    let mut expected = BTreeMap::new();
    for entry in entries {
        let name = Path::new(&entry.file)
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| manifest_error("清单文件名非法"))?
            .to_string();
        if expected.insert(name.clone(), entry).is_some() {
            return Err(manifest_error(format!("清单结果重复：{name}")));
        }
    }
    let actual: BTreeMap<String, &EngineDatasetOutput> = datasets
        .iter()
        .map(|dataset| (dataset.name.clone(), dataset))
        .collect();
    if expected.keys().collect::<BTreeSet<_>>() != actual.keys().collect::<BTreeSet<_>>() {
        return Err(manifest_error(format!(
            "清单结果集合与 result-dir 不一致：{:?} vs {:?}",
            expected.keys().collect::<Vec<_>>(),
            actual.keys().collect::<Vec<_>>()
        )));
    }
    for (name, entry) in expected {
        let dataset = actual.get(&name).expect("已校验集合一致");
        if entry.rows != dataset.metadata.row_count {
            return Err(manifest_error(format!(
                "{name} 行数 {} 与 Parquet {} 不一致",
                entry.rows, dataset.metadata.row_count
            )));
        }
        if let Some(bytes) = entry.byte_size
            && bytes != dataset.metadata.size_bytes
        {
            return Err(manifest_error(format!(
                "{name} 字节数 {bytes} 与 Parquet {} 不一致",
                dataset.metadata.size_bytes
            )));
        }
        let path = result_dir.join(&entry.file);
        let bytes = std::fs::read(&path).map_err(|error| {
            AdapterError::new(
                "helics_result_missing",
                ErrorCategory::Io,
                format!("读取 {} 失败：{error}", path.display()),
            )
        })?;
        let hash = hex::encode(Sha256::digest(&bytes));
        if hash != entry.sha256 {
            return Err(manifest_error(format!("{name} 哈希与清单不一致")));
        }
    }
    if project && datasets.is_empty() {
        return Err(manifest_error("投影没有产生任何 dataset"));
    }
    Ok(())
}

fn manifest_error(message: impl Into<String>) -> AdapterError {
    AdapterError::new(
        "helics_result_manifest_invalid",
        ErrorCategory::Internal,
        message,
    )
}

fn exit_error(output: &ProcessOutcome) -> AdapterError {
    let stderr = String::from_utf8_lossy(&output.stderr.retained);
    let stdout = String::from_utf8_lossy(&output.stdout.retained);
    let raw = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    let code = if raw.contains("qsts_coupling_nonconverged")
        || raw.to_ascii_lowercase().contains("converge")
    {
        "helics_solver_error"
    } else if raw.contains("case_input_invalid") || raw.contains("case_config_invalid") {
        "helics_input_error"
    } else {
        "helics_engine_error"
    };
    let category = if code == "helics_solver_error" {
        ErrorCategory::Solver
    } else if code == "helics_input_error" {
        ErrorCategory::Model
    } else {
        ErrorCategory::Internal
    };
    AdapterError::new(code, category, bounded(raw))
}

fn bounded(value: &str) -> String {
    const LIMIT: usize = 16_384;
    let mut characters = value.chars();
    let mut text = characters.by_ref().take(LIMIT).collect::<String>();
    if characters.next().is_some() {
        text.push('…');
    }
    if text.trim().is_empty() {
        "psa-helics-federate 执行失败".to_string()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;
    use std::time::Duration;

    use arrow_array::{Int64Array, RecordBatch};
    use arrow_schema::{DataType, Field, Schema};
    use parquet::arrow::ArrowWriter;
    use parquet::basic::Compression;
    use parquet::file::properties::WriterProperties;
    use sha2::{Digest, Sha256};

    use super::*;

    fn capabilities() -> HelicsCapabilities {
        HelicsCapabilities {
            engine_kind: "psa_helics".into(),
            engine_contract: "psa-helics-parquet-v1".into(),
            case_schema: super::super::contract::CaseSchema {
                id: "psa-helics.case".into(),
                version: 1,
            },
            helics_version: Some("3.7.1".into()),
            roles: vec![
                "psa_qsts_solver".into(),
                "coordinator".into(),
                "recorder".into(),
            ],
            capabilities: vec!["qsts".into(), "native_helics".into(), "parquet".into()],
            platforms: vec![format!(
                "{}-{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            )],
            output_formats: vec!["parquet".into()],
        }
    }

    fn fixture_parquet(path: &Path) {
        let schema = Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::Int64,
            false,
        )]));
        let batch = RecordBatch::try_new(schema.clone(), vec![Arc::new(Int64Array::from(vec![7]))])
            .unwrap();
        let mut writer = ArrowWriter::try_new(
            std::fs::File::create(path).unwrap(),
            schema,
            Some(
                WriterProperties::builder()
                    .set_compression(Compression::SNAPPY)
                    .build(),
            ),
        )
        .unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
    }

    fn fake_engine(script: &str, fixture: &Path) -> (TempRoot, HelicsProcessEngine) {
        let root = TempRoot::new();
        let script_path = root.path().join("fake-helics.sh");
        std::fs::write(&script_path, script).unwrap();
        let mut permissions = std::fs::metadata(&script_path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&script_path, permissions).unwrap();
        let engine = HelicsProcessEngine::new(HelicsEngineConfig {
            bin: script_path,
            binary_sha256: "0".repeat(64),
            capabilities: capabilities(),
            process_output_max_bytes: 64 * 1024,
            output_limits: OutputLimits::default(),
        });
        let _ = fixture;
        (root, engine)
    }

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "zjudss-helics-adapter-{}-{}",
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

        fn case_tree(&self) -> (PathBuf, PathBuf) {
            let tree = self.0.join("input");
            let case = tree.join("case");
            std::fs::create_dir_all(&case).unwrap();
            std::fs::write(case.join("manifest.json"), "{}").unwrap();
            (tree, PathBuf::from("case"))
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn manifest_script(fixture: &Path, key: &str, sha_mismatch: bool) -> String {
        let sha = hex::encode(Sha256::digest(std::fs::read(fixture).unwrap()));
        let sha = if sha_mismatch { "0".repeat(64) } else { sha };
        format!(
            r#"#!/bin/sh
RESULT=""; REPORT=""; CMD=""
while [ $# -gt 0 ]; do
  case "$1" in
    project|run|validate) CMD="$1"; shift ;;
    --result-dir) RESULT="$2"; shift 2 ;;
    --report-dir) REPORT="$2"; shift 2 ;;
    *) shift ;;
  esac
done
if [ "$CMD" = "validate" ]; then echo validated; exit 0; fi
mkdir -p "$RESULT" "$REPORT"
cp "{fixture}" "$RESULT/a.parquet"
printf '%s' '{{"{key}":[{{"file":"a.parquet","rows":1,"byte_size":{bytes},"sha256":"{sha}"}}]}}' > "$REPORT/{manifest}"
"#,
            fixture = fixture.display(),
            key = key,
            bytes = std::fs::metadata(fixture).unwrap().len(),
            sha = sha,
            manifest = if key == "inputs" {
                "project-manifest.json"
            } else {
                "result-manifest.json"
            },
        )
    }

    #[tokio::test]
    async fn project_and_validate_use_bounded_staging() {
        let root = TempRoot::new();
        let fixture = root.path().join("fixture.parquet");
        fixture_parquet(&fixture);
        let (_fake_root, engine) =
            fake_engine(&manifest_script(&fixture, "inputs", false), &fixture);
        let (tree, case) = root.case_tree();
        let projected = engine
            .project(CosimProjectSpec {
                input_tree: tree.clone(),
                case_relative: case.clone(),
                result_dir: root.path().join("projected"),
                report_dir: root.path().join("project-report"),
            })
            .await
            .expect("project");
        assert_eq!(projected.datasets.len(), 1);
        let inspected = engine
            .validate(CosimValidateSpec {
                input_tree: tree,
                case_relative: case,
                named_inputs: vec![],
            })
            .await
            .expect("validate");
        assert!(inspected.ok);
    }

    #[tokio::test]
    async fn manifest_hash_mismatch_rejects_results() {
        let root = TempRoot::new();
        let fixture = root.path().join("fixture.parquet");
        fixture_parquet(&fixture);
        let (_fake_root, engine) =
            fake_engine(&manifest_script(&fixture, "datasets", true), &fixture);
        let (tree, case) = root.case_tree();
        let error = engine
            .run(CosimRunSpec {
                input_tree: tree,
                case_relative: case,
                named_inputs: vec![],
                result_dir: root.path().join("result"),
                report_dir: root.path().join("report"),
            })
            .await
            .expect_err("哈希不匹配必须失败");
        assert_eq!(error.code, "helics_result_manifest_invalid");
    }

    #[tokio::test]
    async fn named_input_escape_is_rejected_before_spawn() {
        let root = TempRoot::new();
        let fixture = root.path().join("fixture.parquet");
        fixture_parquet(&fixture);
        let (_fake_root, engine) = fake_engine("#!/bin/sh\nexit 1\n", &fixture);
        let (tree, case) = root.case_tree();
        let outside = root.path().join("outside.parquet");
        fixture_parquet(&outside);
        let error = engine
            .validate(CosimValidateSpec {
                input_tree: tree,
                case_relative: case,
                named_inputs: vec![CosimNamedInput {
                    name: "mg1_load".into(),
                    relative_path: PathBuf::from("../outside.parquet"),
                }],
            })
            .await
            .expect_err("路径逃逸必须拒绝");
        assert_eq!(error.code, "input_path_invalid");
    }

    #[tokio::test]
    async fn cancelled_run_kills_process_group() {
        let root = TempRoot::new();
        let fixture = root.path().join("fixture.parquet");
        fixture_parquet(&fixture);
        let pid_file = root.path().join("pid");
        let script = format!("#!/bin/sh\necho $$ > '{}'\nsleep 60\n", pid_file.display());
        let (_fake_root, engine) = fake_engine(&script, &fixture);
        let (tree, case) = root.case_tree();
        let spec = CosimRunSpec {
            input_tree: tree,
            case_relative: case,
            named_inputs: vec![],
            result_dir: root.path().join("result"),
            report_dir: root.path().join("report"),
        };
        let future = engine.run(spec);
        let result = tokio::time::timeout(Duration::from_millis(300), future).await;
        assert!(result.is_err(), "future 应在超时后被丢弃");
        let pid = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse::<i32>()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let alive = nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok();
        assert!(!alive, "取消后进程组必须被回收");
    }
}
