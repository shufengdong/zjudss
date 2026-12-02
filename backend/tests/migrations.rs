//! V5 `result_datasets` cosim producer 迁移的 up/down、回填和既有行保留回归。

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sql_types::{Integer, Nullable, Text};
use diesel_migrations::MigrationHarness;
use zjudss::db::MIGRATIONS;

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = Integer)]
    count: i32,
}

#[derive(QueryableByName)]
struct IntValue {
    #[diesel(sql_type = Integer)]
    value: i32,
}

#[derive(QueryableByName)]
struct OptionalInt {
    #[diesel(sql_type = Nullable<Integer>)]
    value: Option<i32>,
}

#[derive(QueryableByName)]
struct TextValue {
    #[diesel(sql_type = Text)]
    value: String,
}

fn database() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    connection.batch_execute("PRAGMA foreign_keys=ON").unwrap();
    connection.run_pending_migrations(MIGRATIONS).unwrap();
    connection
}

fn revert_to(connection: &mut SqliteConnection, version: &str) {
    while connection
        .applied_migrations()
        .unwrap()
        .iter()
        .any(|applied| applied.to_string().as_str() > version)
    {
        connection.revert_last_migration(MIGRATIONS).unwrap();
    }
}

fn count(connection: &mut SqliteConnection, sql: &str) -> i32 {
    diesel::sql_query(sql)
        .get_result::<Count>(connection)
        .unwrap()
        .count
}

fn seed_pre_cosim_migration_data(connection: &mut SqliteConnection) {
    connection
        .batch_execute(
            r#"
            INSERT INTO storage_scopes(id,kind,scope_key,created_at_ms) VALUES(1,'user','u1',1);
            INSERT INTO users(id,name,password_hash,storage_scope_id,created_at_ms)
              VALUES('u1','User','x',1,1);
            INSERT INTO sessions(id,title,created_at_ms,updated_at_ms,user_id)
              VALUES(1,'session',1,1,'u1');
            INSERT INTO artifacts(id,sha256,size_bytes,storage_path,format,created_at_ms)
              VALUES(1,hex(randomblob(32)),10,'objects/run.parquet','parquet',1),
                    (2,hex(randomblob(32)),20,'objects/cosim.parquet','parquet',1);
            INSERT INTO simulation_runs(
              id,session_id,client_run_id,status,stage,engine_contract_version,
              agent_skill_refs_json,run_kind,input_snapshot_json,created_at_ms
            ) VALUES(1,1,'run-1','succeeded','completed','contract','[]','managed','{}',1);
            INSERT INTO result_datasets(
              id,run_id,artifact_id,result_name,schema_json,schema_hash,
              row_count,size_bytes,created_at_ms
            ) VALUES(1,1,1,'bus_voltage','{}',hex(randomblob(32)),1,10,1);
            INSERT INTO cosim_studies(
              id,session_id,template_case_id,helics_snapshot_id,status,revision,
              intent_json,config_json,created_at_ms,updated_at_ms
            ) VALUES(1,1,'template','snapshot','confirmed',1,'{}','{}',1,1);
            INSERT INTO cosim_runs(
              id,session_id,study_id,study_revision,client_run_id,status,stage,
              helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,created_at_ms
            ) VALUES(1,1,1,1,'cosim-1','succeeded','completed','snapshot',
              hex(randomblob(32)),'work','result','report',1);
            INSERT INTO cosim_result_datasets(
              id,run_id,dataset,file_name,schema_json,schema_hash,row_count,
              size_bytes,sha256,created_at_ms,artifact_id
            ) VALUES(1,1,'bus_voltage','bus_voltage.parquet','{}',hex(randomblob(32)),
              2,20,hex(randomblob(32)),1,2);
            "#,
        )
        .unwrap();
}

#[test]
fn result_datasets_cosim_migration_preserves_run_rows_and_backfills_artifacts() {
    let mut connection = database();
    revert_to(&mut connection, "00000000000006");
    seed_pre_cosim_migration_data(&mut connection);

    connection.run_pending_migrations(MIGRATIONS).unwrap();

    let run_row = diesel::sql_query(
        "SELECT count(*) count FROM result_datasets WHERE run_id=1 AND result_name='bus_voltage'",
    )
    .get_result::<Count>(&mut connection)
    .unwrap();
    assert_eq!(run_row.count, 1);
    let cosim_row = diesel::sql_query(
        "SELECT count(*) count FROM result_datasets WHERE cosim_run_id=1 AND result_name='bus_voltage'",
    )
    .get_result::<Count>(&mut connection)
    .unwrap();
    assert_eq!(cosim_row.count, 1);
    let dataset_id = diesel::sql_query(
        "SELECT id value FROM result_datasets WHERE cosim_run_id=1 AND result_name='bus_voltage'",
    )
    .get_result::<IntValue>(&mut connection)
    .unwrap()
    .value;
    let linked = diesel::sql_query(
        "SELECT result_dataset_id value FROM cosim_result_datasets WHERE dataset='bus_voltage'",
    )
    .get_result::<OptionalInt>(&mut connection)
    .unwrap()
    .value;
    assert_eq!(linked, Some(dataset_id));
    let source = diesel::sql_query(
        "SELECT session_id value FROM result_dataset_sources WHERE dataset_id=?1",
    )
    .bind::<Integer, _>(dataset_id)
    .get_result::<IntValue>(&mut connection)
    .unwrap();
    assert_eq!(source.value, 1);
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_foreign_key_check"
        ),
        0
    );

    revert_to(&mut connection, "00000000000006");
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM result_datasets"
        ),
        1,
        "down 只移除 cosim 结果，保留普通 run 结果"
    );
    assert!(
        diesel::sql_query("SELECT result_dataset_id value FROM cosim_result_datasets")
            .load::<OptionalInt>(&mut connection)
            .is_err(),
        "down 必须移除 result_dataset_id 列"
    );
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_foreign_key_check"
        ),
        0
    );

    connection.run_pending_migrations(MIGRATIONS).unwrap();
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM result_datasets WHERE cosim_run_id=1"
        ),
        1,
        "重新 up 后从仍带 artifact 的旧 cosim 行回填"
    );
    let name =
        diesel::sql_query("SELECT result_name value FROM result_datasets WHERE cosim_run_id=1")
            .get_result::<TextValue>(&mut connection)
            .unwrap();
    assert_eq!(name.value, "bus_voltage");
}

#[test]
fn cosim_run_deletion_migration_adds_tombstone_and_preview_state() {
    let mut connection = database();
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_table_info('cosim_runs') WHERE name IN ('deleted_at_ms','tombstone_json')"
        ),
        2
    );
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM sqlite_master WHERE type='table' AND name='cosim_run_deletion_previews'"
        ),
        1
    );
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_table_info('cosim_result_datasets') WHERE name='deleted_at_ms'"
        ),
        1
    );
    revert_to(&mut connection, "00000000000008");
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_table_info('cosim_runs') WHERE name IN ('deleted_at_ms','tombstone_json')"
        ),
        0
    );
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM sqlite_master WHERE type='table' AND name='cosim_run_deletion_previews'"
        ),
        0
    );
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_table_info('cosim_result_datasets') WHERE name='deleted_at_ms'"
        ),
        0
    );
    connection.run_pending_migrations(MIGRATIONS).unwrap();
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_table_info('cosim_runs') WHERE name IN ('deleted_at_ms','tombstone_json')"
        ),
        2
    );
}

#[test]
fn comparison_dataset_pair_migration_preserves_run_rows_and_removes_dataset_rows_on_down() {
    let mut connection = database();
    revert_to(&mut connection, "00000000000007");
    connection
        .batch_execute(
            r#"
            INSERT INTO storage_scopes(id,kind,scope_key,created_at_ms) VALUES(1,'user','u1',1);
            INSERT INTO users(id,name,password_hash,storage_scope_id,created_at_ms)
              VALUES('u1','User','x',1,1);
            INSERT INTO sessions(id,title,created_at_ms,updated_at_ms,user_id)
              VALUES(1,'session',1,1,'u1');
            INSERT INTO artifacts(id,sha256,size_bytes,storage_path,format,created_at_ms)
              VALUES(1,hex(randomblob(32)),10,'objects/a.parquet','parquet',1),
                    (2,hex(randomblob(32)),10,'objects/b.parquet','parquet',1),
                    (3,hex(randomblob(32)),10,'objects/c.parquet','parquet',1);
            INSERT INTO simulation_runs(
              id,session_id,client_run_id,status,stage,engine_contract_version,
              agent_skill_refs_json,run_kind,input_snapshot_json,created_at_ms
            ) VALUES(1,1,'run-1','succeeded','completed','contract','[]','managed','{}',1),
                    (2,1,'run-2','succeeded','completed','contract','[]','managed','{}',1);
            INSERT INTO result_datasets(
              id,run_id,artifact_id,result_name,schema_json,schema_hash,
              row_count,size_bytes,created_at_ms
            ) VALUES(1,1,1,'bus_voltage','{}',hex(randomblob(32)),1,10,1),
                    (2,2,2,'bus_voltage','{}',hex(randomblob(32)),1,10,1);
            INSERT INTO engine_resource_snapshots(
              id,engine_contract_version,catalog_hash,functions_schema_version,
              study_facades_schema_version,case_projections_schema_version,
              dataframes_schema_version,dtype_grammar_version,is_current,
              snapshot_json,created_at_ms
            ) VALUES('ers', 'contract', hex(randomblob(32)),1,1,1,1,1,0,'{}',1);
            INSERT INTO result_analysis_runs(
              id,session_id,intent_json,script_artifact_id,status,stage,
              agent_bundle_version,agent_skill_refs_json,engine_contract_version,
              engine_resource_snapshot_id,created_at_ms
            ) VALUES(1,1,'{}',3,'succeeded','completed','v5','[]','contract','ers',1),
                    (2,1,'{}',3,'succeeded','completed','v5','[]','contract','ers',1);
            INSERT INTO run_comparisons(
              id,session_id,baseline_run_id,candidate_run_id,
              baseline_snapshot_json,candidate_snapshot_json,compatibility_json,
              analysis_run_id,created_at_ms
            ) VALUES(1,1,1,2,'{}','{}','{}',1,1);
            "#,
        )
        .unwrap();

    connection.run_pending_migrations(MIGRATIONS).unwrap();

    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM run_comparisons WHERE baseline_run_id=1 AND candidate_run_id=2 AND baseline_dataset_id IS NULL AND candidate_dataset_id IS NULL"
        ),
        1,
        "up 保留既有 run-based 比较"
    );
    diesel::sql_query(
        "INSERT INTO run_comparisons(
           session_id,baseline_dataset_id,candidate_dataset_id,
           baseline_snapshot_json,candidate_snapshot_json,compatibility_json,
           analysis_run_id,created_at_ms
         ) VALUES(1,1,2,'{}','{}','{}',2,1)",
    )
    .execute(&mut connection)
    .unwrap();
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM run_comparisons WHERE baseline_dataset_id=1 AND candidate_dataset_id=2"
        ),
        1
    );

    revert_to(&mut connection, "00000000000007");
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM run_comparisons"
        ),
        1,
        "down 移除 dataset-pair 比较并保留 run-based 比较"
    );
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_foreign_key_check"
        ),
        0
    );

    connection.run_pending_migrations(MIGRATIONS).unwrap();
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM run_comparisons WHERE baseline_run_id=1"
        ),
        1,
        "重新 up 后 run-based 比较仍可读"
    );
}

#[tokio::test]
async fn cosim_audit_cleanup_migration_repairs_deleted_refs_and_preserves_live_blobs() {
    use std::io::Cursor;
    use zjudss::application::{ArtifactMetadata, ArtifactService};
    use zjudss::db::repositories::{ArtifactRepo, StorageScopeRepo};
    use zjudss::storage::{ArtifactStore, StageLimits};

    let root = tempfile::tempdir().unwrap();
    let pool = zjudss::db::establish_pool(&format!(
        "sqlite://{}",
        root.path().join("migration.db").display()
    ))
    .unwrap();
    {
        let mut connection = pool.get().unwrap();
        connection.run_pending_migrations(MIGRATIONS).unwrap();
        revert_to(&mut connection, "00000000000009");
        connection
            .batch_execute(
                r#"
            INSERT INTO storage_scopes(id,kind,scope_key,created_at_ms) VALUES(1,'user','u1',1);
            INSERT INTO users(id,name,password_hash,storage_scope_id,created_at_ms)
              VALUES('u1','User','x',1,1);
            INSERT INTO sessions(id,title,created_at_ms,updated_at_ms,user_id)
              VALUES(1,'session',1,1,'u1');
            INSERT INTO cosim_studies(
              id,session_id,template_case_id,helics_snapshot_id,status,revision,
              intent_json,config_json,created_at_ms,updated_at_ms
            ) VALUES(1,1,'template','snapshot','confirmed',1,'{}','{}',1,1);
            INSERT INTO cosim_runs(
              id,session_id,study_id,study_revision,client_run_id,status,stage,
              helics_snapshot_id,config_sha256,work_dir,result_dir,report_dir,created_at_ms,
              deleted_at_ms,tombstone_json
            ) VALUES(1,1,1,1,'live-run','succeeded','completed','snapshot',
              hex(zeroblob(32)),'work','result','report',1,NULL,NULL),
              (2,1,1,1,'deleted-run','succeeded','completed','snapshot',
              hex(zeroblob(32)),'work','result','report',1,12,'{}');
        "#,
            )
            .unwrap();
    }
    let service = ArtifactService::new(
        ArtifactStore::new(root.path().to_path_buf()).unwrap(),
        ArtifactRepo::new(pool.clone()),
        StorageScopeRepo::new(pool.clone(), Default::default()),
    );
    let mut artifacts = Vec::new();
    for index in 1..=5 {
        let staged = service
            .store()
            .stage(Cursor::new([index]), StageLimits::default())
            .unwrap();
        artifacts.push(
            service
                .commit(
                    1,
                    staged,
                    ArtifactMetadata {
                        format: "bin".into(),
                        media_type: None,
                    },
                )
                .await
                .unwrap(),
        );
    }
    {
        let mut connection = pool.get().unwrap();
        diesel::sql_query(
            r#"
            INSERT INTO result_datasets(
              id,cosim_run_id,artifact_id,result_name,schema_json,schema_hash,
              row_count,size_bytes,created_at_ms,deleted_at_ms,tombstone_json
            ) VALUES(3,1,NULL,'deleted-dataset','{}',hex(zeroblob(32)),1,1,1,13,'{}'),
              (4,1,?1,'live-dataset','{}',hex(zeroblob(32)),1,1,1,NULL,NULL)
        "#,
        )
        .bind::<Integer, _>(artifacts[3].id)
        .execute(&mut connection)
        .unwrap();
        for (index, artifact) in artifacts.iter().enumerate() {
            // Three historical deletion shapes and two independently live audit shapes.
            let id = index as i32 + 1;
            diesel::sql_query(
                r#"
                INSERT INTO cosim_result_datasets(
                  id,run_id,dataset,file_name,schema_json,schema_hash,row_count,
                  size_bytes,sha256,created_at_ms,artifact_id,result_dataset_id,deleted_at_ms
                ) VALUES(?1,?2,?3,'result.bin','{}',hex(zeroblob(32)),1,1,?4,1,?5,?6,?7)
            "#,
            )
            .bind::<Integer, _>(id)
            .bind::<Integer, _>(if id == 2 { 2 } else { 1 })
            .bind::<Text, _>(format!("result-{id}"))
            .bind::<Text, _>(&artifact.sha256)
            .bind::<Integer, _>(artifact.id)
            .bind::<Nullable<Integer>, _>(match id {
                3 | 4 => Some(id),
                _ => None,
            })
            .bind::<Nullable<diesel::sql_types::BigInt>, _>((id == 1).then_some(11_i64))
            .execute(&mut connection)
            .unwrap();
        }
    }
    for artifact in &artifacts[..3] {
        service.release(1, artifact.id).await.unwrap();
    }
    let before = service.get_usage(1).await.unwrap();
    assert_eq!(before.used_artifacts, 2);
    // 本用例只验证迁移 10；后续旧结果索引迁移由独立回归覆盖。
    pool.get().unwrap().run_next_migration(MIGRATIONS).unwrap();
    let report = service
        .collect_unreferenced()
        .await
        .expect("升级前已删除的联仿审计外键不得阻塞启动 GC");
    assert_eq!(report.removed_artifacts, 3);
    assert_eq!(report.failed_blobs, 0);
    let after = service.get_usage(1).await.unwrap();
    assert_eq!(after.used_artifacts, before.used_artifacts);
    assert_eq!(after.used_bytes, before.used_bytes);
    for (artifact, expected) in artifacts[3..].iter().zip([vec![4], vec![5]]) {
        let mut file = service.open_owned(1, artifact.id).await.unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut bytes).unwrap();
        assert_eq!(bytes, expected);
    }
    let mut connection = pool.get().unwrap();
    use zjudss::db::schema::cosim_result_datasets as audit;
    let rows = audit::table
        .order(audit::id)
        .load::<zjudss::db::models::CosimResultDatasetRecord>(&mut connection)
        .unwrap();
    assert_eq!(rows.len(), 5);
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row.sha256, artifacts[index].sha256);
        assert_eq!(
            row.artifact_id,
            if index < 3 {
                None
            } else {
                Some(artifacts[index].id)
            }
        );
        assert_eq!(
            row.result_dataset_id,
            [None, None, Some(3), Some(4), None][index]
        );
        assert_eq!(row.deleted_at_ms, [Some(11), None, None, None, None][index]);
    }
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM pragma_foreign_key_check"
        ),
        0
    );
    // The data-only down migration must never resurrect a reclaimed artifact pointer.
    revert_to(&mut connection, "00000000000009");
    assert_eq!(
        count(
            &mut connection,
            "SELECT count(*) count FROM cosim_result_datasets WHERE artifact_id IS NULL"
        ),
        3
    );
    connection.run_pending_migrations(MIGRATIONS).unwrap();
    drop(connection);
    assert_eq!(
        service
            .collect_unreferenced()
            .await
            .unwrap()
            .removed_artifacts,
        0
    );
}
