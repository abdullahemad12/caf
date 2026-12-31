use observability::error::{CafError, WrapErrorInResult};
use sqlx::{Pool, Postgres, Row, postgres::PgPoolOptions, types::time::OffsetDateTime};
use std::{
    env,
    time::{Duration, SystemTime},
};

use async_trait::async_trait;

const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_NUM_CONNECTIONS: u32 = 6;
const MIN_NUM_CONNECTIONS: u32 = 1;

pub struct FindSpecificPackageMetadataArgs {
    pub name: String,
    pub version: String,
    pub os: String,
    pub arch: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackageMetadata {
    pub name: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub sha256: String,
    pub created_at: SystemTime,
}

#[async_trait]
pub trait DataAccess: Send + Sync {
    async fn find_specific_package_metadata(
        &self,
        args: FindSpecificPackageMetadataArgs,
    ) -> Result<PackageMetadata, CafError>;
}

pub async fn new_data_access_object() -> Result<impl DataAccess, CafError> {
    let pool = PgPoolOptions::new()
        .min_connections(MIN_NUM_CONNECTIONS)
        .max_connections(MAX_NUM_CONNECTIONS)
        .idle_timeout(IDLE_TIMEOUT)
        .connect(
            &env::var("POSTGRES_CONNECTION_STRING")
                .wrap_err("missing postgres connection string")?
                .to_string(),
        )
        .await
        .wrap_err("unable to parse the connection string")?;

    Ok(PostgresDataAccess::new(pool))
}

pub struct PostgresDataAccess {
    pool: Pool<Postgres>,
}

impl PostgresDataAccess {
    pub fn new(pool: Pool<Postgres>) -> Self {
        Self { pool }
    }
}

impl Drop for PostgresDataAccess {
    fn drop(&mut self) {
        let Some(pool) = self.pool.try_acquire() else {
            return;
        };

        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();

            if let Ok(rt) = rt {
                rt.block_on(async move {
                    pool.close()
                        .await
                        .expect("unable to close the postgres pool")
                })
            }
        });
    }
}

#[async_trait]
impl DataAccess for PostgresDataAccess {
    async fn find_specific_package_metadata(
        &self,
        FindSpecificPackageMetadataArgs {
            name,
            version,
            os,
            arch,
        }: FindSpecificPackageMetadataArgs,
    ) -> Result<PackageMetadata, CafError> {
        let col_name = "name";
        let col_version = "version";
        let col_os = "os";
        let col_arch = "arch";
        let col_sha256 = "sha256";
        let col_created_at = "created_at";

        let query = "
            SELECT
                name,
                version,
                os,
                arch,
                sha256,
                created_at
            FROM
                caf.packages
            WHERE
                name = $1
            AND
                version = $2
            AND
                os = $3
            AND
                arch = $4
        ";

        let row = sqlx::query(query)
            .bind(name)
            .bind(version)
            .bind(os)
            .bind(arch)
            .fetch_one(&self.pool)
            .await
            .wrap_err("unable to query package metadata row")?;

        let created_at: OffsetDateTime = row.try_get(col_created_at).wrap_err(col_created_at)?;

        Ok(PackageMetadata {
            name: row.try_get(col_name).wrap_err(col_name)?,
            version: row.try_get(col_version).wrap_err(col_version)?,
            os: row.try_get(col_os).wrap_err(col_os)?,
            arch: row.try_get(col_arch).wrap_err(col_os)?,
            sha256: row.try_get(col_sha256).wrap_err(col_sha256)?,
            created_at: SystemTime::from(created_at),
        })
    }
}

////////////////////////////////
///   Integration Tests
///////////////////////////////
#[cfg(test)]
mod tests {

    use observability::error::{CafError, CafErrorCode, WrapErrorInResult};
    use sqlx::types::time::OffsetDateTime;

    use crate::{
        data_access::{
            DataAccess, FindSpecificPackageMetadataArgs, PackageMetadata, PostgresDataAccess,
        },
        test_db::{TestDbContainer, fixture_package_metadata},
    };

    async fn seed_data(dao: &PostgresDataAccess, data: &PackageMetadata) -> Result<(), CafError> {
        let insert_query = "
            INSERT INTO caf.packages (
                name,
                version,
                os,
                arch,
                sha256,
                created_at
            ) VALUES (
                $1,
                $2,
                $3,
                $4,
                $5,
                $6
            );
        ";

        sqlx::query(insert_query)
            .bind(data.name.clone())
            .bind(data.version.clone())
            .bind(data.os.clone())
            .bind(data.arch.clone())
            .bind(data.sha256.clone())
            .bind(OffsetDateTime::from(data.created_at))
            .execute(&dao.pool)
            .await
            .wrap_err("unable to seed package metadata row")?;

        Ok(())
    }

    #[tokio::test]
    async fn test_postgres_data_access_find_specific_package_metadata_found() {
        // given:
        let container = TestDbContainer::create_fresh().await;
        let target_pkg = fixture_package_metadata(|_| {});
        let test_data = vec![
            fixture_package_metadata(|pkg| {
                pkg.version = "4.0".to_string();
                pkg.sha256 = "sd24342432".to_string();
            }),
            fixture_package_metadata(|pkg| {
                pkg.arch = "amd64".to_string();
                pkg.sha256 = "42342kdjfas".to_string()
            }),
            target_pkg.clone(),
            fixture_package_metadata(|pkg| {
                pkg.os = "macos".to_string();
                pkg.sha256 = "fdsfww3212".to_string()
            }),
            fixture_package_metadata(|pkg| {
                pkg.name = "grep".to_string();
                pkg.sha256 = "jncxvsdr23".to_string()
            }),
        ];
        for pkg_metadata in test_data {
            seed_data(&container.postgres_dao, &pkg_metadata)
                .await
                .unwrap()
        }

        // when:
        let res = container
            .postgres_dao
            .find_specific_package_metadata(FindSpecificPackageMetadataArgs {
                name: target_pkg.name.clone(),
                version: target_pkg.version.clone(),
                os: target_pkg.os.clone(),
                arch: target_pkg.arch.clone(),
            })
            .await;

        // then:
        assert!(res.is_ok());
        assert_eq!(res.unwrap(), target_pkg);
    }

    #[tokio::test]
    async fn test_postgres_data_access_find_specific_package_metadata_not_found() {
        // given:
        let container = TestDbContainer::create_fresh().await;
        let target_pkg = fixture_package_metadata(|_| {});
        let test_data = vec![
            fixture_package_metadata(|pkg| {
                pkg.version = "4.0".to_string();
                pkg.sha256 = "sd24342432".to_string();
            }),
            fixture_package_metadata(|pkg| {
                pkg.arch = "amd64".to_string();
                pkg.sha256 = "42342kdjfas".to_string()
            }),
            fixture_package_metadata(|pkg| {
                pkg.os = "macos".to_string();
                pkg.sha256 = "fdsfww3212".to_string()
            }),
            fixture_package_metadata(|pkg| {
                pkg.name = "grep".to_string();
                pkg.sha256 = "jncxvsdr23".to_string()
            }),
        ];
        for pkg_metadata in test_data {
            seed_data(&container.postgres_dao, &pkg_metadata)
                .await
                .unwrap()
        }

        // when:
        let res = container
            .postgres_dao
            .find_specific_package_metadata(FindSpecificPackageMetadataArgs {
                name: target_pkg.name.clone(),
                version: target_pkg.version.clone(),
                os: target_pkg.os.clone(),
                arch: target_pkg.arch.clone(),
            })
            .await;

        // then:
        assert!(res.is_err());
        assert_eq!(
            *res.err().unwrap().code(),
            CafErrorCode::PersistedDataNotFound
        );
    }
}
