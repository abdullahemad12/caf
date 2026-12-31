use axum::{
    Json, http,
    response::{IntoResponse, Response},
};
use reqwest::StatusCode;
use serde::Serialize;
use std::{error::Error, fmt, io, str::FromStr, sync::Arc};
use strum::{Display, EnumString};
use tonic::{
    Code, Status,
    metadata::{Ascii, MetadataKey, MetadataMap, MetadataValue},
};
// TODO: Add a utility to print an error, print a debug statement with debug formatting (which
// should endup to the debug log file) and exit the program with an error

pub const CAF_ERROR_CODE_HEADER: &str = "caf-error-code";

#[derive(Debug, PartialEq, EnumString, Display, Clone, Serialize)]
pub enum CafErrorCode {
    Internal,
    NetworkFailure,
    IoOperationCanceled,
    OutOfDiskStorage,
    PersistedDataNotFound,
    PackageNotFound,
    PackageVersionHasNoProviders,
    FileNotFound,
    PackageNotInstalled,
    PackageAlreadyInstalled,
    FileAlreadyExists,
    AnotherInstanceRunning,
    OsPermissionDenied,
    CliPermissionDenied,
    InvalidConfig,
    BrokenDatabaseState,
    InvalidUserPackageIdFormat,
    InvalidVersionFormat,
    DBColNotFound,
    Timeout,
    Todo,
}

impl CafErrorCode {
    pub fn to_status_error_code(&self) -> Code {
        match self {
            Self::Internal | Self::DBColNotFound => Code::Internal,
            Self::PackageNotFound
            | Self::FileNotFound
            | Self::PackageVersionHasNoProviders
            | Self::PersistedDataNotFound => Code::NotFound,
            Self::PackageNotInstalled => Code::FailedPrecondition,
            Self::FileAlreadyExists
            | Self::AnotherInstanceRunning
            | Self::PackageAlreadyInstalled => Code::AlreadyExists,
            Self::OsPermissionDenied | Self::CliPermissionDenied => Code::PermissionDenied,
            Self::IoOperationCanceled => Code::Cancelled,
            Self::OutOfDiskStorage => Code::ResourceExhausted,
            Self::NetworkFailure => Code::Unavailable,
            Self::InvalidConfig | Self::InvalidVersionFormat | Self::InvalidUserPackageIdFormat => {
                Code::InvalidArgument
            }
            Self::BrokenDatabaseState => Code::FailedPrecondition,
            Self::Timeout => Code::DeadlineExceeded,
            Self::Todo => Code::Unimplemented,
        }
    }

    pub fn to_http_status_code(&self) -> http::StatusCode {
        match self {
            Self::Internal | Self::DBColNotFound => http::StatusCode::INTERNAL_SERVER_ERROR,
            Self::PackageNotFound
            | Self::FileNotFound
            | Self::PackageVersionHasNoProviders
            | Self::PersistedDataNotFound => http::StatusCode::NOT_FOUND,
            Self::PackageNotInstalled => http::StatusCode::PRECONDITION_FAILED,
            Self::FileAlreadyExists
            | Self::AnotherInstanceRunning
            | Self::PackageAlreadyInstalled => http::StatusCode::CONFLICT,
            Self::OsPermissionDenied | Self::CliPermissionDenied => http::StatusCode::UNAUTHORIZED,
            Self::IoOperationCanceled => http::StatusCode::REQUEST_TIMEOUT,
            Self::OutOfDiskStorage => http::StatusCode::INSUFFICIENT_STORAGE,
            Self::NetworkFailure => http::StatusCode::SERVICE_UNAVAILABLE,
            Self::InvalidConfig | Self::InvalidVersionFormat | Self::InvalidUserPackageIdFormat => {
                http::StatusCode::BAD_REQUEST
            }
            Self::BrokenDatabaseState => http::StatusCode::PRECONDITION_FAILED,
            Self::Timeout => http::StatusCode::REQUEST_TIMEOUT,
            Self::Todo => http::StatusCode::NOT_IMPLEMENTED,
        }
    }

    fn from(err: &(dyn std::error::Error + Send + 'static)) -> Self {
        if let Some(stat_err) = err.downcast_ref::<Status>() {
            return stat_err.metadata().get(CAF_ERROR_CODE_HEADER).map_or(
                Self::Internal,
                |ascii_val| {
                    ascii_val.to_str().map_or(Self::Internal, |raw_code| {
                        CafErrorCode::from_str(raw_code).unwrap_or(Self::Internal)
                    })
                },
            );
        }

        if let Some(io_err) = err.downcast_ref::<io::Error>() {
            return match io_err.kind() {
                io::ErrorKind::NotFound => Self::FileNotFound,
                io::ErrorKind::Interrupted => Self::IoOperationCanceled,
                io::ErrorKind::StorageFull => Self::OutOfDiskStorage,
                io::ErrorKind::PermissionDenied => Self::OsPermissionDenied,
                io::ErrorKind::AlreadyExists => Self::FileAlreadyExists,
                _ => Self::Internal, // support more as needed
            };
        }

        if let Some(sql_err) = err.downcast_ref::<sqlx::Error>() {
            return match sql_err {
                sqlx::Error::RowNotFound => Self::PersistedDataNotFound,
                sqlx::Error::ColumnNotFound(_) => Self::DBColNotFound,
                sqlx::Error::PoolTimedOut => Self::Timeout,
                _ => Self::Internal,
            };
        }

        if let Some(http_err) = err.downcast_ref::<reqwest::Error>()
            && let Some(status) = http_err.status()
        {
            // TODO: Support more as necessary
            return match status {
                StatusCode::NOT_FOUND => Self::PersistedDataNotFound,
                StatusCode::REQUEST_TIMEOUT => Self::Timeout,
                _ => Self::Internal,
            };
        }

        Self::Internal
    }
}

pub struct CafError {
    message: String,
    source: Option<Box<dyn Error + Send + Sync + 'static>>,
    code: CafErrorCode,
}

impl CafError {
    pub fn new(code: CafErrorCode, message: impl Into<String>) -> Self {
        CafError {
            message: message.into(),
            source: None,
            code,
        }
    }

    pub fn code(&self) -> &CafErrorCode {
        &self.code
    }

    pub fn to_status_error(self) -> Status {
        let metadata = {
            let mut metadata = MetadataMap::new();
            [(
                MetadataKey::<Ascii>::from_static(CAF_ERROR_CODE_HEADER),
                &self.code,
            )]
            .iter()
            .filter_map(|(k, v)| {
                let parsed_val = v.to_string().parse::<MetadataValue<_>>().ok()?;
                Some((k, parsed_val.clone()))
            })
            .for_each(|(k, v)| {
                metadata.insert(k, v);
            });
            metadata
        };

        Status::with_metadata(
            self.code.to_status_error_code(),
            self.to_string().clone(),
            metadata,
        )
        .set_source(Arc::new(self))
        .clone()
    }
}

#[derive(Serialize)]
struct RawCafError {
    caf_error_code: CafErrorCode,
}

impl IntoResponse for CafError {
    fn into_response(self) -> Response {
        let status = self.code.to_http_status_code();

        let body = Json(RawCafError {
            caf_error_code: self.code.clone(),
        });

        (status, body).into_response()
    }
}

impl fmt::Display for CafError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let source_message: String = match self.code {
            CafErrorCode::Internal => self.source.as_ref().map_or(String::new(), |it| match it
                .downcast_ref::<Status>()
            {
                Some(stat_err) => stat_err.message().to_string(),
                None => it.to_string(),
            }),
            CafErrorCode::BrokenDatabaseState => "the database is in a broken state".to_string(),
            CafErrorCode::AnotherInstanceRunning => {
                "another instance of the caf daemon is running".to_string()
            }
            CafErrorCode::OsPermissionDenied => {
                "the caf daemon does not have the required permissions to perform this action"
                    .to_string()
            }
            CafErrorCode::OutOfDiskStorage => {
                "the disk where caf stores its data is full".to_string()
            }
            CafErrorCode::CliPermissionDenied => {
                "your user does not have the permission to execute this command".to_string()
            }
            CafErrorCode::PackageAlreadyInstalled => "package already installed".to_string(),
            CafErrorCode::PackageNotInstalled => "the package is not installed".to_string(),
            CafErrorCode::PackageNotFound => "the package is not found".to_string(),
            CafErrorCode::PersistedDataNotFound => "The requested data was not found in the database".to_string(),
            CafErrorCode::PackageVersionHasNoProviders => {
                "the package or its specific version has no providers".to_string()
            }
            CafErrorCode::FileAlreadyExists => "the file already exists".to_string(),
            CafErrorCode::IoOperationCanceled => "the operation was canceled".to_string(),
            CafErrorCode::InvalidConfig => "invalid Caf configuration file".to_string(),
            CafErrorCode::InvalidUserPackageIdFormat => {
                "invalid target package name. expected target package format: <name>[@<version>]"
                    .to_string()
            }
            CafErrorCode::InvalidVersionFormat => {
                "the given version does not conform to the standard semantic versioning specs: https://semver.org/"
                    .to_string()
            }
            CafErrorCode::NetworkFailure => "network failure".to_string(),
            CafErrorCode::FileNotFound => "the file is not found".to_string(),
            CafErrorCode::Timeout => "The operation timed out".to_string(),
            CafErrorCode::DBColNotFound => "the database column attempted to be extracted is not part of the query".to_string(),
            CafErrorCode::Todo => "this functionality is not yet implemented".to_string(),
        };

        write!(f, "{}: {}", self.message, source_message)
    }
}

impl fmt::Debug for CafError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.source.as_ref() {
            Some(source) => write!(f, "{}: {:?}", self.message, source),
            None => write!(f, "{}", self.message),
        }
    }
}

impl Error for CafError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self.source.as_ref() {
            Some(err) => Some(err.as_ref()),
            None => None,
        }
    }
}

// type extension for Result<T, CafError> for a cleaner usage
pub trait WrapErrorInResult<T> {
    fn wrap_err(self, msg: impl Into<String>) -> Result<T, CafError>;
    fn wrap_err_with_code(self, code: CafErrorCode, msg: impl Into<String>) -> Result<T, CafError>;
}

impl<T, E> WrapErrorInResult<T> for Result<T, E>
where
    E: Error + Send + Sync + 'static,
{
    fn wrap_err(self, msg: impl Into<String>) -> Result<T, CafError> {
        self.map_err(|err| CafError {
            code: CafErrorCode::from(&err),
            message: msg.into(),
            source: Some(Box::new(err)),
        })
    }

    fn wrap_err_with_code(self, code: CafErrorCode, msg: impl Into<String>) -> Result<T, CafError> {
        self.map_err(|err| CafError {
            message: msg.into(),
            source: Some(Box::new(err)),
            code,
        })
    }
}

// type extension for Error for a cleaner usage
pub trait WrapError<T> {
    fn wrap_err(self, msg: impl Into<String>) -> Result<T, CafError>;
    fn wrap_err_with_code(self, code: CafErrorCode, msg: impl Into<String>) -> Result<T, CafError>;
}

impl<E, T> WrapError<T> for E
where
    E: Error + Send + Sync + 'static,
{
    fn wrap_err(self, msg: impl Into<String>) -> Result<T, CafError> {
        Err(CafError {
            code: CafErrorCode::from(&self),
            message: msg.into(),
            source: Some(Box::new(self)),
        })
    }

    fn wrap_err_with_code(self, code: CafErrorCode, msg: impl Into<String>) -> Result<T, CafError> {
        Err(CafError {
            message: msg.into(),
            source: Some(Box::new(self)),
            code,
        })
    }
}

pub trait MapErrToStatus<T> {
    fn map_err_to_status(self) -> Result<T, Status>;
}

impl<T> MapErrToStatus<T> for Result<T, CafError> {
    fn map_err_to_status(self) -> Result<T, Status> {
        self.map_err(|it| it.to_status_error())
    }
}

pub trait LoggedUnwrap<T> {
    fn logged_unwrap(self) -> T;
}

impl<T> LoggedUnwrap<T> for Result<T, CafError> {
    fn logged_unwrap(self) -> T {
        self.unwrap_or_else(|it| {
            tracing::error!("{it}");
            tracing::debug!("{it:?}");
            std::process::exit(1)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_package_already_installed_error_mapping() {
        let err = CafError::new(
            CafErrorCode::PackageAlreadyInstalled,
            "package is already installed",
        );
        assert_eq!(*err.code(), CafErrorCode::PackageAlreadyInstalled);
        assert_eq!(
            err.to_string(),
            "package is already installed: package already installed"
        );

        let status = err.to_status_error();
        assert_eq!(status.code(), Code::AlreadyExists);
        assert_eq!(
            status.message(),
            "package is already installed: package already installed"
        );
        let metadata_val = status
            .metadata()
            .get(CAF_ERROR_CODE_HEADER)
            .expect("header must be present");
        assert_eq!(metadata_val.to_str().unwrap(), "PackageAlreadyInstalled");
    }

    #[test]
    fn test_package_already_installed_display() {
        assert_eq!(
            CafErrorCode::PackageAlreadyInstalled.to_string(),
            "PackageAlreadyInstalled"
        );
    }
}
