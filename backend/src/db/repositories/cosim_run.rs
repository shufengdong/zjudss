//! Z6：HELICS 联合仿真运行与结果 dataset 的持久化。
//!
//! 运行按 `(session_id, client_run_id)` 幂等；结果先写入私有 DATA_DIR 运行目录，
//! 成功后再与状态在同一事务中写入 dataset 行。

use diesel::prelude::*;
use diesel::sql_types::{BigInt, Integer, Text};
use diesel::sqlite::SqliteConnection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Digest;

use crate::auth::UserId;
use crate::db::models::{CosimResultDatasetRecord, CosimRunRecord};
use crate::db::{DbPool, schema};

use super::{ArtifactDraft, ArtifactRepo, RepoError, RepoResult, last_insert_rowid};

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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CosimRunDeletionImpact {
    pub status: String,
    pub result_count: i64,
    pub result_bytes: i64,
    pub input_artifact_count: i64,
    pub derived_reference_count: i64,
    pub promoted_reference_count: i64,
    pub result_ids: Vec<i32>,
}

#[derive(Debug)]
pub enum CosimRunDeletionError {
    Repository(RepoError),
    RunBusy,
    ResultBusy,
    InvalidDeletionToken,
    DeletionImpactChanged,
}
impl From<RepoError> for CosimRunDeletionError {
    fn from(value: RepoError) -> Self {
        Self::Repository(value)
    }
}
impl std::fmt::Display for CosimRunDeletionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Repository(error) => write!(f, "{error}"),
            Self::RunBusy => write!(f, "运行尚未结束"),
            Self::ResultBusy => write!(f, "运行结果正在被使用"),
            Self::InvalidDeletionToken => write!(f, "删除确认已失效"),
            Self::DeletionImpactChanged => write!(f, "删除影响已经变化"),
        }
    }
}
impl std::error::Error for CosimRunDeletionError {}
impl From<diesel::result::Error> for CosimRunDeletionError {
    fn from(value: diesel::result::Error) -> Self {
        Self::Repository(RepoError::from(value))
    }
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
                // 已 tombstone 的 clientRunId 不参与幂等重放；重试必须使用新 ID。
                let deleted = schema::cosim_runs::table
                    .filter(schema::cosim_runs::session_id.eq(input.session_id))
                    .filter(schema::cosim_runs::client_run_id.eq(&input.client_run_id))
                    .filter(schema::cosim_runs::deleted_at_ms.is_not_null())
                    .select(schema::cosim_runs::id)
                    .first::<i32>(conn)
                    .optional()?;
                if deleted.is_some() {
                    return Err(RepoError::IdempotencyConflict);
                }
                let frozen = freeze_inputs(conn, &user, &input)?;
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
                        schema::cosim_runs::input_snapshot_json.eq(frozen),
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
                .filter(schema::cosim_runs::deleted_at_ms.is_null())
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

    pub async fn find_client(
        &self,
        user: &UserId,
        session_id: i32,
        client_run_id: &str,
    ) -> RepoResult<Option<CosimRunAggregate>> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        let client_run_id = client_run_id.to_owned();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            ensure_session(&mut conn, &user, session_id)?;
            find_by_client(&mut conn, &user, session_id, &client_run_id)
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn scope_id(&self, user: &UserId) -> RepoResult<i32> {
        let pool = self.pool.clone();
        let user = user.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            super::artifact_refs::storage_scope_id_for_user(&mut conn, &user)
        })
        .await
        .map_err(RepoError::Join)?
    }

    /// 在 CAS 配额事务中同时发布全部 dataset 引用和不可变成功终态。
    pub(crate) async fn complete_with_artifacts<P>(
        &self,
        user: &UserId,
        outputs: CosimArtifactOutputs,
        publish: P,
    ) -> RepoResult<CosimRunAggregate>
    where
        P: FnMut(usize, &str) -> RepoResult<()> + Send + 'static,
    {
        let user = user.0.clone();
        let CosimArtifactOutputs {
            scope_id,
            run_id,
            manifest_json,
            drafts,
            datasets,
            finished_at_ms,
        } = outputs;
        ArtifactRepo::new(self.pool.clone())
            .commit_batch_with_publish(scope_id, drafts, publish, move |conn, artifacts| {
                let run = load_owned(conn, &user, run_id)?.run;
                if run.status != "running" {
                    return Err(RepoError::InvalidState("运行已终态".into()));
                }
                let expected_scope =
                    super::artifact_refs::storage_scope_id_for_user(conn, &UserId(user.clone()))?;
                if scope_id != expected_scope || artifacts.len() != datasets.len() {
                    return Err(RepoError::InvalidState("结果 artifact 引用无效".into()));
                }
                for (dataset, artifact) in datasets.iter().zip(artifacts) {
                    diesel::insert_into(schema::result_datasets::table)
                        .values((
                            schema::result_datasets::run_id.eq(Option::<i32>::None),
                            schema::result_datasets::analysis_run_id.eq(Option::<i32>::None),
                            schema::result_datasets::cosim_run_id.eq(Some(run_id)),
                            schema::result_datasets::artifact_id.eq(Some(artifact.id)),
                            schema::result_datasets::result_name.eq(&dataset.dataset),
                            schema::result_datasets::schema_json.eq(&dataset.schema_json),
                            schema::result_datasets::schema_hash.eq(&dataset.schema_hash),
                            schema::result_datasets::row_count.eq(dataset.row_count),
                            schema::result_datasets::size_bytes.eq(dataset.size_bytes),
                            schema::result_datasets::created_at_ms.eq(finished_at_ms),
                            schema::result_datasets::deleted_at_ms.eq(Option::<i64>::None),
                            schema::result_datasets::tombstone_json.eq(Option::<String>::None),
                        ))
                        .execute(conn)?;
                    let result_dataset_id = last_insert_rowid(conn)?;
                    diesel::insert_into(schema::cosim_result_datasets::table)
                        .values((
                            schema::cosim_result_datasets::run_id.eq(run_id),
                            schema::cosim_result_datasets::dataset.eq(&dataset.dataset),
                            schema::cosim_result_datasets::file_name.eq(&dataset.file_name),
                            schema::cosim_result_datasets::schema_json.eq(&dataset.schema_json),
                            schema::cosim_result_datasets::schema_hash.eq(&dataset.schema_hash),
                            schema::cosim_result_datasets::row_count.eq(dataset.row_count),
                            schema::cosim_result_datasets::size_bytes.eq(dataset.size_bytes),
                            schema::cosim_result_datasets::sha256.eq(&dataset.sha256),
                            schema::cosim_result_datasets::created_at_ms.eq(finished_at_ms),
                            schema::cosim_result_datasets::artifact_id.eq(Some(artifact.id)),
                            schema::cosim_result_datasets::result_dataset_id
                                .eq(Some(result_dataset_id)),
                        ))
                        .execute(conn)?;
                }
                let count = diesel::update(
                    schema::cosim_runs::table
                        .filter(schema::cosim_runs::id.eq(run_id))
                        .filter(schema::cosim_runs::status.eq("running")),
                )
                .set((
                    schema::cosim_runs::status.eq("succeeded"),
                    schema::cosim_runs::stage.eq("succeeded"),
                    schema::cosim_runs::manifest_json.eq(manifest_json),
                    schema::cosim_runs::finished_at_ms.eq(finished_at_ms),
                ))
                .execute(conn)?;
                if count != 1 {
                    return Err(RepoError::InvalidState("运行已终态".into()));
                }
                load_owned(conn, &user, run_id)
            })
            .await
    }

    pub(crate) async fn adopt_legacy_artifact<P>(
        &self,
        user: &UserId,
        dataset_id: i32,
        draft: ArtifactDraft,
        publish: P,
    ) -> RepoResult<i32>
    where
        P: FnMut(usize, &str) -> RepoResult<()> + Send + 'static,
    {
        let scope_id = self.scope_id(user).await?;
        let user = user.0.clone();
        ArtifactRepo::new(self.pool.clone())
            .commit_batch_with_publish(scope_id, vec![draft], publish, move |conn, artifacts| {
                let run_id = schema::cosim_result_datasets::table
                    .find(dataset_id)
                    .select(schema::cosim_result_datasets::run_id)
                    .first::<i32>(conn)?;
                let run = load_owned(conn, &user, run_id)?.run;
                if run.status != "succeeded" {
                    return Err(RepoError::InvalidState("历史结果状态无效".into()));
                }
                let dataset = schema::cosim_result_datasets::table
                    .find(dataset_id)
                    .first::<CosimResultDatasetRecord>(conn)?;
                let result_dataset_id = match dataset.result_dataset_id {
                    Some(id) => id,
                    None => {
                        // 审计和普通结果共享本次 CAS 提交的一份引用，不额外 retain。
                        diesel::insert_into(schema::result_datasets::table)
                            .values((
                                schema::result_datasets::cosim_run_id.eq(Some(run_id)),
                                schema::result_datasets::artifact_id.eq(Some(artifacts[0].id)),
                                schema::result_datasets::result_name.eq(&dataset.dataset),
                                schema::result_datasets::schema_json.eq(&dataset.schema_json),
                                schema::result_datasets::schema_hash.eq(&dataset.schema_hash),
                                schema::result_datasets::row_count.eq(dataset.row_count),
                                schema::result_datasets::size_bytes.eq(dataset.size_bytes),
                                schema::result_datasets::created_at_ms.eq(dataset.created_at_ms),
                            ))
                            .execute(conn)?;
                        last_insert_rowid(conn)?
                    }
                };
                let changed = diesel::update(
                    schema::cosim_result_datasets::table
                        .find(dataset_id)
                        .filter(schema::cosim_result_datasets::artifact_id.is_null()),
                )
                .set((
                    schema::cosim_result_datasets::artifact_id.eq(Some(artifacts[0].id)),
                    schema::cosim_result_datasets::result_dataset_id.eq(Some(result_dataset_id)),
                ))
                .execute(conn)?;
                if changed != 1 {
                    return Err(RepoError::InvalidState("历史结果已迁入".into()));
                }
                Ok(artifacts[0].id)
            })
            .await
    }

    pub async fn mark_running(&self, user: &UserId, id: i32, now_ms: i64) -> RepoResult<()> {
        self.transition(user, id, now_ms, move |conn| {
            let changed = diesel::update(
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
            if changed != 1 {
                return Err(RepoError::InvalidState("运行已终态或已启动".into()));
            }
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
            conn.immediate_transaction(|conn| {
                require_pending(conn, &user, id)?;
                diesel::update(schema::cosim_runs::table.filter(schema::cosim_runs::id.eq(id)))
                    .set(schema::cosim_runs::stage.eq(stage))
                    .execute(conn)?;
                Ok(())
            })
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
                require_pending(conn, &user, id)?;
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
            conn.immediate_transaction(|conn| {
                require_pending(conn, &user, id)?;
                diesel::update(schema::cosim_runs::table.filter(schema::cosim_runs::id.eq(id)))
                    .set((
                        schema::cosim_runs::status.eq("failed"),
                        schema::cosim_runs::stage.eq("failed"),
                        schema::cosim_runs::error_json.eq(error_json),
                        schema::cosim_runs::finished_at_ms.eq(now_ms),
                    ))
                    .execute(conn)?;
                Ok(())
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn cancel(&self, user: &UserId, id: i32, now_ms: i64) -> RepoResult<()> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                require_pending(conn, &user, id)?;
                diesel::update(schema::cosim_runs::table.filter(schema::cosim_runs::id.eq(id)))
                    .set((
                        schema::cosim_runs::status.eq("cancelled"),
                        schema::cosim_runs::stage.eq("cancelled"),
                        schema::cosim_runs::finished_at_ms.eq(now_ms),
                    ))
                    .execute(conn)?;
                Ok(())
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn preview_deletion(
        &self,
        user: &UserId,
        run_id: i32,
        token_hash: String,
        expires_at_ms: i64,
        now_ms: i64,
    ) -> Result<CosimRunDeletionImpact, CosimRunDeletionError> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction::<CosimRunDeletionImpact, CosimRunDeletionError, _>(
                |conn| {
                    let run = load_owned(conn, &user, run_id)?.run;
                    if matches!(run.status.as_str(), "queued" | "running") {
                        return Err(CosimRunDeletionError::RunBusy);
                    }
                    let impact = cosim_deletion_impact(conn, &run)?;
                    let impact_json = serde_json::to_string(&impact)
                        .map_err(|error| RepoError::Storage(error.to_string()))?;
                    let impact_hash = hex::encode(sha2::Sha256::digest(impact_json.as_bytes()));
                    diesel::sql_query("DELETE FROM cosim_run_deletion_previews WHERE expires_at_ms<?1 OR (user_id=?2 AND run_id=?3)")
                        .bind::<BigInt, _>(now_ms)
                        .bind::<Text, _>(&user)
                        .bind::<Integer, _>(run_id)
                        .execute(conn)?;
                    diesel::sql_query("INSERT INTO cosim_run_deletion_previews(token_hash,user_id,run_id,impact_hash,impact_json,expires_at_ms,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)")
                        .bind::<Text, _>(token_hash)
                        .bind::<Text, _>(user)
                        .bind::<Integer, _>(run_id)
                        .bind::<Text, _>(impact_hash)
                        .bind::<Text, _>(impact_json)
                        .bind::<BigInt, _>(expires_at_ms)
                        .bind::<BigInt, _>(now_ms)
                        .execute(conn)?;
                    Ok(impact)
                },
            )
        })
        .await
        .map_err(|error| CosimRunDeletionError::Repository(RepoError::Join(error)))?
    }

    pub async fn delete_run(
        &self,
        user: &UserId,
        run_id: i32,
        token_hash: String,
        now_ms: i64,
    ) -> Result<Option<String>, CosimRunDeletionError> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction::<Option<String>, CosimRunDeletionError, _>(|conn| {
                #[derive(QueryableByName)]
                struct Preview {
                    #[diesel(sql_type = Text)]
                    impact_hash: String,
                }
                let preview = diesel::sql_query("SELECT impact_hash FROM cosim_run_deletion_previews WHERE token_hash=?1 AND user_id=?2 AND run_id=?3 AND expires_at_ms>=?4")
                    .bind::<Text, _>(&token_hash)
                    .bind::<Text, _>(&user)
                    .bind::<Integer, _>(run_id)
                    .bind::<BigInt, _>(now_ms)
                    .get_result::<Preview>(conn)
                    .optional()?
                    .ok_or(CosimRunDeletionError::InvalidDeletionToken)?;
                let run = scoped_run_record(conn, &user, run_id)?;
                if run.deleted_at_ms.is_some() {
                    return Ok(unshared_work_dir(conn, &run.work_dir)?);
                }
                if matches!(run.status.as_str(), "queued" | "running") {
                    return Err(CosimRunDeletionError::RunBusy);
                }
                let impact = cosim_deletion_impact(conn, &run)?;
                let impact_json = serde_json::to_string(&impact)
                    .map_err(|error| RepoError::Storage(error.to_string()))?;
                let actual_hash = hex::encode(sha2::Sha256::digest(impact_json.as_bytes()));
                if actual_hash != preview.impact_hash {
                    return Err(CosimRunDeletionError::DeletionImpactChanged);
                }
                #[derive(QueryableByName)]
                struct Count {
                    #[diesel(sql_type = BigInt)]
                    count: i64,
                }
                let busy = diesel::sql_query("SELECT count(*) count FROM result_analysis_inputs i JOIN result_analysis_runs a ON a.id=i.analysis_run_id WHERE i.dataset_id IN(SELECT id FROM result_datasets WHERE cosim_run_id=?1 AND deleted_at_ms IS NULL) AND a.status IN('pending','running')")
                    .bind::<Integer, _>(run_id)
                    .get_result::<Count>(conn)?
                    .count;
                if busy > 0 {
                    return Err(CosimRunDeletionError::ResultBusy);
                }
                #[derive(QueryableByName)]
                struct ArtifactId {
                    #[diesel(sql_type = Integer)]
                    artifact_id: i32,
                }
                let mut artifacts = diesel::sql_query("SELECT artifact_id FROM result_datasets WHERE cosim_run_id=?1 AND deleted_at_ms IS NULL AND artifact_id IS NOT NULL ORDER BY id")
                    .bind::<Integer, _>(run_id)
                    .load::<ArtifactId>(conn)?
                    .into_iter()
                    .map(|row| row.artifact_id)
                    .collect::<Vec<_>>();
                artifacts.extend(
                    diesel::sql_query("SELECT artifact_id FROM cosim_result_datasets WHERE run_id=?1 AND result_dataset_id IS NULL AND artifact_id IS NOT NULL ORDER BY id")
                        .bind::<Integer, _>(run_id)
                        .load::<ArtifactId>(conn)?
                        .into_iter()
                        .map(|row| row.artifact_id),
                );
                artifacts.extend(
                    diesel::sql_query("SELECT CAST(json_extract(j.value,'$.artifact_id') AS INTEGER) artifact_id FROM cosim_runs r,json_each(r.input_snapshot_json,'$.inputs') j WHERE r.id=?1 AND json_extract(j.value,'$.artifact_id') IS NOT NULL")
                        .bind::<Integer, _>(run_id)
                        .load::<ArtifactId>(conn)?
                        .into_iter()
                        .map(|row| row.artifact_id),
                );
                let scope_id = schema::users::table
                    .find(&user)
                    .select(schema::users::storage_scope_id)
                    .first::<i32>(conn)?;
                super::artifact_refs::release_refs(conn, scope_id, artifacts, now_ms)?;
                diesel::sql_query("UPDATE result_datasets SET artifact_id=NULL,deleted_at_ms=?1,tombstone_json=json_object('resultName',result_name,'cosimRunId',?2) WHERE cosim_run_id=?2 AND deleted_at_ms IS NULL")
                    .bind::<BigInt, _>(now_ms)
                    .bind::<Integer, _>(run_id)
                    .execute(conn)?;
                // 审计行保留 dataset 血缘和内容 hash，清空已释放的 CAS 外键以允许 GC。
                diesel::sql_query("UPDATE cosim_result_datasets SET artifact_id=NULL,deleted_at_ms=COALESCE(deleted_at_ms,?1) WHERE run_id=?2")
                    .bind::<BigInt, _>(now_ms)
                    .bind::<Integer, _>(run_id)
                    .execute(conn)?;
                let tombstone = serde_json::json!({
                    "clientRunId": run.client_run_id,
                    "status": run.status,
                    "configSha256": run.config_sha256,
                    "impact": impact
                })
                .to_string();
                diesel::sql_query("UPDATE cosim_runs SET deleted_at_ms=?1,tombstone_json=?2 WHERE id=?3 AND deleted_at_ms IS NULL")
                    .bind::<BigInt, _>(now_ms)
                    .bind::<Text, _>(tombstone)
                    .bind::<Integer, _>(run_id)
                    .execute(conn)?;
                Ok(unshared_work_dir(conn, &run.work_dir)?)
            })
        })
        .await
        .map_err(|error| CosimRunDeletionError::Repository(RepoError::Join(error)))?
    }

    async fn transition<F>(&self, user: &UserId, id: i32, _now_ms: i64, update: F) -> RepoResult<()>
    where
        F: FnOnce(&mut SqliteConnection) -> RepoResult<()> + Send + 'static,
    {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction(|conn| {
                load_owned(conn, &user, id)?;
                update(conn)
            })
        })
        .await
        .map_err(RepoError::Join)?
    }
}

/// 旧版运行可能共享目录；只回收不再被任何用户存活运行引用的目录。
fn unshared_work_dir(conn: &mut SqliteConnection, directory: &str) -> RepoResult<Option<String>> {
    let held = schema::cosim_runs::table
        .filter(schema::cosim_runs::work_dir.eq(directory))
        .filter(schema::cosim_runs::deleted_at_ms.is_null())
        .select(schema::cosim_runs::id)
        .first::<i32>(conn)
        .optional()?;
    Ok(held.is_none().then(|| directory.to_owned()))
}

fn scoped_run_record(
    conn: &mut SqliteConnection,
    user: &str,
    id: i32,
) -> RepoResult<CosimRunRecord> {
    schema::cosim_runs::table
        .inner_join(
            schema::sessions::table.on(schema::sessions::id.eq(schema::cosim_runs::session_id)),
        )
        .filter(schema::cosim_runs::id.eq(id))
        .filter(schema::sessions::user_id.eq(user))
        .filter(schema::sessions::deletion_status.eq("live"))
        .select(schema::cosim_runs::all_columns)
        .first::<CosimRunRecord>(conn)
        .optional()?
        .ok_or(RepoError::NotFound)
}

fn cosim_deletion_impact(
    conn: &mut SqliteConnection,
    run: &CosimRunRecord,
) -> RepoResult<CosimRunDeletionImpact> {
    #[derive(QueryableByName)]
    struct Totals {
        #[diesel(sql_type = BigInt)]
        count: i64,
        #[diesel(sql_type = BigInt)]
        bytes: i64,
    }
    #[derive(QueryableByName)]
    struct Id {
        #[diesel(sql_type = Integer)]
        id: i32,
    }
    #[derive(QueryableByName)]
    struct Count {
        #[diesel(sql_type = BigInt)]
        count: i64,
    }
    let result_ids = diesel::sql_query("SELECT id FROM result_datasets WHERE cosim_run_id=?1 AND deleted_at_ms IS NULL ORDER BY id")
        .bind::<Integer, _>(run.id)
        .load::<Id>(conn)?
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let totals = diesel::sql_query(
        "SELECT count(*) count,COALESCE(SUM(size_bytes),0) bytes FROM (
           SELECT size_bytes FROM result_datasets WHERE cosim_run_id=?1 AND deleted_at_ms IS NULL
           UNION ALL
           SELECT size_bytes FROM cosim_result_datasets WHERE run_id=?1 AND result_dataset_id IS NULL AND artifact_id IS NOT NULL
         )",
    )
    .bind::<Integer, _>(run.id)
    .get_result::<Totals>(conn)?;
    let input_artifact_count = diesel::sql_query(
        "SELECT count(*) count FROM json_each(json_extract(?1,'$.inputs')) WHERE json_extract(value,'$.artifact_id') IS NOT NULL",
    )
    .bind::<Text, _>(&run.input_snapshot_json)
    .get_result::<Count>(conn)?
    .count;
    let derived_reference_count = diesel::sql_query("SELECT count(*) count FROM dataset_lineage_snapshots WHERE source_dataset_id IN(SELECT id FROM result_datasets WHERE cosim_run_id=?1 AND deleted_at_ms IS NULL)")
        .bind::<Integer, _>(run.id)
        .get_result::<Count>(conn)?
        .count;
    let promoted_reference_count = diesel::sql_query("SELECT count(*) count FROM data_resources WHERE source_kind='result' AND status<>'deleted' AND CAST(json_extract(lineage_json,'$.datasetId') AS INTEGER) IN(SELECT id FROM result_datasets WHERE cosim_run_id=?1 AND deleted_at_ms IS NULL)")
        .bind::<Integer, _>(run.id)
        .get_result::<Count>(conn)?
        .count;
    Ok(CosimRunDeletionImpact {
        status: run.status.clone(),
        result_count: totals.count,
        result_bytes: totals.bytes,
        input_artifact_count,
        derived_reference_count,
        promoted_reference_count,
        result_ids,
    })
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
        .filter(schema::cosim_runs::deleted_at_ms.is_null())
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
        .filter(schema::cosim_runs::deleted_at_ms.is_null())
        .select(schema::cosim_runs::all_columns)
        .first::<CosimRunRecord>(conn)
        .optional()?
        .ok_or(RepoError::NotFound)?;
    let datasets = schema::cosim_result_datasets::table
        .filter(schema::cosim_result_datasets::run_id.eq(id))
        .filter(schema::cosim_result_datasets::deleted_at_ms.is_null())
        .order(schema::cosim_result_datasets::id.asc())
        .load::<CosimResultDatasetRecord>(conn)?;
    let live: std::collections::BTreeSet<i32> = schema::result_datasets::table
        .filter(schema::result_datasets::cosim_run_id.eq(id))
        .filter(schema::result_datasets::deleted_at_ms.is_null())
        .select(schema::result_datasets::id)
        .load::<i32>(conn)?
        .into_iter()
        .collect();
    let datasets = datasets
        .into_iter()
        .filter(|dataset| {
            dataset
                .result_dataset_id
                .is_none_or(|dataset_id| live.contains(&dataset_id))
        })
        .collect();
    Ok(CosimRunAggregate { run, datasets })
}

fn require_pending(conn: &mut SqliteConnection, user: &str, id: i32) -> RepoResult<()> {
    let run = load_owned(conn, user, id)?.run;
    if !matches!(run.status.as_str(), "queued" | "running") {
        return Err(RepoError::InvalidState("运行已终态".into()));
    }
    Ok(())
}

/// 运行接受时冻结的相对路径与独立 artifact 引用；不向公共 DTO 暴露。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrozenCosimInput {
    pub relative_path: String,
    pub artifact_id: i32,
}

fn freeze_inputs(
    conn: &mut SqliteConnection,
    user: &str,
    input: &NewCosimRun,
) -> RepoResult<String> {
    let study = schema::cosim_studies::table
        .find(input.study_id)
        .select((
            schema::cosim_studies::session_id,
            schema::cosim_studies::revision,
            schema::cosim_studies::status,
            schema::cosim_studies::config_json,
            schema::cosim_studies::helics_snapshot_id,
        ))
        .first::<(i32, i64, String, String, String)>(conn)?;
    if study.0 != input.session_id
        || study.1 != input.study_revision
        || study.2 != "confirmed"
        || study.4 != input.helics_snapshot_id
    {
        return Err(RepoError::InvalidState("确认配置已变化".into()));
    }
    let config: Value = serde_json::from_str(&study.3)
        .map_err(|_| RepoError::InvalidState("冻结配置无效".into()))?;
    let mut inputs = Vec::new();
    if let Some(federates) = config["federates"].as_array() {
        for federate in federates {
            let version_id = federate["modelVersionId"]
                .as_i64()
                .and_then(|id| i32::try_from(id).ok())
                .ok_or_else(|| RepoError::InvalidState("模型版本缺失".into()))?;
            let federate_id = federate["federateId"]
                .as_str()
                .ok_or_else(|| RepoError::InvalidState("网络标识缺失".into()))?;
            let version = schema::model_versions::table
                .inner_join(
                    schema::workspaces::table
                        .on(schema::workspaces::id.eq(schema::model_versions::workspace_id)),
                )
                .filter(schema::model_versions::id.eq(version_id))
                .filter(schema::model_versions::deleted_at_ms.is_null())
                .filter(schema::workspaces::session_id.eq(input.session_id))
                .select(schema::model_versions::content_hash)
                .first::<String>(conn)
                .optional()?
                .ok_or(RepoError::NotFound)?;
            if federate["modelContentHash"]
                .as_str()
                .is_some_and(|hash| hash != version)
            {
                return Err(RepoError::InvalidState("模型内容已变化".into()));
            }
            let frames = schema::model_dataframes::table
                .filter(schema::model_dataframes::version_id.eq(version_id))
                .select((
                    schema::model_dataframes::table_name,
                    schema::model_dataframes::artifact_id,
                ))
                .load::<(String, i32)>(conn)?;
            for (table, artifact_id) in frames {
                inputs.push(FrozenCosimInput {
                    relative_path: format!("networks/{federate_id}/{table}.parquet"),
                    artifact_id,
                });
            }
        }
    }
    if let Some(bindings) = config["dataBindings"].as_array() {
        for binding in bindings {
            let resource_id = binding["resourceId"]
                .as_str()
                .ok_or_else(|| RepoError::InvalidState("Data 资源缺失".into()))?;
            let input_name = binding["inputName"]
                .as_str()
                .ok_or_else(|| RepoError::InvalidState("Data 输入名称缺失".into()))?;
            let resource = schema::data_resources::table
                .find(resource_id)
                .filter(schema::data_resources::session_id.eq(input.session_id))
                .filter(schema::data_resources::status.eq("live"))
                .select(schema::data_resources::normalized_artifact_id)
                .first::<Option<i32>>(conn)
                .optional()?
                .flatten()
                .ok_or(RepoError::NotFound)?;
            let hash = schema::artifacts::table
                .find(resource)
                .select(schema::artifacts::sha256)
                .first::<String>(conn)?;
            if binding["contentHash"]
                .as_str()
                .is_some_and(|expected| expected != hash)
            {
                return Err(RepoError::InvalidState("Data 内容已变化".into()));
            }
            inputs.push(FrozenCosimInput {
                relative_path: format!("data/{}.parquet", input_name.replace('.', "_")),
                artifact_id: resource,
            });
        }
    }
    let scope_id = super::artifact_refs::storage_scope_id_for_user(conn, &UserId(user.into()))?;
    super::artifact_refs::retain_refs(
        conn,
        scope_id,
        inputs.iter().map(|input| input.artifact_id),
    )?;
    Ok(json!({"config": config, "inputs": inputs}).to_string())
}

pub(crate) struct CosimArtifactOutputs {
    pub scope_id: i32,
    pub run_id: i32,
    pub manifest_json: String,
    pub drafts: Vec<ArtifactDraft>,
    pub datasets: Vec<NewCosimDataset>,
    pub finished_at_ms: i64,
}
