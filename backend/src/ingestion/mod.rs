//! 不可信上传内容的格式识别、解包和规范化边界。
//!
//! 该层只产生受限的文件树、RSS 依赖报告或 Snappy Parquet，不发布领域资源。

mod aoe_bundle;
mod archive;
mod bundle;
mod rss;
mod tabular;

pub const UPLOAD_SOURCES: &[&str] = &[
    "single_rss",
    "zip_rssbundle",
    "directory_rssbundle",
    "csv",
    "parquet",
    "excel",
];

#[derive(Debug)]
pub struct IngestionFormatError {
    code: &'static str,
    message: String,
}

impl IngestionFormatError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub(crate) fn io(code: &'static str, error: std::io::Error) -> Self {
        Self::new(code, error.to_string())
    }
    pub fn code(&self) -> &'static str {
        self.code
    }
}
impl std::fmt::Display for IngestionFormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for IngestionFormatError {}

pub use aoe_bundle::{
    AOE_STRATEGY_MAX_ALIAS_BYTES, AOE_STRATEGY_MAX_MODELS, AOE_STRATEGY_POLICY_VERSION,
    AoeBundleFile, ValidatedAoeBundle, is_aoe_strategy_bundle, validate_aoe_bundle,
    write_canonical_aoe_bundle,
};
pub use archive::{ArchiveExtractor, ArchiveLimits, ExtractedTree, TreeFile, safe_relative};
pub use bundle::{BundleFile, BundleManifest, BundleStudy, BundleValidator, ValidatedBundle};
pub use rss::{DependencyReport, RssInspector};

pub use tabular::{
    ColumnSchema, ExcelSafetyInspection, FormulaCell, NormalizedSheet, TableSchema, TabularError,
    TabularFormat, TabularInspector, inspect_excel_safely, normalize_csv_to_parquet,
    normalize_csv_with_settings, normalize_excel_to_parquet, validate_formula_cache,
};
