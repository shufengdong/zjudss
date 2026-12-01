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
