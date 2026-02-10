//! Runtime configuration helpers.

use std::env;

pub fn default_repo() -> String {
    env::var("POWERFIXER_DEFAULT_REPO").unwrap_or_else(|_| "owner/repo".to_string())
}

pub fn default_server_url() -> String {
    env::var("POWERFIXER_SERVER_URL").unwrap_or_else(|_| "http://localhost:3001".to_string())
}

pub fn update_repo() -> Option<String> {
    env::var("POWERFIXER_UPDATE_REPO")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

pub fn install_hint() -> String {
    env::var("POWERFIXER_INSTALL_HINT")
        .unwrap_or_else(|_| "cargo install --path . --force".to_string())
}

pub fn local_agent_bin() -> String {
    env::var("POWERFIXER_LOCAL_AGENT_BIN").unwrap_or_else(|_| "oz".to_string())
}

pub fn iap_host_suffix() -> Option<String> {
    env::var("POWERFIXER_IAP_HOST_SUFFIX")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

pub fn iap_audience() -> Option<String> {
    env::var("POWERFIXER_IAP_AUDIENCE")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

pub fn iap_service_account() -> Option<String> {
    env::var("POWERFIXER_IAP_SERVICE_ACCOUNT")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

pub fn gcp_project() -> Option<String> {
    env::var("POWERFIXER_GCP_PROJECT")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

pub fn slack_secret_name() -> String {
    env::var("POWERFIXER_SLACK_SECRET_NAME")
        .unwrap_or_else(|_| "powerfixer-slack-bot-token".to_string())
}
