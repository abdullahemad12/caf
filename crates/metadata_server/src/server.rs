use std::sync::Arc;

use crate::{
    api::{GET_METADATA_ENDPOINT, GetPackageMetadataResponse, GetPackageMetadataUrlParams},
    data_access::{DataAccess, FindSpecificPackageMetadataArgs},
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
};

#[derive(Clone)]
pub struct AppDependencies {
    dao: Arc<dyn DataAccess>,
}

impl AppDependencies {
    pub fn new(dao: Arc<dyn DataAccess>) -> Self {
        Self { dao }
    }
}

pub fn create_app(dependencies: AppDependencies) -> Router {
    Router::new().route(
        GET_METADATA_ENDPOINT.resource(),
        GET_METADATA_ENDPOINT
            .serve(get_package_metadata)
            .with_state(dependencies),
    )
}

async fn get_package_metadata(
    State(deps): State<AppDependencies>,
    Path(GetPackageMetadataUrlParams {
        name,
        version,
        arch,
        os,
    }): Path<GetPackageMetadataUrlParams>,
) -> impl IntoResponse {
    let metadata = match deps
        .dao
        .find_specific_package_metadata(FindSpecificPackageMetadataArgs {
            name: name.to_string(),
            version: version.to_string(),
            arch: arch.to_string(),
            os: os.to_string(),
        })
        .await
    {
        Ok(metadata) => metadata,
        Err(err) => return err.into_response(),
    };

    (
        StatusCode::OK,
        Json(GetPackageMetadataResponse {
            name: metadata.name,
            version: metadata.version,
            arch: metadata.arch,
            os: metadata.os,
            sha256: metadata.sha256,
        }),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::{
        api::GetPackageMetadataResponse,
        server::{AppDependencies, create_app},
        test_db::{MockDataAccess, fixture_package_metadata},
    };
    use axum::{body::to_bytes, http::Request};

    use reqwest::StatusCode;
    use tower::ServiceExt;

    #[tokio::test]
    async fn get_package_metadata_successfully_retrieves_package() {
        // given:
        let mock_dao = MockDataAccess::new();
        let persisted_obj = fixture_package_metadata(|_| {});
        let expected_response = GetPackageMetadataResponse {
            name: persisted_obj.clone().name,
            version: persisted_obj.clone().version,
            arch: persisted_obj.clone().arch,
            os: persisted_obj.clone().os,
            sha256: persisted_obj.clone().sha256,
        };

        let app = create_app(AppDependencies::new(Arc::new(mock_dao)));

        // when:
        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/package/{}/version/{}/arch/{}/os/{}/metadata",
                        persisted_obj.name,
                        persisted_obj.version,
                        persisted_obj.arch,
                        persisted_obj.os,
                    ))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await;

        // then:
        assert!(response.is_ok());

        let unwrapped_response = response.unwrap();

        assert_eq!(unwrapped_response.status(), StatusCode::OK);

        let bytes = to_bytes(unwrapped_response.into_body(), usize::MAX)
            .await
            .unwrap();

        let payload: GetPackageMetadataResponse = serde_json::from_slice(&bytes).unwrap();

        assert_eq!(payload, expected_response);
    }
}
