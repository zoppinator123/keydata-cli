use crate::error::{KeyDataError, Result};
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_APP_BASE_URL: &str = "https://app.keydatadashboard.com";
pub const DEFAULT_PM_API_BASE_URL: &str = "https://pm-api.keydatadashboard.com";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StoredSession {
    pub email: Option<String>,
    /// Cookie header string for `app.keydatadashboard.com` (used to mint fresh PM embed tokens)
    pub app_cookies: Option<String>,
    /// Active Bearer JWT for `pm-api.keydatadashboard.com`
    pub pm_token: Option<String>,
    pub app_base_url: Option<String>,
    pub pm_api_base_url: Option<String>,
    pub language_culture: Option<String>,
    pub date_culture: Option<String>,
    pub currency: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl StoredSession {
    pub fn app_base_url(&self) -> &str {
        self.app_base_url
            .as_deref()
            .unwrap_or(DEFAULT_APP_BASE_URL)
    }

    pub fn pm_api_base_url(&self) -> &str {
        self.pm_api_base_url
            .as_deref()
            .unwrap_or(DEFAULT_PM_API_BASE_URL)
    }
}

pub fn default_session_path() -> Result<PathBuf> {
    if let Ok(custom) = std::env::var("KEYDATA_SESSION_FILE")
        && !custom.trim().is_empty()
    {
        return Ok(PathBuf::from(custom));
    }

    let proj = ProjectDirs::from("com", "keydata", "keydata-cli").ok_or_else(|| {
        KeyDataError::Other("unable to determine config directory for session storage".into())
    })?;
    Ok(proj.config_dir().join("session.json"))
}

pub fn load_session(path: &Path) -> Result<Option<StoredSession>> {
    if !path.exists() {
        return Ok(None);
    }
    let data = fs::read_to_string(path)?;
    let session: StoredSession = serde_json::from_str(&data)?;
    Ok(Some(session))
}

pub fn save_session(path: &Path, session: &StoredSession) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let json = serde_json::to_string_pretty(session)?;
    fs::write(path, json)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }

    Ok(())
}

pub fn clear_session(path: &Path) -> Result<bool> {
    if path.exists() {
        fs::remove_file(path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn round_trip_session_storage() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("session.json");

        assert!(load_session(&path).unwrap().is_none());

        let session = StoredSession {
            email: Some("user@example.com".into()),
            pm_token: Some("jwt-token".into()),
            updated_at: Some(Utc::now()),
            ..Default::default()
        };
        save_session(&path, &session).unwrap();

        let loaded = load_session(&path).unwrap().unwrap();
        assert_eq!(loaded.email.as_deref(), Some("user@example.com"));
        assert_eq!(loaded.pm_token.as_deref(), Some("jwt-token"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        assert!(clear_session(&path).unwrap());
        assert!(!clear_session(&path).unwrap());
    }
}
