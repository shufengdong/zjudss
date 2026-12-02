//! Z6：HELICS 运行持久化、幂等与结果 dataset 回归。

use diesel::connection::SimpleConnection;
use zjudss::auth::UserId;
use zjudss::db::repositories::{CosimRunRepo, NewCosimDataset, NewCosimRun};

async fn setup() -> (tempfile::TempDir, CosimRunRepo) {
    let root = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", root.path().join("runs.db").display());
    let pool = zjudss::db::establish_pool(&url).unwrap();
    zjudss::db::run_migrations(&mut pool.get().unwrap()).unwrap();
    pool.get()
        .unwrap()
        .batch_execute(
            r#"
            INSERT INTO storage_scopes(id,kind,scope_key,used_artifacts,used_bytes,created_at_ms,updated_at_ms)
              VALUES(1,'user','u1',0,0,1,1);
            INSERT INTO users(id,name,password_hash,storage_scope_id,created_at_ms)
              VALUES('u1','One','x',1,1);
            INSERT INTO sessions(id,title,created_at_ms,updated_at_ms,user_id,title_source)
              VALUES(1,'one',1,1,'u1','default');
            INSERT INTO cosim_studies(id,session_id,template_case_id,helics_snapshot_id,status,revision,intent_json,config_json,created_at_ms,updated_at_ms)
              VALUES(1,1,'ieee34_one_microgrid','snap','confirmed',3,'{}','{}',1,1);
            "#,
        )
        .unwrap();
    (root, CosimRunRepo::new(pool))
}

fn new_run(client: &str) -> NewCosimRun {
    NewCosimRun {
        session_id: 1,
        study_id: 1,
        study_revision: 3,
        client_run_id: client.into(),
        helics_snapshot_id: "snap".into(),
        config_sha256: "a".repeat(64),
        work_dir: "/tmp/cosim-run".into(),
        result_dir: "/tmp/cosim-run/result".into(),
        report_dir: "/tmp/cosim-run/report".into(),
        now_ms: 10,
    }
}

#[tokio::test]
async fn run_is_idempotent_and_publishes_datasets_atomically() {
    let (_root, repo) = setup().await;
    let user = UserId("u1".into());
    let (created, replayed) = repo
        .create_or_find(&user, new_run("client-1"))
        .await
        .unwrap();
    assert!(!replayed);
    assert_eq!(created.run.status, "queued");
    assert_eq!(created.run.study_revision, 3);
    let (again, replayed) = repo
        .create_or_find(&user, new_run("client-1"))
        .await
        .unwrap();
    assert!(replayed);
    assert_eq!(again.run.id, created.run.id);
    let conflict = repo
        .create_or_find(
            &user,
            NewCosimRun {
                config_sha256: "b".repeat(64),
                ..new_run("client-1")
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        conflict,
        zjudss::db::repositories::RepoError::IdempotencyConflict
    ));

    repo.mark_running(&user, created.run.id, 20).await.unwrap();
    let running = repo.find(&user, created.run.id).await.unwrap();
    assert_eq!(running.run.status, "running");
    assert_eq!(running.run.started_at_ms, Some(20));

    let datasets = vec![NewCosimDataset {
        dataset: "bus_voltage".into(),
        file_name: "bus_voltage.parquet".into(),
        schema_json: "[]".into(),
        schema_hash: "c".repeat(64),
        row_count: 10,
        size_bytes: 100,
        sha256: "d".repeat(64),
    }];
    let succeeded = repo
        .succeed(&user, created.run.id, "{\"run\":1}", datasets, 30)
        .await
        .unwrap();
    assert_eq!(succeeded.run.status, "succeeded");
    assert_eq!(succeeded.run.finished_at_ms, Some(30));
    assert_eq!(succeeded.datasets.len(), 1);
    assert_eq!(succeeded.datasets[0].row_count, 10);

    let listed = repo.list_for_study(&user, 1).await.unwrap();
    assert_eq!(listed.len(), 1);
    let foreign = repo
        .find(&UserId("u2".into()), created.run.id)
        .await
        .unwrap_err();
    assert!(matches!(
        foreign,
        zjudss::db::repositories::RepoError::NotFound
    ));
}

#[tokio::test]
async fn cancel_is_terminal_and_guards_state() {
    let (_root, repo) = setup().await;
    let user = UserId("u1".into());
    let (created, _) = repo
        .create_or_find(&user, new_run("client-2"))
        .await
        .unwrap();
    repo.cancel(&user, created.run.id, 15).await.unwrap();
    let cancelled = repo.find(&user, created.run.id).await.unwrap();
    assert_eq!(cancelled.run.status, "cancelled");
    let error = repo.cancel(&user, created.run.id, 16).await.unwrap_err();
    assert!(matches!(
        error,
        zjudss::db::repositories::RepoError::InvalidState(_)
    ));
}

#[tokio::test]
async fn cancelled_run_cannot_publish_or_change_terminal_state() {
    let (_root, repo) = setup().await;
    let user = UserId("u1".into());
    let (run, _) = repo
        .create_or_find(&user, new_run("terminal-cancel"))
        .await
        .unwrap();
    repo.cancel(&user, run.run.id, 20).await.unwrap();
    assert!(
        repo.succeed(&user, run.run.id, "{}", Vec::new(), 30)
            .await
            .is_err()
    );
    assert!(repo.fail(&user, run.run.id, "{}", 40).await.is_err());
    assert!(repo.mark_running(&user, run.run.id, 50).await.is_err());
    assert!(repo.set_stage(&user, run.run.id, "running").await.is_err());
    let stored = repo.find(&user, run.run.id).await.unwrap();
    assert_eq!(stored.run.status, "cancelled");
    assert_eq!(stored.run.finished_at_ms, Some(20));
    assert!(stored.datasets.is_empty());
}

#[tokio::test]
async fn succeeded_run_cannot_fail_or_cancel() {
    let (_root, repo) = setup().await;
    let user = UserId("u1".into());
    let (run, _) = repo
        .create_or_find(&user, new_run("terminal-success"))
        .await
        .unwrap();
    repo.mark_running(&user, run.run.id, 15).await.unwrap();
    repo.succeed(&user, run.run.id, "{}", Vec::new(), 20)
        .await
        .unwrap();
    assert!(repo.fail(&user, run.run.id, "{}", 30).await.is_err());
    assert!(repo.cancel(&user, run.run.id, 40).await.is_err());
    assert_eq!(
        repo.find(&user, run.run.id).await.unwrap().run.status,
        "succeeded"
    );
}

#[tokio::test]
async fn restart_terminates_queued_cosim_runs() {
    let (root, repo) = setup().await;
    let user = UserId("u1".into());
    let (run, _) = repo
        .create_or_find(&user, new_run("restart"))
        .await
        .unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runs.db").display()
    ))
    .unwrap();
    zjudss::db::recover_interrupted_runs(&mut pool.get().unwrap(), 99).unwrap();
    let stored = repo.find(&user, run.run.id).await.unwrap();
    assert_eq!(stored.run.status, "failed");
    assert_eq!(stored.run.finished_at_ms, Some(99));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&stored.run.error_json.unwrap()).unwrap()["code"],
        "service_restarted"
    );
}

#[tokio::test]
async fn accepted_run_holds_frozen_resource_after_source_deletion() {
    use diesel::prelude::*;
    let (root, repo) = setup().await;
    let user = UserId("u1".into());
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runs.db").display()
    ))
    .unwrap();
    pool.get().unwrap().batch_execute(r#"
        INSERT INTO artifacts(id,sha256,size_bytes,storage_path,format,created_at_ms) VALUES(1,'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',10,'objects/a','parquet',1);
        INSERT INTO storage_scope_artifacts(storage_scope_id,artifact_id,ref_count,created_at_ms) VALUES(1,1,1,1);
        UPDATE storage_scopes SET used_artifacts=1,used_bytes=10 WHERE id=1;
        INSERT INTO data_resources(id,session_id,display_name,alias,normalized_alias,status,source_kind,normalized_artifact_id,schema_json,schema_hash,row_count,lineage_json,created_at_ms,updated_at_ms)
          VALUES('curve',1,'曲线','curve','curve','live','upload',1,'[]','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1,'{}',1,1);
        UPDATE cosim_studies SET config_json='{"federates":[],"dataBindings":[{"resourceId":"curve","inputName":"scenario.distribution_load_multiplier","contentHash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}' WHERE id=1;
    "#).unwrap();
    let (run, _) = repo
        .create_or_find(&user, new_run("frozen-input"))
        .await
        .unwrap();
    let impact = zjudss::db::repositories::DataResourceRepo::new(pool.clone())
        .deletion_impact(&user, "curve")
        .await
        .unwrap();
    assert_eq!(
        impact.frozen_reference_count, 1,
        "删除影响应解释联仿独立保留输入"
    );
    pool.get().unwrap().batch_execute("UPDATE data_resources SET normalized_artifact_id=NULL,status='deleted',deleted_at_ms=20 WHERE id='curve';").unwrap();
    zjudss::db::repositories::ArtifactRepo::new(pool.clone())
        .release(1, 1, 20)
        .await
        .unwrap();
    #[derive(QueryableByName)]
    struct Count {
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        ref_count: i64,
    }
    let held = diesel::sql_query(
        "SELECT ref_count FROM storage_scope_artifacts WHERE storage_scope_id=1 AND artifact_id=1",
    )
    .get_result::<Count>(&mut pool.get().unwrap())
    .optional()
    .unwrap();
    assert_eq!(
        held.map(|row| row.ref_count),
        Some(1),
        "排队任务必须独立持有输入"
    );
    let stored = repo.find(&user, run.run.id).await.unwrap();
    assert_eq!(stored.run.status, "queued");
}

#[tokio::test]
async fn session_deletion_counts_and_removes_cosim_runs() {
    let (root, repo) = setup().await;
    let user = UserId("u1".into());
    let (run, _) = repo
        .create_or_find(&user, new_run("session-delete"))
        .await
        .unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runs.db").display()
    ))
    .unwrap();
    let sessions = zjudss::db::repositories::SessionRepo::new(pool.clone());
    let impact = sessions
        .preview_deletion(&user, 1, "e".repeat(64), 100, 20)
        .await
        .unwrap();
    assert_eq!(impact.run_count, 1, "删除影响必须包含联仿运行");
    sessions.delete(&user, 1).await.unwrap();
    use diesel::prelude::*;
    let count = zjudss::db::schema::cosim_runs::table
        .count()
        .get_result::<i64>(&mut pool.get().unwrap())
        .unwrap();
    assert_eq!(count, 0);
    assert!(repo.find(&user, run.run.id).await.is_err());
}

#[tokio::test]
async fn restart_cleans_interrupted_private_work_tree() {
    let (root, repo) = setup().await;
    let user = UserId("u1".into());
    let work = root
        .path()
        .join("cosim-runs")
        .join(format!("run-{}", "a".repeat(48)));
    std::fs::create_dir_all(work.join("result")).unwrap();
    std::fs::write(work.join("result/partial.parquet"), b"partial").unwrap();
    let mut input = new_run("restart-files");
    input.work_dir = work.to_string_lossy().to_string();
    repo.create_or_find(&user, input).await.unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runs.db").display()
    ))
    .unwrap();
    zjudss::db::recover_interrupted_runs(&mut pool.get().unwrap(), 99).unwrap();
    assert!(!work.exists(), "重启应回收未发布的私有结果和输入");
}

#[tokio::test]
async fn restart_preserves_legacy_success_but_session_deletion_reclaims_owned_work_tree() {
    let (root, repo) = setup().await;
    let user = UserId("u1".into());
    let work = root.path().join("cosim-runs/1-r3-1700000000-42");
    std::fs::create_dir_all(work.join("result")).unwrap();
    std::fs::write(work.join("result/legacy.parquet"), b"legacy-success").unwrap();
    let mut input = new_run("legacy-work");
    input.work_dir = work.to_string_lossy().to_string();
    let (run, _) = repo.create_or_find(&user, input).await.unwrap();
    repo.mark_running(&user, run.run.id, 15).await.unwrap();
    repo.succeed(&user, run.run.id, "{}", Vec::new(), 20)
        .await
        .unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runs.db").display()
    ))
    .unwrap();
    zjudss::db::recover_interrupted_runs(&mut pool.get().unwrap(), 30).unwrap();
    assert_eq!(
        std::fs::read(work.join("result/legacy.parquet")).unwrap(),
        b"legacy-success"
    );
    zjudss::db::repositories::SessionRepo::new(pool)
        .delete(&user, 1)
        .await
        .unwrap();
    assert!(
        !work.exists(),
        "明确删除会话后应回收其数据库记录指向的旧版工作目录"
    );
}

fn seed_frozen_source(pool: &zjudss::db::DbPool) {
    pool.get()
        .unwrap()
        .batch_execute(
            r#"
        INSERT INTO artifacts(id,sha256,size_bytes,storage_path,format,created_at_ms)
          VALUES(1,hex(zeroblob(32)),10,'objects/source','parquet',1);
        INSERT INTO storage_scope_artifacts(storage_scope_id,artifact_id,ref_count,created_at_ms)
          VALUES(1,1,1,1);
        UPDATE storage_scopes SET used_artifacts=1,used_bytes=10 WHERE id=1;
    "#,
        )
        .unwrap();
}

#[tokio::test]
async fn source_model_deleted_before_acceptance_is_rejected_without_creating_a_run() {
    use diesel::prelude::*;
    use zjudss::db::repositories::VersionRepo;
    let (root, repo) = setup().await;
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runs.db").display()
    ))
    .unwrap();
    seed_frozen_source(&pool);
    pool.get().unwrap().batch_execute(r#"
        INSERT INTO workspaces(id,session_id,created_at_ms,updated_at_ms) VALUES(1,1,1,1);
        INSERT INTO model_versions(id,workspace_id,description,content_hash,source_summary_json,engine_contract_version,created_at_ms)
          VALUES(1,1,'模型',hex(zeroblob(32)),'{}','contract',1);
        INSERT INTO model_dataframes(version_id,table_name,artifact_id,schema_json,row_count,content_hash,created_at_ms)
          VALUES(1,'bus',1,'[]',1,hex(zeroblob(32)),1);
        UPDATE cosim_studies SET config_json='{"federates":[{"federateId":"dn","modelVersionId":1}],"dataBindings":[]}' WHERE id=1;
    "#).unwrap();
    let user = UserId("u1".into());
    let versions = VersionRepo::new(pool.clone());
    versions
        .preview_deletion(&user, 1, "e".repeat(64), 100, 10)
        .await
        .unwrap();
    versions
        .delete_version(&user, 1, "e".repeat(64), 20)
        .await
        .unwrap();
    assert!(
        repo.create_or_find(&user, new_run("deleted-model"))
            .await
            .is_err(),
        "确认后但接受前删除的模型不得作为空网络被接受"
    );
    assert_eq!(
        zjudss::db::schema::cosim_runs::table
            .count()
            .get_result::<i64>(&mut pool.get().unwrap())
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn deleting_a_run_removes_its_resource_frozen_reference_from_deletion_impact() {
    use zjudss::db::repositories::DataResourceRepo;
    let (root, repo) = setup().await;
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("runs.db").display()
    ))
    .unwrap();
    seed_frozen_source(&pool);
    pool.get().unwrap().batch_execute(r#"
        INSERT INTO data_resources(id,session_id,display_name,alias,normalized_alias,status,source_kind,normalized_artifact_id,schema_json,schema_hash,row_count,lineage_json,created_at_ms,updated_at_ms)
          VALUES('curve',1,'曲线','curve','curve','live','upload',1,'[]',hex(zeroblob(32)),1,'{}',1,1);
        UPDATE cosim_studies SET config_json='{"federates":[],"dataBindings":[{"resourceId":"curve","inputName":"scenario.distribution_load_multiplier"}]}' WHERE id=1;
    "#).unwrap();
    let user = UserId("u1".into());
    let (run, _) = repo
        .create_or_find(&user, new_run("released-input"))
        .await
        .unwrap();
    let resources = DataResourceRepo::new(pool.clone());
    assert_eq!(
        resources
            .deletion_impact(&user, "curve")
            .await
            .unwrap()
            .frozen_reference_count,
        1
    );
    repo.cancel(&user, run.run.id, 20).await.unwrap();
    repo.preview_deletion(&user, run.run.id, "d".repeat(64), 100, 21)
        .await
        .unwrap();
    repo.delete_run(&user, run.run.id, "d".repeat(64), 22)
        .await
        .unwrap();
    assert_eq!(
        resources
            .deletion_impact(&user, "curve")
            .await
            .unwrap()
            .frozen_reference_count,
        0,
        "已 tombstone 运行不再持有冻结输入，删除影响不得继续计数"
    );
}
