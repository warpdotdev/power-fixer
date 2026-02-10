//! Authentication helpers.
//!
//! PowerFixer supports optional bearer-token auth via POWERFIXER_AUTH_TOKEN.
//! For GCP/IAP-protected deployments, it can mint identity tokens via gcloud.

use crate::config;
use std::process::Command;

pub fn default_server_url() -> String {
    config::default_server_url()
}

pub fn requires_iap_auth(server_url: &str) -> bool {
    let is_local = server_url.contains("localhost") || server_url.contains("127.0.0.1");
    if is_local {
        return false;
    }

    if let Some(host_suffix) = config::iap_host_suffix() {
        return server_url.contains(&host_suffix);
    }

    config::iap_audience().is_some()
}

#[derive(Debug)]
pub enum PrerequisiteError {
    GcloudNotInstalled,
    GcloudNotLoggedIn,
    GhNotInstalled,
    GhNotLoggedIn,
    MissingIapAudience,
    IapTokenFailed(String),
}

impl std::fmt::Display for PrerequisiteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PrerequisiteError::GcloudNotInstalled => write!(
                f,
                "Error: gcloud CLI not found\n\nTo install:\n  brew install google-cloud-sdk\n\nThen authenticate:\n  gcloud auth login"
            ),
            PrerequisiteError::GcloudNotLoggedIn => write!(
                f,
                "Error: Not logged into gcloud\n\nTo fix:\n  gcloud auth login"
            ),
            PrerequisiteError::GhNotInstalled => write!(
                f,
                "Error: GitHub CLI (gh) not found\n\nTo install:\n  brew install gh\n\nThen authenticate:\n  gh auth login"
            ),
            PrerequisiteError::GhNotLoggedIn => {
                write!(f, "Error: Not logged into GitHub CLI\n\nTo fix:\n  gh auth login")
            }
            PrerequisiteError::MissingIapAudience => write!(
                f,
                "Error: POWERFIXER_IAP_AUDIENCE is required for IAP authentication.\n\nSet POWERFIXER_IAP_AUDIENCE and retry."
            ),
            PrerequisiteError::IapTokenFailed(msg) => {
                write!(f, "Error: Failed to get IAP token\n\n{}", msg)
            }
        }
    }
}

fn check_gcloud() -> Result<(), PrerequisiteError> {
    let output = Command::new("gcloud").arg("--version").output();

    match output {
        Ok(o) if o.status.success() => {}
        _ => return Err(PrerequisiteError::GcloudNotInstalled),
    }

    let output = Command::new("gcloud")
        .args(["auth", "list", "--format=value(account)"])
        .output();

    match output {
        Ok(o) if o.status.success() => {
            let accounts = String::from_utf8_lossy(&o.stdout);
            if accounts.trim().is_empty() {
                return Err(PrerequisiteError::GcloudNotLoggedIn);
            }
        }
        _ => return Err(PrerequisiteError::GcloudNotLoggedIn),
    }

    Ok(())
}

fn check_gh() -> Result<(), PrerequisiteError> {
    let output = Command::new("gh").arg("--version").output();

    match output {
        Ok(o) if o.status.success() => {}
        _ => return Err(PrerequisiteError::GhNotInstalled),
    }

    let output = Command::new("gh").args(["auth", "status"]).output();

    match output {
        Ok(o) if o.status.success() => Ok(()),
        _ => Err(PrerequisiteError::GhNotLoggedIn),
    }
}

fn fetch_iap_token() -> Result<String, PrerequisiteError> {
    let audience = config::iap_audience().ok_or(PrerequisiteError::MissingIapAudience)?;
    let mut args = vec![
        "auth".to_string(),
        "print-identity-token".to_string(),
        format!("--audiences={}", audience),
        "--include-email".to_string(),
    ];

    if let Some(service_account) = config::iap_service_account() {
        args.push(format!("--impersonate-service-account={}", service_account));
    }

    let output = Command::new("gcloud").args(args).output();
    match output {
        Ok(o) if o.status.success() => {
            let token = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if token.is_empty() {
                Err(PrerequisiteError::IapTokenFailed(
                    "Empty token returned".to_string(),
                ))
            } else {
                Ok(token)
            }
        }
        Ok(o) => {
            let stderr = String::from_utf8_lossy(&o.stderr).to_string();
            Err(PrerequisiteError::IapTokenFailed(stderr))
        }
        Err(e) => Err(PrerequisiteError::IapTokenFailed(e.to_string())),
    }
}

pub fn check_prerequisites_and_get_token(
    server_url: &str,
) -> Result<Option<String>, PrerequisiteError> {
    check_gh()?;

    if requires_iap_auth(server_url) {
        check_gcloud()?;
        eprintln!("Authenticating with GCP...");
        let token = fetch_iap_token()?;
        Ok(Some(token))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_server_url_not_empty() {
        assert!(!default_server_url().trim().is_empty());
    }

    #[test]
    fn test_requires_iap_auth_defaults() {
        // With no IAP env config, non-local URLs do not assume IAP automatically.
        assert!(!requires_iap_auth("https://example.com"));
        assert!(!requires_iap_auth("http://localhost:3001"));
    }
}
