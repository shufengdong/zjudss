//! `psa-helics-parquet-v1` 独立 adapter。
//!
//! 与 tensoreval 的 `SimEngine` 保持分离；tool/handler/application 不得直接
//! 启动 `psa-helics-federate`。

mod contract;
mod process;
mod result_contract;
#[cfg(test)]
mod test_support;

pub use contract::{
    CaseSchema, HELICS_ENGINE_CONTRACT, HELICS_ENGINE_KIND, HelicsCapabilities, binary_sha256,
    ensure_binary, functional_probe,
};
pub use process::{
    CosimComposeSpec, CosimComposed, CosimEngine, CosimNamedInput, CosimNetworkDir,
    CosimPccBinding, CosimProjectSpec, CosimProjected, CosimRunOutput, CosimRunSpec,
    CosimValidateSpec, HelicsEngineConfig, HelicsProcessEngine,
};
