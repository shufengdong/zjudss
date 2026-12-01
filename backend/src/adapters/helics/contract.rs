//! `psa-helics-parquet-v1` 能力探测与启动预检。
//!
//! 预检分两层：先读取真实二进制的 `capabilities --json`，再对一个已发布 QSTS
//! 案例执行 `cosim project` 和一次命名 Parquet 输入校验。只看 `--help` 不算通过。

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::adapters::{AdapterError, ErrorCategory};

/// 应用结果协议标识。
pub const HELICS_ENGINE_CONTRACT: &str = "psa-helics-parquet-v1";
/// 引擎类型标识。
pub const HELICS_ENGINE_KIND: &str = "psa_helics";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// `capabilities --json` 输出的案例 schema 引用。
pub struct CaseSchema {
    pub id: String,
    pub version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// 发行二进制的真实能力。
pub struct HelicsCapabilities {
    pub engine_kind: String,
    pub engine_contract: String,
    pub case_schema: CaseSchema,
    #[serde(default)]
    pub helics_version: Option<String>,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub output_formats: Vec<String>,
}

impl HelicsCapabilities {
    /// 运行 `capabilities --json` 并校验合同。
    pub fn probe(binary: &Path) -> Result<Self, AdapterError> {
        ensure_binary(binary)?;
        let output = Command::new(binary)
            .args(["capabilities", "--json"])
            .output()
            .map_err(|error| {
                AdapterError::new(
                    "helics_probe_failed",
                    ErrorCategory::Io,
                    format!("无法执行 {} capabilities：{error}", binary.display()),
                )
            })?;
        if !output.status.success() {
            return Err(AdapterError::new(
                "helics_probe_failed",
                ErrorCategory::Io,
                format!(
                    "capabilities 非零退出：{}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            ));
        }
        let capabilities: Self = serde_json::from_slice(&output.stdout).map_err(|error| {
            AdapterError::new(
                "helics_capabilities_invalid",
                ErrorCategory::Internal,
                format!("capabilities JSON 解析失败：{error}"),
            )
        })?;
        capabilities.require_contract()?;
        Ok(capabilities)
    }

    fn require_contract(&self) -> Result<(), AdapterError> {
        if self.engine_kind != HELICS_ENGINE_KIND {
            return Err(contract_error(format!(
                "engine_kind={}，期望 {HELICS_ENGINE_KIND}",
                self.engine_kind
            )));
        }
        if self.engine_contract != HELICS_ENGINE_CONTRACT {
            return Err(contract_error(format!(
                "engine_contract={}，期望 {HELICS_ENGINE_CONTRACT}",
                self.engine_contract
            )));
        }
        if self.case_schema.id != "psa-helics.case" || self.case_schema.version != 1 {
            return Err(contract_error(format!(
                "case_schema={}/{}，期望 psa-helics.case/1",
                self.case_schema.id, self.case_schema.version
            )));
        }
        if self.helics_version.as_deref() != Some("3.7.1") {
            return Err(contract_error(format!(
                "helics_version={:?}，期望 3.7.1",
                self.helics_version
            )));
        }
        for role in ["psa_qsts_solver", "coordinator", "recorder"] {
            if !self.roles.iter().any(|value| value == role) {
                return Err(contract_error(format!("缺少角色 {role}")));
            }
        }
        for capability in ["qsts", "native_helics", "parquet"] {
            if !self.capabilities.iter().any(|value| value == capability) {
                return Err(contract_error(format!("缺少能力 {capability}")));
            }
        }
        if !self.output_formats.iter().any(|value| value == "parquet") {
            return Err(contract_error("缺少 parquet 输出格式"));
        }
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        if !self.platforms.iter().any(|value| value == &platform) {
            return Err(contract_error(format!(
                "平台 {platform} 不在 {:?}",
                self.platforms
            )));
        }
        Ok(())
    }
}

/// 运行确定性的功能性 probe：投影一个已发布 QSTS 案例并用投影输入回灌校验。
pub fn functional_probe(
    binary: &Path,
    sparrowzz_dir: &Path,
) -> Result<HelicsCapabilities, AdapterError> {
    let capabilities = HelicsCapabilities::probe(binary)?;
    let case = published_qsts_case(sparrowzz_dir)?;
    let root = std::env::temp_dir().join(format!(
        "zjudss-helics-probe-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or_default()
    ));
    let projected = root.join("projected");
    let report = root.join("report");
    let result = (|| -> Result<(), AdapterError> {
        std::fs::create_dir_all(&projected).map_err(probe_io)?;
        std::fs::create_dir_all(&report).map_err(probe_io)?;
        let output = Command::new(binary)
            .args(["cosim", "project", "--case"])
            .arg(&case)
            .arg("--result-dir")
            .arg(&projected)
            .arg("--report-dir")
            .arg(&report)
            .args(["--output-format", "parquet"])
            .output()
            .map_err(|error| {
                AdapterError::new(
                    "helics_probe_failed",
                    ErrorCategory::Io,
                    format!("project probe 无法启动：{error}"),
                )
            })?;
        if !output.status.success() {
            return Err(AdapterError::new(
                "helics_probe_failed",
                ErrorCategory::Internal,
                format!(
                    "project probe 失败：{}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            ));
        }
        let manifest: ProjectProbe = read_json(&report.join("project-manifest.json"))?;
        let Some(input) = manifest.inputs.first() else {
            return Err(AdapterError::new(
                "helics_probe_failed",
                ErrorCategory::Internal,
                "project probe 未产生命名输入",
            ));
        };
        let file = projected.join(&input.file);
        if !file.is_file() || file.extension().and_then(|value| value.to_str()) != Some("parquet") {
            return Err(AdapterError::new(
                "helics_probe_failed",
                ErrorCategory::Internal,
                "project probe 未产生 Parquet 输入",
            ));
        }
        let output = Command::new(binary)
            .args(["cosim", "validate", "--case"])
            .arg(&case)
            .args(["--input"])
            .arg(format!("{}={}", input.name, file.display()))
            .output()
            .map_err(|error| {
                AdapterError::new(
                    "helics_probe_failed",
                    ErrorCategory::Io,
                    format!("validate probe 无法启动：{error}"),
                )
            })?;
        if !output.status.success() {
            return Err(AdapterError::new(
                "helics_probe_failed",
                ErrorCategory::Internal,
                format!(
                    "命名输入 validate probe 失败：{}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            ));
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&root);
    result?;
    Ok(capabilities)
}

/// 计算二进制 SHA-256。
pub fn binary_sha256(path: &Path) -> Result<String, AdapterError> {
    let bytes = std::fs::read(path).map_err(|error| {
        AdapterError::new(
            "helics_binary_unavailable",
            ErrorCategory::Io,
            format!("读取 {} 失败：{error}", path.display()),
        )
    })?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

/// 确保路径是普通文件。
pub fn ensure_binary(path: &Path) -> Result<(), AdapterError> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(AdapterError::new(
            "helics_binary_unavailable",
            ErrorCategory::Io,
            "PSA_HELICS_BIN 必须指向普通文件",
        )),
        Err(error) => Err(AdapterError::new(
            "helics_binary_unavailable",
            ErrorCategory::Io,
            format!("PSA_HELICS_BIN 不存在或不可访问：{error}"),
        )),
    }
}

#[derive(Deserialize)]
struct Catalog {
    #[serde(default)]
    cases: Vec<CatalogCase>,
}

#[derive(Deserialize)]
struct CatalogCase {
    case_id: String,
    study: String,
    #[serde(default)]
    status: String,
}

#[derive(Deserialize)]
struct ProjectProbe {
    #[serde(default)]
    inputs: Vec<ProjectInput>,
}

#[derive(Deserialize)]
struct ProjectInput {
    name: String,
    file: String,
}

fn published_qsts_case(sparrowzz_dir: &Path) -> Result<PathBuf, AdapterError> {
    let root = sparrowzz_dir.join("dss/helics");
    let catalog: Catalog = read_json(&root.join("catalog.json"))?;
    let case = catalog
        .cases
        .into_iter()
        .find(|case| {
            case.study == "qsts" && matches!(case.status.as_str(), "published" | "candidate")
        })
        .ok_or_else(|| {
            AdapterError::new(
                "helics_resource_missing",
                ErrorCategory::Internal,
                "dss/helics/catalog.json 没有 QSTS 发布案例",
            )
        })?;
    let path = root.join(&case.case_id);
    if !path.join("manifest.json").is_file() {
        return Err(AdapterError::new(
            "helics_resource_missing",
            ErrorCategory::Internal,
            format!("发布案例 {} 缺少 manifest.json", case.case_id),
        ));
    }
    Ok(path)
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, AdapterError> {
    let bytes = std::fs::read(path).map_err(|error| {
        AdapterError::new(
            "helics_resource_invalid",
            ErrorCategory::Io,
            format!("读取 {} 失败：{error}", path.display()),
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        AdapterError::new(
            "helics_resource_invalid",
            ErrorCategory::Internal,
            format!("解析 {} 失败：{error}", path.display()),
        )
    })
}

fn contract_error(message: impl Into<String>) -> AdapterError {
    AdapterError::new("helics_contract_mismatch", ErrorCategory::Internal, message)
}

fn probe_io(error: std::io::Error) -> AdapterError {
    AdapterError::new("helics_probe_failed", ErrorCategory::Io, error.to_string())
}
