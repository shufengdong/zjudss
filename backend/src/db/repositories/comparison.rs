use diesel::prelude::*;

use super::{RepoError, RepoResult, last_insert_rowid};
use crate::auth::UserId;
use crate::db::models::{NewRunComparison, RunComparison};
use crate::db::{DbPool, schema};

#[derive(Clone)]
pub struct ComparisonRepo {
    pool: DbPool,
}

impl ComparisonRepo {
    pub fn new(pool: DbPool) -> Self {
        Self { pool }
    }

    pub async fn create(&self, user: &UserId, new: NewRunComparison) -> RepoResult<RunComparison> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            conn.immediate_transaction::<_, RepoError, _>(|conn| {
                schema::sessions::table
                    .find(new.session_id)
                    .filter(schema::sessions::user_id.eq(&user))
                    .filter(schema::sessions::deletion_status.eq("live"))
                    .select(schema::sessions::id)
                    .first::<i32>(conn)
                    .optional()?
                    .ok_or(RepoError::NotFound)?;
                let run_mode = new.baseline_run_id.is_some()
                    && new.candidate_run_id.is_some()
                    && new.baseline_dataset_id.is_none()
                    && new.candidate_dataset_id.is_none();
                let dataset_mode = new.baseline_dataset_id.is_some()
                    && new.candidate_dataset_id.is_some()
                    && new.baseline_run_id.is_none()
                    && new.candidate_run_id.is_none();
                if run_mode {
                    if new.baseline_run_id == new.candidate_run_id {
                        return Err(RepoError::InvalidState(
                            "comparison targets must differ".into(),
                        ));
                    }
                    for id in [
                        new.baseline_run_id.expect("run mode baseline"),
                        new.candidate_run_id.expect("run mode candidate"),
                    ] {
                        schema::simulation_runs::table
                            .find(id)
                            .filter(schema::simulation_runs::session_id.eq(new.session_id))
                            .filter(schema::simulation_runs::status.eq("succeeded"))
                            .filter(schema::simulation_runs::deleted_at_ms.is_null())
                            .select(schema::simulation_runs::id)
                            .first::<i32>(conn)
                            .optional()?
                            .ok_or(RepoError::NotFound)?;
                    }
                } else if dataset_mode {
                    if new.baseline_dataset_id == new.candidate_dataset_id {
                        return Err(RepoError::InvalidState(
                            "comparison targets must differ".into(),
                        ));
                    }
                    for id in [
                        new.baseline_dataset_id.expect("dataset mode baseline"),
                        new.candidate_dataset_id.expect("dataset mode candidate"),
                    ] {
                        owned_live_dataset(conn, &user, new.session_id, id)?;
                    }
                } else {
                    return Err(RepoError::InvalidState(
                        "comparison must reference a run pair or a dataset pair".into(),
                    ));
                }
                schema::result_analysis_runs::table
                    .find(new.analysis_run_id)
                    .filter(schema::result_analysis_runs::session_id.eq(new.session_id))
                    .filter(schema::result_analysis_runs::status.eq("succeeded"))
                    .select(schema::result_analysis_runs::id)
                    .first::<i32>(conn)
                    .optional()?
                    .ok_or(RepoError::NotFound)?;
                diesel::insert_into(schema::run_comparisons::table)
                    .values(&new)
                    .execute(conn)?;
                let id = last_insert_rowid(conn)?;
                Ok(schema::run_comparisons::table.find(id).first(conn)?)
            })
        })
        .await
        .map_err(RepoError::Join)?
    }

    pub async fn find(&self, user: &UserId, id: i32) -> RepoResult<RunComparison> {
        let pool = self.pool.clone();
        let user = user.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = pool.get().map_err(RepoError::Pool)?;
            schema::run_comparisons::table
                .inner_join(schema::sessions::table)
                .filter(schema::run_comparisons::id.eq(id))
                .filter(schema::sessions::user_id.eq(user))
                .filter(schema::sessions::deletion_status.eq("live"))
                .select(schema::run_comparisons::all_columns)
                .first(&mut conn)
                .optional()?
                .ok_or(RepoError::NotFound)
        })
        .await
        .map_err(RepoError::Join)?
    }
}

fn owned_live_dataset(
    conn: &mut SqliteConnection,
    user: &str,
    session_id: i32,
    dataset_id: i32,
) -> RepoResult<()> {
    #[derive(QueryableByName)]
    struct Row {
        #[diesel(sql_type = diesel::sql_types::Integer)]
        id: i32,
    }
    let found = diesel::sql_query(
        "SELECT d.id FROM result_datasets d JOIN result_dataset_sources src ON src.dataset_id=d.id JOIN sessions s ON s.id=src.session_id WHERE d.id=?1 AND s.id=?2 AND s.user_id=?3 AND s.deletion_status='live' AND d.deleted_at_ms IS NULL AND d.artifact_id IS NOT NULL",
    )
    .bind::<diesel::sql_types::Integer, _>(dataset_id)
    .bind::<diesel::sql_types::Integer, _>(session_id)
    .bind::<diesel::sql_types::Text, _>(user)
    .get_result::<Row>(conn)
    .optional()?;
    if found.is_some_and(|row| row.id == dataset_id) {
        Ok(())
    } else {
        Err(RepoError::NotFound)
    }
}
