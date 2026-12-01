//! `psa-helics-parquet-v1` 能力探测与启动预检。
//!
//! 预检分两层：先读取真实二进制的 `capabilities --json`，再对一个已发布 QSTS
//! 案例执行 `cosim project`、完整命名 Parquet 输入校验和真实多结果联邦运行。

use std::path::{Path, PathBuf};
use tokio::process::Command;

use crate::adapters::process::control::run_command;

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
        let binary = binary.to_path_buf();
        let output = blocking_probe(async move {
            let mut command = Command::new(&binary);
            command.args(["capabilities", "--json"]);
            run_command(&mut command, 1024 * 1024, None).await
        })?;
        if !output.status.success() || output.stdout.truncated {
            return Err(AdapterError::new(
                "helics_probe_failed",
                ErrorCategory::Io,
                "capabilities 非零退出或机器输出超限",
            ));
        }
        let capabilities: Self =
            serde_json::from_slice(&output.stdout.retained).map_err(|error| {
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

/// 投影全部命名输入、回灌校验并实际运行一个受控 QSTS 小联邦。
pub fn functional_probe(
    binary: &Path,
    sparrowzz_dir: &Path,
) -> Result<HelicsCapabilities, AdapterError> {
    use super::process::{
        CosimEngine, CosimNamedInput, CosimProjectSpec, CosimRunSpec, CosimValidateSpec,
        HelicsEngineConfig, HelicsProcessEngine,
    };
    use crate::adapters::process::OutputLimits;
    let capabilities = HelicsCapabilities::probe(binary)?;
    let case = published_qsts_case(sparrowzz_dir)?;
    let binary = binary.to_path_buf();
    let config = HelicsEngineConfig {
        binary_sha256: binary_sha256(&binary)?,
        bin: binary,
        capabilities: capabilities.clone(),
        process_output_max_bytes: 1024 * 1024,
        output_limits: OutputLimits::default(),
        report_limits: super::process::report_limits(),
    };
    blocking_probe(async move {
        let root = ProbeRoot::new()?;
        let engine = HelicsProcessEngine::new(config);
        let case_parent = case
            .parent()
            .ok_or_else(|| contract_error("案例缺少父目录"))?
            .to_path_buf();
        let case_relative = PathBuf::from(
            case.file_name()
                .ok_or_else(|| contract_error("案例路径无效"))?,
        );
        let projected = engine
            .project(CosimProjectSpec {
                input_tree: case_parent.clone(),
                case_relative: case_relative.clone(),
                result_dir: root.0.join("projected"),
                report_dir: root.0.join("project-report"),
            })
            .await?;
        let entries: ProjectProbe = serde_json::from_value(projected.manifest)
            .map_err(|error| contract_error(error.to_string()))?;
        if entries.inputs.is_empty() {
            return Err(contract_error("project probe 未产生命名输入"));
        }
        let named_dir = root.0.join("named");
        std::fs::create_dir_all(&named_dir).map_err(probe_io)?;
        let mut inputs = Vec::new();
        for entry in entries.inputs {
            let dataset = projected
                .datasets
                .iter()
                .find(|dataset| dataset.path.file_name() == Path::new(&entry.file).file_name())
                .ok_or_else(|| contract_error("project probe 清单缺少已验证文件"))?;
            let file = named_dir.join(&entry.file);
            std::fs::copy(&dataset.path, &file).map_err(probe_io)?;
            inputs.push((entry.name, file));
        }
        // 把案例和所有命名输入复制到同一受控树，运行不会改写已发布的只读原树。
        let private_case = root.0.join("case");
        copy_probe_case(&case, &private_case)?;
        let named_inputs = inputs
            .into_iter()
            .map(|(name, file)| CosimNamedInput {
                name,
                relative_path: file
                    .strip_prefix(&root.0)
                    .expect("probe 输入位于私有树")
                    .to_path_buf(),
            })
            .collect::<Vec<_>>();
        engine
            .validate(CosimValidateSpec {
                input_tree: root.0.clone(),
                case_relative: "case".into(),
                named_inputs: named_inputs.clone(),
            })
            .await?;
        let output = engine
            .run(CosimRunSpec {
                input_tree: root.0.clone(),
                case_relative: "case".into(),
                named_inputs,
                result_dir: root.0.join("results"),
                report_dir: root.0.join("run-report"),
            })
            .await?;
        if output.datasets.len() < 2
            || output
                .datasets
                .iter()
                .filter(|dataset| dataset.metadata.row_count > 0)
                .count()
                < 2
        {
            return Err(contract_error("功能性 probe 未返回真实多结果"));
        }
        Ok(())
    })?;
    Ok(capabilities)
}

fn blocking_probe<T: Send + 'static>(
    future: impl std::future::Future<Output = Result<T, AdapterError>> + Send + 'static,
) -> Result<T, AdapterError> {
    // 启动入口是同步接口，也可能在 Tokio 内调用；专用线程避免嵌套 runtime。
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(probe_io)?;
        runtime.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(180), future)
                .await
                .map_err(|_| contract_error("功能性 probe 超过 180 秒"))?
        })
    })
    .join()
    .map_err(|_| contract_error("功能性 probe 工作线程异常"))?
}

struct ProbeRoot(PathBuf);

impl ProbeRoot {
    fn new() -> Result<Self, AdapterError> {
        let root = std::env::temp_dir().join(format!(
            "zjudss-helics-probe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|error| contract_error(error.to_string()))?
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).map_err(probe_io)?;
        Ok(Self(root))
    }
}

impl Drop for ProbeRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy_probe_case(source: &Path, target: &Path) -> Result<(), AdapterError> {
    std::fs::create_dir_all(target).map_err(probe_io)?;
    for entry in std::fs::read_dir(source).map_err(probe_io)? {
        let entry = entry.map_err(probe_io)?;
        let kind = entry.file_type().map_err(probe_io)?;
        if kind.is_symlink() {
            return Err(contract_error("probe 案例禁止符号链接"));
        }
        if kind.is_dir() {
            copy_probe_case(&entry.path(), &target.join(entry.file_name()))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), target.join(entry.file_name())).map_err(probe_io)?;
        } else {
            return Err(contract_error("probe 案例只允许普通文件和目录"));
        }
    }
    Ok(())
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
        .filter(|case| {
            case.study == "qsts" && matches!(case.status.as_str(), "published" | "candidate")
        })
        .min_by_key(|case| {
            if case.case_id == "ieee34_one_microgrid" {
                0
            } else {
                1
            }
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn functional_probe_rejects_project_validate_only_binary() {
        let root = tempfile::tempdir().unwrap();
        let resources = root.path().join("sparrowzz/dss/helics");
        let case = resources.join("one");
        std::fs::create_dir_all(&case).unwrap();
        std::fs::write(case.join("manifest.json"), "{}").unwrap();
        std::fs::write(
            resources.join("catalog.json"),
            r#"{"cases":[{"case_id":"one","study":"qsts","status":"published"}]}"#,
        )
        .unwrap();
        let fixture = root.path().join("fixture.parquet");
        let schema =
            std::sync::Arc::new(arrow_schema::Schema::new(vec![arrow_schema::Field::new(
                "value",
                arrow_schema::DataType::Int64,
                false,
            )]));
        let batch = arrow_array::RecordBatch::try_new(
            schema.clone(),
            vec![std::sync::Arc::new(arrow_array::Int64Array::from(vec![1]))],
        )
        .unwrap();
        let mut writer = parquet::arrow::ArrowWriter::try_new(
            std::fs::File::create(&fixture).unwrap(),
            schema,
            Some(
                parquet::file::properties::WriterProperties::builder()
                    .set_compression(parquet::basic::Compression::SNAPPY)
                    .build(),
            ),
        )
        .unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        let hash = hex::encode(Sha256::digest(std::fs::read(&fixture).unwrap()));
        let calls = root.path().join("calls");
        let binary = root.path().join("probe.sh");
        super::super::test_support::write_executable_fixture(
            &binary,
            &format!(
                r#"#!/bin/sh
if [ "$1" = capabilities ]; then
 echo '{{"engine_kind":"psa_helics","engine_contract":"psa-helics-parquet-v1","case_schema":{{"id":"psa-helics.case","version":1}},"helics_version":"3.7.1","roles":["psa_qsts_solver","coordinator","recorder"],"capabilities":["qsts","native_helics","parquet"],"platforms":["{}-{}"],"output_formats":["parquet"]}}'
 exit 0
fi
echo "$*" >> '{calls}'
if [ "$2" = validate ]; then exit 0; fi
if [ "$2" = run ]; then exit 1; fi
RESULT=""; REPORT=""
while [ $# -gt 0 ]; do
 case "$1" in
 --result-dir) RESULT="$2"; shift 2 ;;
 --report-dir) REPORT="$2"; shift 2 ;;
 *) shift ;;
 esac
done
mkdir -p "$RESULT" "$REPORT"
cp '{fixture}' "$RESULT/a.parquet"
cp '{fixture}' "$RESULT/b.parquet"
echo '{{"inputs":[{{"name":"a","file":"a.parquet","rows":1,"sha256":"{hash}"}},{{"name":"b","file":"b.parquet","rows":1,"sha256":"{hash}"}}]}}' > "$REPORT/project-manifest.json"
"#,
                std::env::consts::OS,
                std::env::consts::ARCH,
                calls = calls.display(),
                fixture = fixture.display()
            ),
        );
        assert!(
            functional_probe(&binary, &root.path().join("sparrowzz")).is_err(),
            "project 和一次 validate 成功不能证明求解/通信可用"
        );
        let calls = std::fs::read_to_string(calls).unwrap();
        assert!(
            calls.lines().any(|line| line.starts_with("cosim run ")),
            "probe 必须实际调用联邦 run：{calls}"
        );
        let validate = calls
            .lines()
            .find(|line| line.starts_with("cosim validate "))
            .unwrap();
        assert_eq!(
            validate.matches("--input").count(),
            2,
            "必须校验全部命名投影输入"
        );
    }
}
