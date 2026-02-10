//! Power triage feature for batch analysis of multiple issues.
//!
//! Launches multiple agents in parallel to analyze issues and identify
//! candidates suitable for automatic agent fixes.

use crate::app::state::{App, AppState, BackgroundResult, LoadingTask};
use crate::server::{CreateTriageRunRequest, TriageAgentSpec};
use crate::services::github::{self, Issue};
use crate::utils::log_action;
use std::collections::HashSet;
use std::process::Command;

const TRIAGE_HISTORY_DAYS: i32 = 7;

/// Launches power triage with multiple agents analyzing batches of issues.
pub fn start_power_triage(app: &mut App) {
    let agent_client = match &app.agent_client {
        Some(c) => c.clone(),
        None => {
            app.status_message = "No agent client configured.".to_string();
            app.state = AppState::ShowStatus;
            return;
        }
    };

    let issues_per_agent = app.triage_issues_per_agent;
    let num_agents = app.triage_num_agents;
    let total_issues = issues_per_agent * num_agents;
    let repo = app.repo.clone();
    let tx = app.bg_tx.clone();

    let excluded_issues: HashSet<String> = agent_client
        .get_excluded_issues(TRIAGE_HISTORY_DAYS)
        .unwrap_or_default()
        .into_iter()
        .collect();

    let excluded_count = excluded_issues.len();
    log_action(
        app,
        "Starting Power Triage",
        Some(&format!(
            "Launching {} agents, {} issues each ({} total), excluding {} recently triaged",
            num_agents, issues_per_agent, total_issues, excluded_count
        )),
    );
    app.start_loading_with_override(
        LoadingTask::PowerTriage,
        format!(
            "Launching {} agents to investigate {} issues",
            num_agents, total_issues
        ),
    );

    std::thread::spawn(move || {
        let mut all_issues = fetch_issues_for_triage(&repo, total_issues, &excluded_issues);
        all_issues.sort_by(|a, b| b.number.cmp(&a.number));
        let batches: Vec<Vec<Issue>> = all_issues
            .chunks(issues_per_agent)
            .take(num_agents)
            .map(|chunk| chunk.to_vec())
            .collect();

        let agents: Vec<TriageAgentSpec> = batches
            .iter()
            .map(|batch| TriageAgentSpec {
                external_ids: batch.iter().map(|i| i.number.to_string()).collect(),
            })
            .collect();

        let request = CreateTriageRunRequest {
            repo: repo.clone(),
            agents,
        };

        match agent_client.create_triage_run(request) {
            Ok(response) => {
                let _ = tx.send(BackgroundResult::TriageAgentsLaunched(response.agent_ids));
            }
            Err(e) => {
                eprintln!("Failed to create triage run: {}", e);
                let _ = tx.send(BackgroundResult::TriageAgentsLaunched(vec![]));
            }
        }
    });
}

fn fetch_issues_for_triage(
    repo: &str,
    limit: usize,
    excluded_issues: &HashSet<String>,
) -> Vec<Issue> {
    github::fetch_issues_filtered(repo, limit, None, |issue| {
        !excluded_issues.contains(&issue.number.to_string()) && !issue.has_pf_label()
    })
}

/// Fetches a preview of issues that would be included in triage.
pub fn fetch_triage_preview(
    repo: &str,
    limit: usize,
    excluded_issues: &HashSet<String>,
) -> (Vec<u32>, usize) {
    let issues = fetch_issues_for_triage(repo, limit, excluded_issues);
    let issue_numbers: Vec<u32> = issues.iter().map(|i| i.number).collect();
    (issue_numbers, excluded_issues.len())
}

/// Fetches the approximate count of open issues in a repo.
pub fn fetch_open_issue_count(repo: &str) -> Option<u32> {
    let output = Command::new("gh")
        .args([
            "issue", "list", "--repo", repo, "--state", "open", "--limit", "1", "--json", "number",
        ])
        .output();

    if let Ok(output) = output {
        if output.status.success() {
            let issues: Vec<serde_json::Value> =
                serde_json::from_slice(&output.stdout).unwrap_or_default();
            if let Some(first) = issues.first() {
                if let Some(num) = first.get("number").and_then(|v| v.as_u64()) {
                    return Some(num as u32);
                }
            }
        }
    }
    None
}
