//! Z6：HELICS 联合仿真运行与结果 dataset 的持久化。
//!
//! 运行按 `(session_id, client_run_id)` 幂等；结果先写入私有 DATA_DIR 运行目录，
//! 成功后再与状态在同一事务中写入 dataset 行。

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use crate::auth::UserId;
use crate::db::models::{CosimResultDatasetRecord, CosimRunRecord};
use crate::db::{DbPool, schema};

use super::{RepoError, RepoResult, last_insert_rowid};

#[derive(Debug, Clone)]
pub struct NewCosimRun {
    pub session_id: i32,
    pub study_id: i32,
    pub study_revision: i64,
    pub client_run_id: String,
    pub helics_snapshot_id: String,
    pub config_sha256: String,
    pub work_dir: String,
    pub result_dir: String,
    pub report_dir: String,
    pub now_ms: i64,
}

#[derive(Debug, Clone)]
pub struct NewCosimDataset {
    pub dataset: String,
    pub file_name: String,
    pub schema_json: String,
    pub schema_hash: String,
    pub row_count: i64,
    pub size_bytes: i64,
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct CosimRunAggregate {
    pub run: CosimRunRecord,
    pub datasets: Vec<CosimResultDatasetRecord>,
}

#[derive(Clone)]
pub struct CosimRunRepo {
    pool: DbPool,
}

impl CosimRunRepo {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    pub async fn create_or_find(
        &self,
        user: &UserId,
        input: NewCosimRun,
    ) -> RepoResult<(CosimRunAggregate, bool)> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                ensure_session(conn, &user, input.session_id)?;
                if let Some(existing) =
                    find_by_client(conn, &user, input.session_id, &input.client_run_id)?
                {
                    if existing.run.study_id != input.study_id
                        || existing.run.study_revision != input.study_revision
                        || existing.run.config_sha256 != input.config_sha256
                    {
                        return Err(RepoError::IdempotencyConflict);
                    }
                    return Ok((existing, true));
                }
                diesel::insert_into(schema::cosim_runs::table)
                    .values((
                        schema::cosim_runs::session_id.eq(input.session_id),
                        schema::cosim_runs::study_id.eq(input.study_id),
                        schema::cosim_runs::study_revision.eq(input.study_revision),
                        schema::cosim_runs::client_run_id.eq(&input.client_run_id),
                        schema::cosim_runs::status.eq("queued"),
                        schema::cosim_runs::stage.eq("queued"),
                        schema::cosim_runs::helics_snapshot_id.eq(&input.helics_snapshot_id),
                        schema::cosim_runs::config_sha256.eq(&input.config_sha256),
                        schema::cosim_runs::work_dir.eq(&input.work_dir),
                        schema::cosim_runs::result_dir.eq(&input.result_dir),
                        schema::cosim_runs::report_dir.eq(&input.report_dir),
                        schema::cosim_runs::manifest_json.eq(Option::<String>::None),
                        schema::cosim_runs::error_json.eq(Option::<String>::None),
                        schema::cosim_runs::created_at_ms.eq(input.now_ms),
                        schema::cosim_runs::started_at_ms.eq(Option::<i64>::None),
                        schema::cosim_runs::finished_at_ms.eq(Option::<i64>::None),
                    ))
                    .execute(conn)?;
                let id = last_insert_rowid(conn)?;
                Ok((load_owned(conn, &user, id)?, false))
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn find(&self, user: &UserId, id: i32) -> RepoResult<CosimRunAggregate> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            load_owned(&mut conn, &user, id)
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn list_for_study(
        &self,
        user: &UserId,
        study_id: i32,
    ) -> RepoResult<Vec<CosimRunAggregate>> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            let ids = schema::cosim_runs::table
                .inner_join(
                    schema::sessions::table
                        .on(schema::sessions::id.eq(schema::cosim_runs::session_id)),
                )
                .filter(schema::cosim_runs::study_id.eq(study_id))
                .filter(schema::sessions::user_id.eq(&user))
                .filter(schema::sessions::deletion_status.eq("live"))
                .select(schema::cosim_runs::id)
                .order((
                    schema::cosim_runs::created_at_ms.desc(),
                    schema::cosim_runs::id.desc(),
                ))
                .load::<i32>(&mut conn)?;
            ids.into_iter()
                .map(|id| load_owned(&mut conn, &user, id))
                .collect()
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn mark_running(&self, user: &UserId, id: i32, now_ms: i64) -> RepoResult<()> {
        self.transition(user, id, now_ms, move |conn| {
            diesel::update(
                schema::cosim_runs::table
                    .filter(schema::cosim_runs::id.eq(id))
                    .filter(schema::cosim_runs::status.eq("queued")),
            )
            .set((
                schema::cosim_runs::status.eq("running"),
                schema::cosim_runs::stage.eq("composing"),
                schema::cosim_runs::started_at_ms.eq(now_ms),
            ))
            .execute(conn)?;
            Ok(())
        })
        .await
    }

    pub async fn set_stage(&self, user: &UserId, id: i32, stage: &str) -> RepoResult<()> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        let stage = stage.to_string();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            load_owned(&mut conn, &user, id)?;
            diesel::update(schema::cosim_runs::table.filter(schema::cosim_runs::id.eq(id)))
                .set(schema::cosim_runs::stage.eq(stage))
                .execute(&mut conn)?;
            Ok(())
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn succeed(
        &self,
        user: &UserId,
        id: i32,
        manifest_json: &str,
        datasets: Vec<NewCosimDataset>,
        now_ms: i64,
    ) -> RepoResult<CosimRunAggregate> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        let manifest_json = manifest_json.to_string();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                load_owned(conn, &user, id)?;
                for dataset in &datasets {
                    diesel::insert_into(schema::cosim_result_datasets::table)
                        .values((
                            schema::cosim_result_datasets::run_id.eq(id),
                            schema::cosim_result_datasets::dataset.eq(&dataset.dataset),
                            schema::cosim_result_datasets::file_name.eq(&dataset.file_name),
                            schema::cosim_result_datasets::schema_json.eq(&dataset.schema_json),
                            schema::cosim_result_datasets::schema_hash.eq(&dataset.schema_hash),
                            schema::cosim_result_datasets::row_count.eq(dataset.row_count),
                            schema::cosim_result_datasets::size_bytes.eq(dataset.size_bytes),
                            schema::cosim_result_datasets::sha256.eq(&dataset.sha256),
                            schema::cosim_result_datasets::created_at_ms.eq(now_ms),
                        ))
                        .execute(conn)?;
                }
                diesel::update(schema::cosim_runs::table.filter(schema::cosim_runs::id.eq(id)))
                    .set((
                        schema::cosim_runs::status.eq("succeeded"),
                        schema::cosim_runs::stage.eq("succeeded"),
                        schema::cosim_runs::manifest_json.eq(&manifest_json),
                        schema::cosim_runs::finished_at_ms.eq(now_ms),
                    ))
                    .execute(conn)?;
                load_owned(conn, &user, id)
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn fail(
        &self,
        user: &UserId,
        id: i32,
        error_json: &str,
        now_ms: i64,
    ) -> RepoResult<()> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        let error_json = error_json.to_string();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            load_owned(&mut conn, &user, id)?;
            diesel::update(schema::cosim_runs::table.filter(schema::cosim_runs::id.eq(id)))
                .set((
                    schema::cosim_runs::status.eq("failed"),
                    schema::cosim_runs::stage.eq("failed"),
                    schema::cosim_runs::error_json.eq(error_json),
                    schema::cosim_runs::finished_at_ms.eq(now_ms),
                ))
                .execute(&mut conn)?;
            Ok(())
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn cancel(&self, user: &UserId, id: i32, now_ms: i64) -> RepoResult<()> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            let run = load_owned(&mut conn, &user, id)?.run;
            if !matches!(run.status.as_str(), "queued" | "running") {
                return Err(RepoError::InvalidState("运行已终态".into()));
            }
            diesel::update(schema::cosim_runs::table.filter(schema::cosim_runs::id.eq(id)))
                .set((
                    schema::cosim_runs::status.eq("cancelled"),
                    schema::cosim_runs::stage.eq("cancelled"),
                    schema::cosim_runs::finished_at_ms.eq(now_ms),
                ))
                .execute(&mut conn)?;
            Ok(())
        })
        .await
        .map_err(RepoError::Join)?
    }

    async fn transition<F>(&self, user: &UserId, id: i32, _now_ms: i64, update: F) -> RepoResult<()>
    where
        F: FnOnce(&mut SqliteConnection) -> RepoResult<()> + Send + 'static,
    {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            load_owned(&mut conn, &user, id)?;
            update(&mut conn)
        })
        .await
        .map_err(RepoError::Join)?
    }
}

fn ensure_session(conn: &mut SqliteConnection, user: &str, session_id: i32) -> RepoResult<()> {
    schema::sessions::table
        .filter(schema::sessions::id.eq(session_id))
        .filter(schema::sessions::user_id.eq(user))
        .filter(schema::sessions::deletion_status.eq("live"))
        .select(schema::sessions::id)
        .first::<i32>(conn)
        .optional()?
        .ok_or(RepoError::NotFound)?;
    Ok(())
}

fn find_by_client(
    conn: &mut SqliteConnection,
    user: &str,
    session_id: i32,
    client_run_id: &str,
) -> RepoResult<Option<CosimRunAggregate>> {
    let id = schema::cosim_runs::table
        .inner_join(
            schema::sessions::table.on(schema::sessions::id.eq(schema::cosim_runs::session_id)),
        )
        .filter(schema::cosim_runs::session_id.eq(session_id))
        .filter(schema::cosim_runs::client_run_id.eq(client_run_id))
        .filter(schema::sessions::user_id.eq(user))
        .filter(schema::sessions::deletion_status.eq("live"))
        .select(schema::cosim_runs::id)
        .first::<i32>(conn)
        .optional()?;
    id.map(|id| load_owned(conn, user, id)).transpose()
}

fn load_owned(conn: &mut SqliteConnection, user: &str, id: i32) -> RepoResult<CosimRunAggregate> {
    let run = schema::cosim_runs::table
        .inner_join(
            schema::sessions::table.on(schema::sessions::id.eq(schema::cosim_runs::session_id)),
        )
        .filter(schema::cosim_runs::id.eq(id))
        .filter(schema::sessions::user_id.eq(user))
        .filter(schema::sessions::deletion_status.eq("live"))
        .select(schema::cosim_runs::all_columns)
        .first::<CosimRunRecord>(conn)
        .optional()?
        .ok_or(RepoError::NotFound)?;
    let datasets = schema::cosim_result_datasets::table
        .filter(schema::cosim_result_datasets::run_id.eq(id))
        .order(schema::cosim_result_datasets::id.asc())
        .load::<CosimResultDatasetRecord>(conn)?;
    Ok(CosimRunAggregate { run, datasets })
}
