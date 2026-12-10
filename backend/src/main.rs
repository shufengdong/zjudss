//! 服务组合根：先完成配置与引擎/资源/Agent 预检，再迁移数据库、恢复任务并播种用户，最后监听 HTTP。
//!
//! 任一失败关闭门禁在开放端口前终止启动，生产路径不会回退到测试 stub。

use zjudss::agent::knowledge::AgentKnowledge;
use zjudss::agent::{LlmAgentFactory, LlmConfig};
use zjudss::application::{
    AppState, AppStateDependencies, AppStateOptions, RunScheduler, StorageLimits,
};
use zjudss::auth::{AuthService, INIT_USERS_CSV, seed_users};
use zjudss::catalog::SchemaCatalog;
use zjudss::config::RuntimeConfig;
use zjudss::engine_resources::EngineResourceRegistry;
use zjudss::ingestion::ArchiveLimits;
use zjudss::{adapters, build_router, db};

#[tokio::main]
async fn main() {
    eprintln!("[version] zjudss backend git = {}", env!("ZJUDSS_GIT_HASH"));
    if let Err(err) = run().await {
        eprintln!("错误: {err}");
        std::process::exit(1);
    }
}
async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if let Err(err) = dotenvy::dotenv() {
        eprintln!("[dotenv] warning: {err}");
    }
    if std::env::args().nth(1).as_deref() == Some("rebuild-search-index") {
        let database_url =
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://backend.db".into());
        let pool = db::establish_pool(&database_url)?;
        {
            let mut conn = pool.get()?;
            db::run_migrations(&mut conn)?;
        }
        zjudss::db::repositories::HistoryRepo::new(pool)
            .rebuild()
            .await?;
        eprintln!("[history] search index rebuilt");
        return Ok(());
    }
    let runtime = RuntimeConfig::from_env()?;
    let llm = LlmConfig::from_env();
    let process_engine = adapters::ProcessEngine::from_env()?;
    let binary_sha256 = process_engine.binary_sha256().to_string();
    let cosim_engine = match runtime.psa_helics_bin.as_ref() {
        Some(bin) => Some(
            std::sync::Arc::new(adapters::helics::HelicsProcessEngine::from_bin(
                bin.clone(),
                &runtime.sparrowzz_dir,
            )?) as std::sync::Arc<dyn adapters::helics::CosimEngine>,
        ),
        None => None,
    };
    let helics_resources = match cosim_engine.as_ref() {
        Some(engine) => {
            let mut snapshot = zjudss::engine_resources::HelicsResourceSnapshot::load(
                &runtime.sparrowzz_dir,
                engine.capabilities(),
            )?;
            let path = snapshot.publish(&runtime.data_dir)?;
            eprintln!(
                "[config] helics resources = {} (docs sections={}, cases={}, snapshot={})",
                snapshot.id,
                snapshot.sections.len(),
                snapshot.cases.len(),
                path.display()
            );
            Some(std::sync::Arc::new(snapshot))
        }
        None => None,
    };
    let knowledge = AgentKnowledge::load_embedded(&runtime.agent_bundle_version)?;
    zjudss::tools::validate_tool_catalog(&knowledge.manifest)?;
    let engine_resources = EngineResourceRegistry::load(&runtime.sparrowzz_dir)?;
    let (engine_resources, snapshot_path) =
        EngineResourceRegistry::publish(engine_resources, &runtime.data_dir)?;
    SchemaCatalog::from_snapshot(&engine_resources, &engine_resources.contract_version)?;
    let engine_resources = std::sync::Arc::new(engine_resources);
    eprintln!(
        "[config] provider = {}, model = {}",
        llm.provider, llm.model
    );
    eprintln!(
        "[config] agent bundle = {}, engine resources = {} ({}, examples discovered={}, importable={}, invalid={})",
        knowledge.manifest.agent_bundle_version,
        engine_resources.id,
        snapshot_path.display(),
        engine_resources.examples.len(),
        engine_resources
            .examples
            .iter()
            .filter(|example| example.importable)
            .count(),
        engine_resources
            .examples
            .iter()
            .filter(|example| !example.importable)
            .count(),
    );
    eprintln!("[config] tensoreval sha256 = {binary_sha256}");
    match cosim_engine.as_ref() {
        Some(engine) => eprintln!(
            "[config] helics = {} ({}, {} platforms)",
            engine.binary_sha256(),
            engine.capabilities().engine_contract,
            engine.capabilities().platforms.len()
        ),
        None => eprintln!("[config] helics = disabled (PSA_HELICS_BIN 未配置)"),
    }

    let knowledge = std::sync::Arc::new(knowledge);
    let storage_limits = StorageLimits {
        artifact_limit: i64::try_from(runtime.user_artifact_limit)?,
        byte_limit: i64::try_from(runtime.user_storage_limit_bytes)?,
        warning_ratio: runtime.storage_warning_ratio,
    };
    let pool = db::establish_pool(&runtime.database_url)?;
    let seeded = {
        let mut conn = pool.get()?;
        db::run_migrations(&mut conn)?;
        db::recover_interrupted_runs(&mut conn, zjudss::application::now_ms())?;
        let seeded = seed_users(
            &mut conn,
            INIT_USERS_CSV,
            zjudss::application::now_ms(),
            storage_limits,
        )?;
        eprintln!(
            "[auth] users = {}, seed = {}",
            seeded.user_count,
            &seeded.seed_sha256[..12]
        );
        seeded
    };
    zjudss::db::repositories::EngineResourceSnapshotRepo::new(pool.clone())
        .publish_current(&engine_resources, zjudss::application::now_ms())
        .await?;
    eprintln!("[db] ready at {}", runtime.database_url);

    let engine: std::sync::Arc<dyn adapters::SimEngine> = std::sync::Arc::new(process_engine);
    eprintln!("[config] engine = tensoreval parquet v3");
    let auth = AuthService::new(
        pool.clone(),
        runtime.session_ttl,
        runtime.session_cookie_secure,
    );
    auth.cleanup_expired(zjudss::application::now_ms(), 10_000)
        .map_err(|_| std::io::Error::other("无法清理过期认证会话"))?;
    let scheduler = RunScheduler::new(
        runtime.agent_max_concurrent_runs,
        runtime.agent_max_user_runs,
        runtime.agent_queue_capacity,
    );
    let state = AppState::assemble(
        AppStateDependencies {
            pool,
            engine,
            cosim_engine,
            helics_resources,
            agent_factory: std::sync::Arc::new(LlmAgentFactory::new(llm)),
            agent_knowledge: knowledge,
            auth,
            scheduler,
        },
        AppStateOptions {
            data_dir: runtime.data_dir,
            storage_limits,
            engine_snapshot: engine_resources,
            upload_single_file_limit_bytes: runtime.upload_single_file_limit_bytes,
            upload_batch_limit_bytes: runtime.upload_batch_limit_bytes,
            upload_staging_ttl_hours: runtime.upload_staging_ttl_hours,
            script_repair_max_attempts: runtime.script_repair_max_attempts,
            agent_model_retry_max: runtime.agent_model_retry_max,
            managed_result_max_file_bytes: runtime.result_max_file_bytes,
            script_author_override: None,
            failure_analyzer_override: None,
            managed_workflow_auto_start: true,
            archive_limits: ArchiveLimits {
                max_entries: runtime.archive_max_entries,
                max_expanded_bytes: runtime.archive_max_expanded_bytes,
                max_compression_ratio: runtime.archive_max_compression_ratio,
                max_file_bytes: runtime.upload_single_file_limit_bytes,
            },
        },
    );
    state.artifact_service.collect_unreferenced().await?;
    state.upload_batch_service.recover_startup().await?;
    state
        .data_resource_service
        .cleanup_expired_structured_previews()
        .await?;
    for user_id in seeded.user_ids {
        state
            .data_resource_service
            .revalidate_user_aliases(&zjudss::auth::UserId(user_id.clone()))
            .await?;
    }
    let preview_cleanup = state.data_resource_service.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            if let Err(error) = preview_cleanup.cleanup_expired_structured_previews().await {
                eprintln!("[data-resource] 清理过期参数预览失败: {error}");
            }
        }
    });

    let addr = runtime.bind_addr;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("[http] listening on http://{addr}");
    axum::serve(listener, build_router(state)).await?;
    Ok(())
}
