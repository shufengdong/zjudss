//! `tensoreval-helics` 的独立进程适配器。
//!
//! 每次 project/validate/run 都通过受控参数启动同一个发行二进制；result-dir 只
//! 接受 Snappy Parquet，report-dir 保存运行清单与诊断。进程组由共享 control
//! 边界回收，取消或 future drop 会终止 broker 与全部角色。

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;

use super::contract::{HelicsCapabilities, binary_sha256, ensure_binary, functional_probe};
use super::result_contract::ResultContract;
use crate::adapters::process::control::{ProcessOutcome, run_command, run_command_monitored};
use crate::adapters::process::monitor::{MonitoredDirectory, ScanPhase, scan_report_limits};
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
    pub report_limits: OutputLimits,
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
            report_limits: report_limits(),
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

/// 一个网络模型表目录；路径相对私有输入树。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CosimNetworkDir {
    pub id: String,
    pub relative_path: PathBuf,
}

/// 已确认的 PCC 母线及接口阻抗；由组合进程写入私有案例。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CosimPccBinding {
    pub pcc_id: String,
    pub from_federate: String,
    pub to_federate: String,
    pub distribution_bus: String,
    pub microgrid_bus: String,
    pub zb_r: f64,
    pub zb_x: f64,
}

/// 用各网络 owned 表组合新 QSTS 案例的规格。
#[derive(Debug, Clone)]
pub struct CosimComposeSpec {
    pub input_tree: PathBuf,
    pub template_case_relative: PathBuf,
    pub case_out_relative: PathBuf,
    pub report_relative: PathBuf,
    pub networks: Vec<CosimNetworkDir>,
    pub pccs: Vec<CosimPccBinding>,
    pub distribution_multiplier: Option<PathBuf>,
    pub microgrid_multiplier: Option<PathBuf>,
}

/// 组合后的案例身份。
#[derive(Debug, Clone)]
pub struct CosimComposed {
    pub case_relative: PathBuf,
    pub manifest: serde_json::Value,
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

impl CosimComposeSpec {
    fn validate(&self) -> Result<PathBuf, AdapterError> {
        validate_tree(&self.input_tree, &self.template_case_relative)?;
        let output = safe_relative(&self.input_tree, &self.case_out_relative, "case-out", false)?;
        let report = safe_relative(&self.input_tree, &self.report_relative, "report-dir", false)?;
        if output.starts_with(&report) || report.starts_with(&output) {
            return Err(AdapterError::new(
                "helics_output_dir_invalid",
                ErrorCategory::Io,
                "case-out 与 report-dir 必须分离",
            ));
        }
        if !self.networks.is_empty() {
            let mut ids = BTreeSet::new();
            for network in &self.networks {
                if !ids.insert(network.id.as_str()) {
                    return Err(AdapterError::new(
                        "helics_input_duplicate",
                        ErrorCategory::Model,
                        format!("网络重复：{}", network.id),
                    ));
                }
                safe_relative(&self.input_tree, &network.relative_path, "network", true)?;
            }
        }
        for path in [&self.distribution_multiplier, &self.microgrid_multiplier]
            .into_iter()
            .flatten()
        {
            crate::adapters::validate_tree_file(&self.input_tree, path)?;
        }
        Ok(self.input_tree.join(&self.template_case_relative))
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
    async fn compose(&self, spec: CosimComposeSpec) -> Result<CosimComposed, AdapterError>;
    async fn run(&self, spec: CosimRunSpec) -> Result<CosimRunOutput, AdapterError>;
    async fn replay(&self, report_dir: &Path) -> Result<serde_json::Value, AdapterError>;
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
        let mut cleanup = OutputDirsGuard::new(&spec.result_dir, &spec.report_dir);
        let outcome = run_command_monitored(
            &mut command,
            self.config.process_output_max_bytes,
            &[
                MonitoredDirectory::Results {
                    path: &spec.result_dir,
                    limits: self.config.output_limits,
                },
                MonitoredDirectory::Report {
                    path: &spec.report_dir,
                    limits: self.config.report_limits,
                },
            ],
        )
        .await?;
        if !outcome.status.success() {
            let _ = std::fs::remove_dir_all(&spec.result_dir);
            return Err(exit_error(&outcome));
        }
        scan_report_limits(
            &spec.report_dir,
            self.config.report_limits,
            ScanPhase::Final,
        )?;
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
        cleanup.disarm();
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

    async fn compose(&self, spec: CosimComposeSpec) -> Result<CosimComposed, AdapterError> {
        let template = spec.validate()?;
        ensure_binary(&self.config.bin)?;
        let case_out = spec.input_tree.join(&spec.case_out_relative);
        let report_dir = spec.input_tree.join(&spec.report_relative);
        if case_out.exists() {
            return Err(AdapterError::new(
                "helics_output_dir_invalid",
                ErrorCategory::Io,
                "case-out 必须不存在或为空",
            ));
        }
        reset_dir(&report_dir)?;
        let mut command = Command::new(&self.config.bin);
        command
            .args(["cosim", "compose", "--template-case"])
            .arg(&template)
            .arg("--case-out")
            .arg(&case_out)
            .arg("--report-dir")
            .arg(&report_dir);
        for network in &spec.networks {
            command.arg("--network").arg(format!(
                "{}={}",
                network.id,
                spec.input_tree.join(&network.relative_path).display()
            ));
        }
        if let Some(path) = &spec.distribution_multiplier {
            command
                .arg("--distribution-multiplier")
                .arg(spec.input_tree.join(path));
        }
        if let Some(path) = &spec.microgrid_multiplier {
            command
                .arg("--microgrid-multiplier")
                .arg(spec.input_tree.join(path));
        }
        if !spec.pccs.is_empty() {
            let mut nonce = [0u8; 16];
            getrandom::fill(&mut nonce).map_err(|error| {
                AdapterError::new(
                    "helics_input_write_failed",
                    ErrorCategory::Io,
                    error.to_string(),
                )
            })?;
            let relative = PathBuf::from(format!(".pcc-bindings-{}.json", hex::encode(nonce)));
            let path = safe_relative(&spec.input_tree, &relative, "pcc-bindings", false)?;
            let bytes = serde_json::to_vec(&spec.pccs).map_err(|error| {
                AdapterError::new(
                    "helics_input_invalid",
                    ErrorCategory::Model,
                    error.to_string(),
                )
            })?;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .and_then(|mut file| std::io::Write::write_all(&mut file, &bytes))
                .map_err(|error| {
                    AdapterError::new(
                        "helics_input_write_failed",
                        ErrorCategory::Io,
                        error.to_string(),
                    )
                })?;
            command.arg("--pcc-bindings").arg(path);
        }
        let outcome = run_command(&mut command, self.config.process_output_max_bytes, None).await?;
        if !outcome.status.success() {
            return Err(exit_error(&outcome));
        }
        let mut validate = Command::new(&self.config.bin);
        validate
            .args(["cosim", "validate", "--case"])
            .arg(&case_out);
        let validated =
            run_command(&mut validate, self.config.process_output_max_bytes, None).await?;
        if !validated.status.success() {
            return Err(exit_error(&validated));
        }
        let manifest_path = report_dir.join("compose-manifest.json");
        let manifest = read_manifest(&manifest_path)?;
        Ok(CosimComposed {
            case_relative: spec.case_out_relative,
            manifest,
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
        let mut cleanup = OutputDirsGuard::new(&spec.result_dir, &spec.report_dir);
        let outcome = run_command_monitored(
            &mut command,
            self.config.process_output_max_bytes,
            &[
                MonitoredDirectory::Results {
                    path: &spec.result_dir,
                    limits: self.config.output_limits,
                },
                MonitoredDirectory::Report {
                    path: &spec.report_dir,
                    limits: self.config.report_limits,
                },
            ],
        )
        .await?;
        if !outcome.status.success() {
            let _ = std::fs::remove_dir_all(&spec.result_dir);
            return Err(exit_error(&outcome));
        }
        scan_report_limits(
            &spec.report_dir,
            self.config.report_limits,
            ScanPhase::Final,
        )?;
        let mut validated = validate_outputs(&spec.result_dir, self.config.output_limits)?;
        let manifest_path = spec.report_dir.join("result-manifest.json");
        let manifest = read_manifest(&manifest_path)?;
        verify_manifest(
            &manifest,
            "datasets",
            &validated.datasets,
            &spec.result_dir,
            false,
        )?;
        let contract =
            ResultContract::load(&self.config.bin, self.config.process_output_max_bytes).await?;
        let selected = contract.selected(&spec.input_tree, &spec.named_inputs)?;
        contract.validate(&manifest, &selected, &mut validated.datasets)?;
        cleanup.disarm();
        Ok(CosimRunOutput {
            exit_code: outcome.status.code().unwrap_or_default(),
            stdout: outcome.stdout,
            stderr: outcome.stderr,
            datasets: validated.datasets,
            result_manifest: manifest,
        })
    }

    async fn replay(&self, report_dir: &Path) -> Result<serde_json::Value, AdapterError> {
        ensure_binary(&self.config.bin)?;
        if !report_dir.is_dir() {
            return Err(AdapterError::new(
                "helics_run_missing",
                ErrorCategory::Io,
                "report-dir 不存在",
            ));
        }
        let mut command = Command::new(&self.config.bin);
        command
            .args(["cosim", "replay", "--run-dir"])
            .arg(report_dir);
        let outcome = run_command(&mut command, self.config.process_output_max_bytes, None).await?;
        if !outcome.status.success() {
            return Err(exit_error(&outcome));
        }
        let manifest = read_manifest(&report_dir.join("replay-report.json"))?;
        if manifest.get("matched").and_then(serde_json::Value::as_bool) != Some(true) {
            return Err(AdapterError::new(
                "helics_replay_mismatch",
                ErrorCategory::Solver,
                "重放结果与记录不一致",
            ));
        }
        Ok(manifest)
    }
}

fn safe_relative(
    root: &Path,
    relative: &Path,
    label: &str,
    must_exist: bool,
) -> Result<PathBuf, AdapterError> {
    if !root.is_absolute()
        || relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err(AdapterError::new(
            "helics_input_path_invalid",
            ErrorCategory::Model,
            format!("{label} 必须是私有输入树内的规范相对路径"),
        ));
    }
    let canonical_root = root.canonicalize().map_err(|error| {
        AdapterError::new(
            "helics_input_tree_invalid",
            ErrorCategory::Io,
            error.to_string(),
        )
    })?;
    let target = root.join(relative);
    if !must_exist {
        let parent = target.parent().unwrap_or(root);
        let canonical_parent = parent.canonicalize().map_err(|error| {
            AdapterError::new(
                "helics_input_path_invalid",
                ErrorCategory::Io,
                format!("{} 不可用：{error}", parent.display()),
            )
        })?;
        if !canonical_parent.starts_with(&canonical_root) {
            return Err(AdapterError::new(
                "helics_input_path_escape",
                ErrorCategory::Model,
                format!("{label} 逃逸私有输入树"),
            ));
        }
        return Ok(target);
    }
    let metadata = std::fs::symlink_metadata(&target).map_err(|error| {
        AdapterError::new(
            "helics_input_missing",
            ErrorCategory::Io,
            format!("{} 不可用：{error}", target.display()),
        )
    })?;
    if metadata.file_type().is_symlink() {
        return Err(AdapterError::new(
            "helics_input_symlink_rejected",
            ErrorCategory::Model,
            format!("{label} 禁止符号链接"),
        ));
    }
    let canonical = target.canonicalize().map_err(|error| {
        AdapterError::new(
            "helics_input_path_invalid",
            ErrorCategory::Io,
            error.to_string(),
        )
    })?;
    if !canonical.starts_with(&canonical_root) {
        return Err(AdapterError::new(
            "helics_input_path_escape",
            ErrorCategory::Model,
            format!("{label} 逃逸私有输入树"),
        ));
    }
    Ok(canonical)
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

const MANIFEST_MAX_BYTES: u64 = 1024 * 1024;

fn read_manifest(path: &Path) -> Result<serde_json::Value, AdapterError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        AdapterError::new(
            "helics_result_manifest_missing",
            ErrorCategory::Io,
            format!("读取 {} 失败：{error}", path.display()),
        )
    })?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > MANIFEST_MAX_BYTES
    {
        return Err(manifest_error(
            "机器清单必须是上限 1 MiB 的普通文件，禁止符号链接",
        ));
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|error| manifest_error(error.to_string()))?;
    if !file
        .metadata()
        .map_err(|error| manifest_error(error.to_string()))?
        .is_file()
    {
        return Err(manifest_error("机器清单必须是普通文件"));
    }
    let mut bytes = Vec::new();
    file.take(MANIFEST_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| manifest_error(error.to_string()))?;
    if bytes.len() as u64 > MANIFEST_MAX_BYTES {
        return Err(manifest_error("机器清单超过 1 MiB"));
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| manifest_error(format!("解析 {} 失败：{error}", path.display())))
}

pub(super) fn report_limits() -> OutputLimits {
    OutputLimits {
        max_files: 10_000,
        max_file_bytes: 2 * 1024 * 1024 * 1024,
        max_total_bytes: 8 * 1024 * 1024 * 1024,
    }
}

struct OutputDirsGuard {
    paths: [PathBuf; 2],
    armed: bool,
}

impl OutputDirsGuard {
    fn new(result: &Path, report: &Path) -> Self {
        Self {
            paths: [result.to_path_buf(), report.to_path_buf()],
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for OutputDirsGuard {
    fn drop(&mut self) {
        if self.armed {
            for path in &self.paths {
                let _ = std::fs::remove_dir_all(path);
            }
        }
    }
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
    _result_dir: &Path,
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
        let path = Path::new(&entry.file);
        if path.components().count() != 1
            || !matches!(path.components().next(), Some(Component::Normal(_)))
            || path.extension().and_then(|value| value.to_str()) != Some("parquet")
            || entry.file.contains('\\')
        {
            return Err(manifest_error("清单只允许平铺规范 Parquet 文件名"));
        }
        let name = path
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| manifest_error("清单文件名非法"))?
            .to_string();
        if entry.file != format!("{name}.parquet") || !valid_name(&name) {
            return Err(manifest_error("清单文件名不规范"));
        }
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
        // 只能读取已经扫描且与集合匹配的物理文件，清单路径不再参与文件定位。
        let mut file = std::fs::File::open(&dataset.path)
            .map_err(|error| manifest_error(error.to_string()))?;
        let mut hasher = Sha256::new();
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let count = file
                .read(&mut buffer)
                .map_err(|error| manifest_error(error.to_string()))?;
            if count == 0 {
                break;
            }
            hasher.update(&buffer[..count]);
        }
        let hash = hex::encode(hasher.finalize());
        if hash != entry.sha256 {
            return Err(manifest_error(format!("{name} 哈希与清单不一致")));
        }
    }
    if project && datasets.is_empty() {
        return Err(manifest_error("投影没有产生任何 dataset"));
    }
    Ok(())
}

pub(super) fn manifest_error(message: impl Into<String>) -> AdapterError {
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
        "tensoreval-helics 执行失败".to_string()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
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
        let wrapped = format!(
            "#!/bin/sh\nif [ \"$1\" = cosim ] && [ \"$2\" = contract ]; then\ncat <<'CONTRACT'\n{}\nCONTRACT\nexit 0\nfi\nset -e\n{}",
            include_str!("fixtures/engine-contract.json"),
            script
        );
        super::super::test_support::write_executable_fixture(&script_path, &wrapped);
        let engine = HelicsProcessEngine::new(HelicsEngineConfig {
            bin: script_path,
            binary_sha256: "0".repeat(64),
            capabilities: capabilities(),
            process_output_max_bytes: 64 * 1024,
            output_limits: OutputLimits::default(),
            report_limits: report_limits(),
        });
        let _ = fixture;
        (root, engine)
    }

    struct TempRoot(PathBuf);

    static NEXT_ROOT_ID: AtomicU64 = AtomicU64::new(0);

    impl TempRoot {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "zjudss-helics-adapter-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT_ROOT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).expect("夹具目录必须独占创建");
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
        assert_eq!(error.code, "helics_result_manifest_invalid", "{error:?}");
    }

    #[test]
    fn concurrent_fixture_creation_and_execution_preserve_contract_failures() {
        let barrier = Arc::new(std::sync::Barrier::new(16));
        std::thread::scope(|scope| {
            let mut workers = Vec::new();
            for _ in 0..16 {
                let barrier = barrier.clone();
                workers.push(scope.spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .unwrap();
                    barrier.wait();
                    for _ in 0..4 {
                        let root = TempRoot::new();
                        let fixture = root.path().join("fixture.parquet");
                        fixture_parquet(&fixture);
                        let (_fake_root, engine) =
                            fake_engine(&manifest_script(&fixture, "datasets", true), &fixture);
                        let (tree, case) = root.case_tree();
                        let error = runtime
                            .block_on(engine.run(CosimRunSpec {
                                input_tree: tree,
                                case_relative: case,
                                named_inputs: vec![],
                                result_dir: root.path().join("result"),
                                report_dir: root.path().join("report"),
                            }))
                            .expect_err("并发创建并立即启动的夹具也必须到达合同校验");
                        assert_eq!(error.code, "helics_result_manifest_invalid", "{error:?}");
                    }
                }));
            }
            for worker in workers {
                worker.join().unwrap();
            }
        });
    }

    fn result_fixture(root: &Path, mutation: &str) -> String {
        use arrow_array::{ArrayRef, BooleanArray, Float64Array, StringArray, UInt64Array};
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/engine-contract.json")).unwrap();
        let results = contract["studies"][0]["results"].as_array().unwrap();
        let source = root.join("engine-results");
        std::fs::create_dir_all(&source).unwrap();
        let mut entries = vec![];
        for result in results {
            let name = result["dataset"].as_str().unwrap();
            if mutation == "missing" && name == "event" {
                continue;
            }
            let rows = if name == "event" || (mutation == "empty" && name == "bus_voltage") {
                0
            } else if mutation == "keys" && name == "bus_voltage" {
                2
            } else {
                1
            };
            let mut fields = vec![];
            let mut arrays = Vec::<ArrayRef>::new();
            for (index, column) in result["columns"].as_array().unwrap().iter().enumerate() {
                let column_name = column["name"].as_str().unwrap();
                let (dtype, values): (DataType, ArrayRef) = match column["dtype"].as_str().unwrap()
                {
                    "string" => (
                        DataType::Utf8,
                        Arc::new(StringArray::from(vec![
                            if mutation == "null" && name == "bus_voltage" && index == 0 {
                                None
                            } else {
                                Some("x")
                            };
                            rows
                        ])),
                    ),
                    "u64" => (
                        DataType::UInt64,
                        Arc::new(UInt64Array::from(vec![1_u64; rows])),
                    ),
                    "i64" => (
                        DataType::Int64,
                        Arc::new(Int64Array::from(vec![1_i64; rows])),
                    ),
                    "bool" => (
                        DataType::Boolean,
                        Arc::new(BooleanArray::from(vec![true; rows])),
                    ),
                    "f64" if mutation == "dtype" && name == "bus_voltage" => (
                        DataType::Int64,
                        Arc::new(Int64Array::from(vec![1_i64; rows])),
                    ),
                    "f64" => (
                        DataType::Float64,
                        Arc::new(Float64Array::from(vec![1.0; rows])),
                    ),
                    other => panic!("未支持测试类型 {other}"),
                };
                let field_name = if mutation == "columns" && name == "bus_voltage" && index == 0 {
                    "wrong"
                } else {
                    column_name
                };
                let mut field = Field::new(field_name, dtype, true);
                if mutation == "unit" && name == "bus_voltage" && column_name == "v_re_v" {
                    field = field.with_metadata(std::collections::HashMap::from([(
                        "unit".into(),
                        "kV".into(),
                    )]));
                }
                fields.push(field);
                arrays.push(values);
            }
            if mutation == "order" && name == "bus_voltage" {
                fields.reverse();
                arrays.reverse();
            }
            let schema = Arc::new(Schema::new(fields));
            let batch = RecordBatch::try_new(schema.clone(), arrays).unwrap();
            let path = source.join(format!("{name}.parquet"));
            let mut writer = ArrowWriter::try_new(
                std::fs::File::create(&path).unwrap(),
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
            let schema_id = if mutation == "schema" && name == "bus_voltage" {
                "psa-helics.result.invalid/1"
            } else {
                result["schema_id"].as_str().unwrap()
            };
            entries.push(serde_json::json!({"dataset":name,"schema_id":schema_id,"file":format!("{name}.parquet"),
                "rows":rows,"byte_size":std::fs::metadata(&path).unwrap().len(),
                "sha256":hex::encode(Sha256::digest(std::fs::read(path).unwrap()))}));
        }
        if mutation == "missing_size" {
            entries[0].as_object_mut().unwrap().remove("byte_size");
        }
        let manifest = serde_json::json!({
            "schema_id":if mutation == "identity" { "other" } else { "psa-helics.result-manifest" },
            "schema_version":1,"study":"qsts","datasets":entries,
        });
        let manifest_path = root.join("manifest.json");
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();
        format!(
            r#"#!/bin/sh
RESULT=""; REPORT=""
while [ $# -gt 0 ]; do
 case "$1" in
 --result-dir) RESULT="$2"; shift 2 ;;
 --report-dir) REPORT="$2"; shift 2 ;;
 *) shift ;;
 esac
done
cp '{source}'/*.parquet "$RESULT/"
cp '{manifest}' "$REPORT/result-manifest.json"
"#,
            source = source.display(),
            manifest = manifest_path.display()
        )
    }

    #[tokio::test]
    async fn registered_results_recover_units_from_real_engine_contract() {
        let root = TempRoot::new();
        let script = result_fixture(root.path(), "valid");
        let (_fake_root, engine) = fake_engine(&script, root.path());
        let (tree, case) = root.case_tree();
        let run = engine
            .run(CosimRunSpec {
                input_tree: tree,
                case_relative: case,
                named_inputs: vec![],
                result_dir: root.path().join("result"),
                report_dir: root.path().join("report"),
            })
            .await
            .expect("真实注册表匹配的5个结果必须接受");
        assert_eq!(run.datasets.len(), 5);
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
    }

    #[tokio::test]
    async fn registered_results_reject_schema_set_values_and_protocol_mutations() {
        for mutation in [
            "columns",
            "order",
            "dtype",
            "unit",
            "null",
            "keys",
            "empty",
            "missing",
            "schema",
            "identity",
            "missing_size",
        ] {
            let root = TempRoot::new();
            let script = result_fixture(root.path(), mutation);
            let (_fake_root, engine) = fake_engine(&script, root.path());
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
                .expect_err(&format!("必须拒绝结果合同篡改：{mutation}"));
            assert_eq!(
                error.code, "helics_result_manifest_invalid",
                "{mutation}: {error:?}"
            );
            assert!(
                !root.path().join("result").exists(),
                "合同失败不得留下可发布结果"
            );
        }
    }

    fn exclude_event_selection(tree: &Path) -> CosimNamedInput {
        use arrow_array::{BooleanArray, StringArray};
        let schema = Arc::new(Schema::new(vec![
            Field::new("dataset", DataType::Utf8, false),
            Field::new("selected", DataType::Boolean, false),
        ]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![
                Arc::new(StringArray::from(vec![
                    "bus_voltage",
                    "pcc_exchange",
                    "coupling_status",
                    "event",
                    "summary",
                ])),
                Arc::new(BooleanArray::from(vec![true, true, true, false, true])),
            ],
        )
        .unwrap();
        let file = tree.join("selection.parquet");
        let mut writer = ArrowWriter::try_new(
            std::fs::File::create(file).unwrap(),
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
        CosimNamedInput {
            name: "study.result_selection".into(),
            relative_path: "selection.parquet".into(),
        }
    }

    #[tokio::test]
    async fn result_selection_requires_the_exact_requested_dataset_set() {
        for (mutation, should_pass) in [("valid", false), ("missing", true)] {
            let root = TempRoot::new();
            let script = result_fixture(root.path(), mutation);
            let (_fake_root, engine) = fake_engine(&script, root.path());
            let (tree, case) = root.case_tree();
            let input = exclude_event_selection(&tree);
            let result = engine
                .run(CosimRunSpec {
                    input_tree: tree,
                    case_relative: case,
                    named_inputs: vec![input],
                    result_dir: root.path().join("result"),
                    report_dir: root.path().join("report"),
                })
                .await;
            if should_pass {
                assert_eq!(
                    result
                        .expect("用户取消event时应接受精确4结果")
                        .datasets
                        .len(),
                    4
                );
            } else {
                assert_eq!(
                    result.expect_err("额外输出未选择event必须失败").code,
                    "helics_result_manifest_invalid"
                );
            }
        }
    }

    #[tokio::test]
    async fn run_rejects_self_consistent_non_contract_result() {
        let root = TempRoot::new();
        let fixture = root.path().join("fixture.parquet");
        fixture_parquet(&fixture);
        let (_fake_root, engine) =
            fake_engine(&manifest_script(&fixture, "datasets", false), &fixture);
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
            .expect_err("自洽 value:Int64 文件不能冒充 HELICS 结果");
        assert_eq!(error.code, "helics_result_manifest_invalid", "{error:?}");
    }

    #[test]
    fn manifest_rejects_parent_and_absolute_file_names() {
        let root = TempRoot::new();
        let results = root.path().join("results");
        std::fs::create_dir_all(&results).unwrap();
        let path = results.join("a.parquet");
        fixture_parquet(&path);
        let outside = root.path().join("a.parquet");
        std::fs::copy(&path, &outside).unwrap();
        let validated = validate_outputs(&results, OutputLimits::default()).unwrap();
        let hash = hex::encode(Sha256::digest(std::fs::read(&path).unwrap()));
        for file in ["../a.parquet".to_string(), outside.display().to_string()] {
            let manifest = serde_json::json!({"inputs":[{"file":file,"rows":1,"sha256":hash}]});
            assert!(
                verify_manifest(&manifest, "inputs", &validated.datasets, &results, true).is_err(),
                "清单不得通过文件 stem 匹配后转而读取目录外的同名文件"
            );
        }
    }

    #[test]
    fn machine_manifest_rejects_symlinks_and_oversize() {
        let root = TempRoot::new();
        let outside = root.path().join("outside.json");
        std::fs::write(&outside, "{}").unwrap();
        let linked = root.path().join("linked.json");
        std::os::unix::fs::symlink(&outside, &linked).unwrap();
        assert!(read_manifest(&linked).is_err(), "机器清单禁止软链接");
        let large = root.path().join("large.json");
        let mut bytes = vec![b' '; 5 * 1024 * 1024];
        bytes.extend_from_slice(b"{}");
        std::fs::write(&large, bytes).unwrap();
        assert!(read_manifest(&large).is_err(), "机器清单读取必须有独立上限");
    }

    #[tokio::test]
    async fn report_tree_rejects_nested_symlink_after_success() {
        let root = TempRoot::new();
        let fixture = root.path().join("fixture.parquet");
        fixture_parquet(&fixture);
        let script = format!(
            "{}\nmkdir -p \"$REPORT/nested\"\nln -s /dev/null \"$REPORT/nested/linked\"\n",
            manifest_script(&fixture, "inputs", false)
        );
        let (_fake_root, engine) = fake_engine(&script, &fixture);
        let (tree, case) = root.case_tree();
        let error = engine
            .project(CosimProjectSpec {
                input_tree: tree,
                case_relative: case,
                result_dir: root.path().join("result"),
                report_dir: root.path().join("report"),
            })
            .await
            .expect_err("报告树必须进行独立最终扫描");
        assert_eq!(error.code, "report_symlink_rejected", "{error:?}");
    }

    #[tokio::test]
    async fn report_tree_is_monitored_during_execution() {
        let root = TempRoot::new();
        let fixture = root.path().join("fixture.parquet");
        fixture_parquet(&fixture);
        let script = format!(
            "{}\ntruncate -s 9663676416 \"$REPORT/oversize.log\"\nsleep 60\n",
            manifest_script(&fixture, "inputs", false)
        );
        let (_fake_root, engine) = fake_engine(&script, &fixture);
        let (tree, case) = root.case_tree();
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            engine.project(CosimProjectSpec {
                input_tree: tree,
                case_relative: case,
                result_dir: root.path().join("result"),
                report_dir: root.path().join("report"),
            }),
        )
        .await
        .expect("报告目录超限必须在进程运行中被发现");
        assert_eq!(result.unwrap_err().code, "report_file_too_large");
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
        tokio::time::timeout(Duration::from_secs(2), async {
            while nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("取消后进程组必须被回收");
    }
}
