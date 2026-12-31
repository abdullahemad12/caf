use async_trait::async_trait;
use observability::error::CafError;
use sqlx::postgres::PgPoolOptions;
use std::{
    path::PathBuf,
    process::Command,
    sync::Mutex,
    time::{Duration, UNIX_EPOCH},
};
use testcontainers_modules::{
    postgres::Postgres,
    testcontainers::{ContainerAsync, ImageExt, runners::AsyncRunner},
};
use tokio::sync::OnceCell;
use uuid::Uuid;

use crate::data_access::{
    DataAccess, FindSpecificPackageMetadataArgs, PackageMetadata, PostgresDataAccess,
};

static SHARED_CONTAINER: OnceCell<ContainerAsync<Postgres>> = OnceCell::const_new();

async fn container() -> &'static ContainerAsync<Postgres> {
    SHARED_CONTAINER
        .get_or_init(|| async {
            Postgres::default()
                .with_tag("16-alpine")
                .configure_image(|pg| pg.with_db_name("postgres"))
                .start()
                .await
                .expect("start shared postgres container")
        })
        .await
}

pub struct TestDbContainer {
    admin_url: String,
    db_name: String,
    pub postgres_dao: PostgresDataAccess,
}

const POSTGRES_DB_PORT: u16 = 5432;
impl TestDbContainer {
    pub async fn create_fresh() -> Self {
        let endpoint = container()
            .await
            .get_endpoint(POSTGRES_DB_PORT)
            .await
            .unwrap();

        let admin_url = format!("postgres://postgres:postgres@{endpoint}/postgres?sslmode=disable");
        let db_name = format!("test_{}", Uuid::new_v4().simple());
        let url = format!("postgres://postgres:postgres@{endpoint}/{db_name}?sslmode=disable");

        let admin_pool = PgPoolOptions::new()
            .max_connections(1)
            .connect(&admin_url)
            .await
            .expect("connect to admin postgres");

        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{db_name}\""
        )))
        .execute(&admin_pool)
        .await
        .expect("create isolated test database");

        admin_pool.close().await;

        let pool = PgPoolOptions::new()
            .max_connections(5)
            .connect(&url)
            .await
            .expect("connect to migrated test database");

        sqlx::query("CREATE SCHEMA IF NOT EXISTS caf")
            .execute(&pool)
            .await
            .expect("unable to create the 'caf' schema");

        run_dbmate_migrations(&url);

        let postgres_dao = PostgresDataAccess::new(pool);
        Self {
            admin_url,
            db_name,
            postgres_dao,
        }
    }
}

impl Drop for TestDbContainer {
    fn drop(&mut self) {
        let admin_url = self.admin_url.clone();
        let db_name = self.db_name.clone();

        println!("I executed");
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();

            if let Ok(rt) = rt {
                rt.block_on(async move {
                    if let Ok(admin_pool) = PgPoolOptions::new()
                        .max_connections(1)
                        .connect(&admin_url)
                        .await
                    {
                        let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                            "DROP DATABASE IF EXISTS \"{db_name}\" WITH (FORCE)"
                        )))
                        .execute(&admin_pool)
                        .await;
                        admin_pool.close().await;
                    }
                });
            }
        })
        .join();
    }
}

fn run_dbmate_migrations(database_url: &str) {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let migrations_dir = manifest_dir.join("db_migrations");

    let status = Command::new("dbmate")
        .current_dir(&manifest_dir)
        .args([
            "--url",
            database_url,
            "--migrations-dir",
            migrations_dir.to_str().expect("valid migrations path"),
            "--no-dump-schema",
            "up",
        ])
        .status()
        .expect("failed to execute dbmate; ensure it is installed and on PATH");

    assert!(status.success(), "dbmate up failed with status: {status}");
}

pub fn fixture_package_metadata(mutate: impl FnOnce(&mut PackageMetadata)) -> PackageMetadata {
    let mut pkg = PackageMetadata {
        name: "caf".to_string(),
        arch: "x86".to_string(),
        version: "7.0".to_string(),
        os: "linux".to_string(),
        sha256: "hash1".to_string(),
        created_at: UNIX_EPOCH + Duration::from_secs(1_748_781_000),
    };

    mutate(&mut pkg);

    pkg
}

pub struct MockDataAccess {
    pub captured_find_specific_metadata_args: Mutex<Vec<FindSpecificPackageMetadataArgs>>,
}

impl MockDataAccess {
    pub fn new() -> Self {
        MockDataAccess {
            captured_find_specific_metadata_args: Mutex::new(vec![]),
        }
    }
}

#[async_trait]
impl DataAccess for MockDataAccess {
    async fn find_specific_package_metadata(
        &self,
        args: FindSpecificPackageMetadataArgs,
    ) -> Result<PackageMetadata, CafError> {
        self.captured_find_specific_metadata_args
            .lock()
            .unwrap()
            .push(args);

        Ok(fixture_package_metadata(|_| {}))
    }
}
