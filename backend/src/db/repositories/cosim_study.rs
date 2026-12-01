//! Z5：多网络 HELICS 研究配置的持久化与 revision 快照。
//!
//! 配置正文是服务端校验后的 JSON；每个 revision 保存不可变副本和 SHA-256。
//! 所有查询显式接收 `UserId`，跨用户与不存在资源统一返回 NotFound。

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use crate::auth::UserId;
use crate::db::models::{CosimStudyRecord, CosimStudyRevisionRecord};
use crate::db::{DbPool, schema};

use super::{RepoError, RepoResult, last_insert_rowid};

#[derive(Debug, Clone)]
pub struct CosimStudyAggregate {
    pub study: CosimStudyRecord,
    pub revisions: Vec<CosimStudyRevisionRecord>,
}

#[derive(Debug, Clone)]
pub struct NewCosimStudy {
    pub session_id: i32,
    pub template_case_id: String,
    pub helics_snapshot_id: String,
    pub status: String,
    pub intent_json: String,
    pub config_json: String,
    pub config_sha256: String,
    pub now_ms: i64,
}

pub struct CosimStudyRevisionUpdate {
    pub expected_revision: i64,
    pub status: String,
    pub config_json: String,
    pub config_sha256: String,
    pub now_ms: i64,
}

#[derive(Clone)]
pub struct CosimStudyRepo {
    pool: DbPool,
}

impl CosimStudyRepo {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    pub async fn create(
        &self,
        user: &UserId,
        input: NewCosimStudy,
    ) -> RepoResult<CosimStudyAggregate> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                ensure_session(conn, &user, input.session_id)?;
                diesel::insert_into(schema::cosim_studies::table)
                    .values((
                        schema::cosim_studies::session_id.eq(input.session_id),
                        schema::cosim_studies::template_case_id.eq(&input.template_case_id),
                        schema::cosim_studies::helics_snapshot_id.eq(&input.helics_snapshot_id),
                        schema::cosim_studies::status.eq(&input.status),
                        schema::cosim_studies::revision.eq(1_i64),
                        schema::cosim_studies::intent_json.eq(&input.intent_json),
                        schema::cosim_studies::config_json.eq(&input.config_json),
                        schema::cosim_studies::created_at_ms.eq(input.now_ms),
                        schema::cosim_studies::updated_at_ms.eq(input.now_ms),
                        schema::cosim_studies::confirmed_at_ms.eq(Option::<i64>::None),
                    ))
                    .execute(conn)?;
                let id = last_insert_rowid(conn)?;
                insert_revision(
                    conn,
                    id,
                    1,
                    &input.config_json,
                    &input.config_sha256,
                    input.now_ms,
                )?;
                load_owned(conn, &user, id)
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn find(&self, user: &UserId, id: i32) -> RepoResult<CosimStudyAggregate> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            load_owned(&mut conn, &user, id)
        })
        .await
        .map_err(RepoError::Join)?
    }

    /// 按用户会话分页列出所有存活研究，包括旧的已确认研究。
    pub async fn history(
        &self,
        user: &UserId,
        session_id: i32,
        offset: usize,
        limit: usize,
    ) -> RepoResult<Vec<CosimStudyAggregate>> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            ensure_session(&mut conn, &user, session_id)?;
            let ids = schema::cosim_studies::table
                .filter(schema::cosim_studies::session_id.eq(session_id))
                .filter(schema::cosim_studies::status.ne("cancelled"))
                .order((
                    schema::cosim_studies::updated_at_ms.desc(),
                    schema::cosim_studies::id.desc(),
                ))
                .offset(offset as i64)
                .limit(limit as i64)
                .select(schema::cosim_studies::id)
                .load::<i32>(&mut conn)?;
            ids.into_iter()
                .map(|id| load_owned(&mut conn, &user, id))
                .collect()
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn latest(
        &self,
        user: &UserId,
        session_id: i32,
    ) -> RepoResult<Option<CosimStudyAggregate>> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            ensure_session(&mut conn, &user, session_id)?;
            let id = schema::cosim_studies::table
                .filter(schema::cosim_studies::session_id.eq(session_id))
                .filter(schema::cosim_studies::status.ne("cancelled"))
                .order((
                    schema::cosim_studies::updated_at_ms.desc(),
                    schema::cosim_studies::id.desc(),
                ))
                .select(schema::cosim_studies::id)
                .first::<i32>(&mut conn)
                .optional()?;
            id.map(|id| load_owned(&mut conn, &user, id)).transpose()
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn update(
        &self,
        user: &UserId,
        id: i32,
        input: CosimStudyRevisionUpdate,
    ) -> RepoResult<CosimStudyAggregate> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        let CosimStudyRevisionUpdate {
            expected_revision,
            status,
            config_json,
            config_sha256,
            now_ms,
        } = input;
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                let study = load_owned(conn, &user, id)?.study;
                ensure_mutable(&study)?;
                if study.revision != expected_revision {
                    return Err(RepoError::VersionConflict);
                }
                let revision = study.revision + 1;
                diesel::update(
                    schema::cosim_studies::table.filter(schema::cosim_studies::id.eq(id)),
                )
                .set((
                    schema::cosim_studies::status.eq(&status),
                    schema::cosim_studies::revision.eq(revision),
                    schema::cosim_studies::config_json.eq(&config_json),
                    schema::cosim_studies::updated_at_ms.eq(now_ms),
                ))
                .execute(conn)?;
                insert_revision(conn, id, revision, &config_json, &config_sha256, now_ms)?;
                load_owned(conn, &user, id)
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn confirm(
        &self,
        user: &UserId,
        id: i32,
        expected_revision: i64,
        config_json: &str,
        config_sha256: &str,
        now_ms: i64,
    ) -> RepoResult<CosimStudyAggregate> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        let config_json = config_json.to_string();
        let config_sha256 = config_sha256.to_string();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                let study = load_owned(conn, &user, id)?.study;
                if study.status != "ready_to_confirm" {
                    return Err(RepoError::InvalidState(
                        "研究配置尚未 ready_to_confirm".into(),
                    ));
                }
                if study.revision != expected_revision {
                    return Err(RepoError::VersionConflict);
                }
                diesel::update(
                    schema::cosim_studies::table.filter(schema::cosim_studies::id.eq(id)),
                )
                .set((
                    schema::cosim_studies::status.eq("confirmed"),
                    schema::cosim_studies::config_json.eq(&config_json),
                    schema::cosim_studies::confirmed_at_ms.eq(now_ms),
                    schema::cosim_studies::updated_at_ms.eq(now_ms),
                ))
                .execute(conn)?;
                insert_revision(
                    conn,
                    id,
                    study.revision,
                    &config_json,
                    &config_sha256,
                    now_ms,
                )?;
                load_owned(conn, &user, id)
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn invalidate(&self, user: &UserId, id: i32, now_ms: i64) -> RepoResult<()> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            let study = load_owned(&mut conn, &user, id)?.study;
            if matches!(
                study.status.as_str(),
                "confirmed" | "cancelled" | "invalidated"
            ) {
                return Ok(());
            }
            diesel::update(schema::cosim_studies::table.filter(schema::cosim_studies::id.eq(id)))
                .set((
                    schema::cosim_studies::status.eq("invalidated"),
                    schema::cosim_studies::updated_at_ms.eq(now_ms),
                ))
                .execute(&mut conn)?;
            Ok(())
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn cancel(
        &self,
        user: &UserId,
        id: i32,
        expected_revision: i64,
        now_ms: i64,
    ) -> RepoResult<()> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                let study = load_owned(conn, &user, id)?.study;
                if study.revision != expected_revision {
                    return Err(RepoError::VersionConflict);
                }
                if !matches!(study.status.as_str(), "draft" | "ready_to_confirm") {
                    return Err(RepoError::InvalidState("研究配置已终态".into()));
                }
                diesel::update(
                    schema::cosim_studies::table.filter(schema::cosim_studies::id.eq(id)),
                )
                .set((
                    schema::cosim_studies::status.eq("cancelled"),
                    schema::cosim_studies::updated_at_ms.eq(now_ms),
                ))
                .execute(conn)?;
                Ok(())
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn storage_scope_id(&self, user: &UserId) -> RepoResult<i32> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            schema::users::table
                .filter(schema::users::id.eq(user))
                .select(schema::users::storage_scope_id)
                .first(&mut conn)
                .optional()?
                .ok_or(RepoError::NotFound)
        })
        .await
        .map_err(RepoError::Join)?
    }
}

fn ensure_mutable(study: &CosimStudyRecord) -> RepoResult<()> {
    if matches!(study.status.as_str(), "draft" | "ready_to_confirm") {
        Ok(())
    } else {
        Err(RepoError::InvalidState("研究配置不可编辑".into()))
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

fn load_owned(conn: &mut SqliteConnection, user: &str, id: i32) -> RepoResult<CosimStudyAggregate> {
    let study = schema::cosim_studies::table
        .inner_join(
            schema::sessions::table.on(schema::sessions::id.eq(schema::cosim_studies::session_id)),
        )
        .filter(schema::cosim_studies::id.eq(id))
        .filter(schema::sessions::user_id.eq(user))
        .filter(schema::sessions::deletion_status.eq("live"))
        .select(schema::cosim_studies::all_columns)
        .first::<CosimStudyRecord>(conn)
        .optional()?
        .ok_or(RepoError::NotFound)?;
    let revisions = schema::cosim_study_revisions::table
        .filter(schema::cosim_study_revisions::study_id.eq(id))
        .order(schema::cosim_study_revisions::revision.asc())
        .load::<CosimStudyRevisionRecord>(conn)?;
    Ok(CosimStudyAggregate { study, revisions })
}

fn insert_revision(
    conn: &mut SqliteConnection,
    study_id: i32,
    revision: i64,
    config_json: &str,
    sha256: &str,
    now_ms: i64,
) -> RepoResult<()> {
    diesel::insert_into(schema::cosim_study_revisions::table)
        .values((
            schema::cosim_study_revisions::study_id.eq(study_id),
            schema::cosim_study_revisions::revision.eq(revision),
            schema::cosim_study_revisions::config_json.eq(config_json),
            schema::cosim_study_revisions::config_sha256.eq(sha256),
            schema::cosim_study_revisions::created_at_ms.eq(now_ms),
        ))
        .on_conflict((
            schema::cosim_study_revisions::study_id,
            schema::cosim_study_revisions::revision,
        ))
        .do_nothing()
        .execute(conn)?;
    Ok(())
}
