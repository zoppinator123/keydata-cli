use thiserror::Error;

#[derive(Debug, Error)]
pub enum KeyDataError {
    #[error("not authenticated — run `keydata auth login` or set KEYDATA_PM_TOKEN")]
    NotAuthenticated,

    #[error("authentication failed: {0}")]
    AuthFailed(String),

    #[error("two-factor authentication required (provide --totp-code or run interactively)")]
    TwoFactorRequired,

    #[error("revenue manager account selection required (pass --account <UUID> or run interactively)")]
    AccountSelectionRequired,

    #[error("session expired — run `keydata auth login` to re-authenticate")]
    SessionExpired,

    #[error("geocoding failed for '{address}': {reason}")]
    GeocodeFailed { address: String, reason: String },

    #[error("API error (HTTP {status}): {message}")]
    Api { status: u16, message: String },

    #[error("GraphQL error: {0}")]
    GraphQl(String),

    #[error("rental projection returned {result_type}: {message}")]
    ProjectionFailed {
        result_type: String,
        message: String,
    },

    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("URL parse error: {0}")]
    Url(#[from] url::ParseError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("CSV error: {0}")]
    Csv(#[from] csv::Error),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, KeyDataError>;
