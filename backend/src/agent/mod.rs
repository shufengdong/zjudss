//! Agent 运行边界：校验嵌入式知识、组装 Prompt，并按请求创建受 manifest 约束的工具 Agent。
//!
//! 引擎文档不常驻系统 Prompt；脚本生成与失败分析使用各自隔离的结构化入口。
//!
//! provider 选择与 agent 组装解耦：`build_agent` 只在 match 分支内做 provider 选择，
//! preamble / tools / temperature 都在分支之外，保证多个 provider 共用同一份组装逻辑。
//! 流式驱动（`run_channel`）在 `application::chat` 层做（architecture §8）。

mod factory;
mod failure_analyzer;
pub mod knowledge;
pub mod prompt;
pub mod script_author;

pub use factory::{AgentBuildRequest, AgentFactory, LlmAgentFactory};
pub use failure_analyzer::{
    FailureAnalysis, FailureAnalysisError, FailureAnalysisEvidence, FailureAnalysisRequest,
    FailureAnalyzer, LlmFailureAnalyzer, validate_failure_analysis,
};
pub use script_author::{
    EngineDocRef, LlmScriptAuthor, ScriptAuthor, ScriptAuthorError, ScriptGenerationRequest,
    ScriptRepairRequest, build_argument_signature, build_result_binding,
};

#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub provider: String,
    pub model: String,
}

impl LlmConfig {
    /// 从环境变量读取，空值按 provider 回落到受支持的默认模型。
    pub fn from_env() -> Self {
        let provider = std::env::var("LLM_PROVIDER")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "deepseek".to_string());
        let default_model = match provider.as_str() {
            "bailian" => "qwen3.6-flash",
            _ => rig::providers::deepseek::DEEPSEEK_V4_PRO,
        };
        Self {
            provider,
            model: std::env::var("LLM_MODEL")
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| default_model.to_string()),
        }
    }
}

#[derive(Debug)]
pub enum LlmError {
    UnsupportedProvider(String),
    OpenAiNotImplemented,
    MissingConfiguration(&'static str),
    Provider(String),
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LlmError::UnsupportedProvider(p) => write!(f, "不支持的 provider: {p}"),
            LlmError::OpenAiNotImplemented => {
                write!(
                    f,
                    "OpenAI provider 尚未接入，请设置 LLM_PROVIDER=deepseek 或实现此分支"
                )
            }
            LlmError::MissingConfiguration(name) => {
                write!(f, "缺少或为空的 LLM 配置: {name}")
            }
            LlmError::Provider(e) => write!(f, "provider 初始化失败: {e}"),
        }
    }
}

impl std::error::Error for LlmError {}
