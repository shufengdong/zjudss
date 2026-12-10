//! 数据库层：SQLite 连接池、PRAGMA、嵌入式迁移与启动期恢复入口。
//!
//! 异步领域请求中的 Diesel 操作由 repository 放入 `spawn_blocking`；开始监听前的迁移和恢复保持同步、失败关闭。
//!
//! 迁移 SQL 位于 `backend/migrations/`，编译期通过 [`embed_migrations`] 嵌入，
//! 启动时用 [`run_migrations`] 应用。连接池用 r2d2，每个物理连接建立时执行
//! `PRAGMA`（WAL / 外键 / busy_timeout / synchronous）；取出已有连接不会重复调用 on_acquire。

pub mod models;
pub mod repositories;
pub mod schema;

use diesel::connection::SimpleConnection;
use diesel::r2d2::{ConnectionManager, CustomizeConnection, Pool, PoolError};
use diesel::sqlite::SqliteConnection;
use diesel::{QueryableByName, RunQueryDsl};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};

/// 编译期嵌入 `backend/migrations/` 下的所有迁移。
pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

/// 连接池类型别名。
pub type DbPool = Pool<ConnectionManager<SqliteConnection>>;

/// r2d2 创建物理连接时执行的 PRAGMA；并非每次 pool.get() 都重新设置。
///
/// `diesel::r2d2::Error`（enum）与 `diesel::r2d2::PoolError`（= `r2d2::Error`）是
/// 两个不同类型：customizer 的 `E` 是前者（`ConnectionManager::Error`），`.build()`
/// 与 `pool.get()` 返回的是后者。
#[derive(Debug)]
struct PragmaCustomizer;

impl CustomizeConnection<SqliteConnection, diesel::r2d2::Error> for PragmaCustomizer {
    fn on_acquire(&self, conn: &mut SqliteConnection) -> Result<(), diesel::r2d2::Error> {
        conn.batch_execute(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;",
        )
        .map_err(diesel::r2d2::Error::QueryError)
    }
}

/// 依据 `DATABASE_URL` 建立连接池。
pub fn establish_pool(database_url: &str) -> Result<DbPool, PoolError> {
    let manager = ConnectionManager::<SqliteConnection>::new(database_url);
    Pool::builder()
        .max_size(8)
        .connection_customizer(Box::new(PragmaCustomizer))
        .build(manager)
}

/// 在给定连接上按迁移顺序应用所有待执行项，包括 initial 之后的增量迁移。
pub fn run_migrations(
    conn: &mut SqliteConnection,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    conn.run_pending_migrations(MIGRATIONS)?;
    Ok(())
}

/// 服务进程退出时无法继续执行内存中的任务；启动后把遗留运行态收敛为可解释的失败态。
pub fn recover_interrupted_runs(
    conn: &mut SqliteConnection,
    now_ms: i64,
) -> Result<(), diesel::result::Error> {
    #[derive(QueryableByName)]
    struct WorkDir {
        #[diesel(sql_type = diesel::sql_types::Text)]
        work_dir: String,
    }
    let work_dirs = diesel::sql_query("SELECT r.work_dir FROM cosim_runs r WHERE r.status IN ('queued','running') AND NOT EXISTS (SELECT 1 FROM cosim_result_datasets d WHERE d.run_id=r.id) AND NOT EXISTS (SELECT 1 FROM cosim_runs owner WHERE owner.work_dir=r.work_dir AND owner.id<>r.id AND owner.deleted_at_ms IS NULL AND owner.status='succeeded')").load::<WorkDir>(conn)?;
    repositories::recover_interrupted_workflows(conn, now_ms)?;
    conn.batch_execute(&format!(
        "UPDATE cosim_runs
         SET status='failed', stage='recovery',
             error_json='{{\"code\":\"service_restarted\",\"message\":\"服务重启，运行已中止\"}}',
             finished_at_ms={now_ms}
         WHERE status IN ('queued','running');
         UPDATE simulation_runs
         SET status='failed', stage='recovery',
             error_json='{{\"code\":\"service_restarted\",\"message\":\"服务重启，运行已中止\"}}',
             finished_at_ms={now_ms}
         WHERE status IN ('queued','running') AND managed_workflow_id IS NULL;
         UPDATE simulation_runs
         SET error_json=json_remove(json_set(error_json,'$.analysisStatus','unavailable'),'$.analysis')
         WHERE status='failed' AND managed_workflow_id IS NULL
           AND json_extract(error_json,'$.analysisStatus')='pending';
         UPDATE result_analysis_runs
         SET status='failed', stage='recovery',
             error_json='{{\"code\":\"service_restarted\",\"message\":\"服务重启，运行已中止\"}}',
             finished_at_ms={now_ms}
         WHERE status IN ('pending','running');"
    ))?;
    for dir in work_dirs {
        cleanup_cosim_work_dir(&dir.work_dir);
    }
    Ok(())
}

/// 仅清理内部独占运行目录；历史成功结果的旧目录由 CAS 迁入后再回收。
pub(crate) fn cleanup_cosim_work_dir(directory: &str) {
    let path = std::path::Path::new(directory);
    let safe_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            let current = name.strip_prefix("run-").is_some_and(|nonce| {
                nonce.len() == 48 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
            let legacy = {
                let parts = name.split('-').collect::<Vec<_>>();
                parts.len() == 4
                    && parts[0].bytes().all(|byte| byte.is_ascii_digit())
                    && parts[1].strip_prefix('r').is_some_and(|value| {
                        !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
                    })
                    && parts[2].bytes().all(|byte| byte.is_ascii_digit())
                    && parts[3].bytes().all(|byte| byte.is_ascii_digit())
            };
            current || legacy
        });
    if path.parent().and_then(std::path::Path::file_name)
        != Some(std::ffi::OsStr::new("cosim-runs"))
        || !safe_name
    {
        return;
    }
    if let Ok(metadata) = std::fs::symlink_metadata(path)
        && metadata.is_dir()
        && !metadata.file_type().is_symlink()
    {
        let _ = std::fs::remove_dir_all(path);
    }
}
