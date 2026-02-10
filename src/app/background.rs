//! Background task handlers and spawners.
//!
//! Manages async operations like fetching issues, launching agents,
//! and syncing with the server.

use crate::app::state::{
    calculate_issues_inbox_page_size, get_agents_log_dir, AgentInboxFilter, AgentMode, App,
    AppState, BackgroundResult, InitialAgentSyncData, IssueInboxFilter, LoadingTask, PendingLaunch,
    TriageRunSummary, TEAM_MEMBERS,
};
use crate::config;
use crate::features::triage::{fetch_open_issue_count, fetch_triage_preview};
use crate::server::{
    CreateLocalAgentRequest, IssueActionType, LaunchAgentRequest, LaunchTaskResponse,
    LogIssueActionRequest,
};
use crate::services::github::{
    self, fetch_issue, fetch_issues_exact, fetch_issues_filtered, is_overdue, Issue, IssueFilter,
};
use crate::utils::{generate_callback_token, log_action};
use chrono;
use serde::Deserialize;
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Instant;

#[derive(Debug, Deserialize)]
struct McpServer {
    uuid: String,
    #[allow(dead_code)]
    name: String,
}

fn fetch_mcp_server_ids() -> Vec<String> {
    let local_agent_bin = config::local_agent_bin();
    let output = match Command::new(&local_agent_bin)
        .args(["mcp", "list", "--output-format", "json"])
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            log::warn!("Failed to run {} mcp list: {}", local_agent_bin, e);
            return Vec::new();
        }
    };

    if !output.status.success() {
        log::warn!(
            "{} mcp list failed: {}",
            local_agent_bin,
            String::from_utf8_lossy(&output.stderr)
        );
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    match serde_json::from_str::<Vec<McpServer>>(&stdout) {
        Ok(servers) => servers.into_iter().map(|s| s.uuid).collect(),
        Err(e) => {
            log::warn!("Failed to parse MCP server list: {}", e);
            Vec::new()
        }
    }
}

/// Processes results from background tasks and updates application state.
pub fn handle_background_result(app: &mut App, result: BackgroundResult) {
    match result {
        BackgroundResult::FetchedIssues(issues) => {
            log::debug!("[API] Fetched {} issues from GitHub", issues.len());
            let is_untriaged_filter = app.issue_filter == IssueFilter::Untriaged;
            if let Some(issue) = issues.into_iter().find(|i| {
                !(app.processed_issues.contains(&i.number)
                    || is_untriaged_filter && app.triaged_this_session.contains(&i.number))
            }) {
                log::debug!("[API] Selected issue #{} for display", issue.number);
                app.current_issue = Some(issue);
                app.selected_action = 0;
                app.action_scroll = 0;
                app.issue_scroll = 0;
                app.current_issue_task_state = None;
                app.current_issue_session_url = None;
                app.stop_loading();
                app.state = AppState::SelectAction;
            } else {
                app.stop_loading();
                app.status_message = format!(
                    "No more {} issues to process!",
                    app.issue_filter.display_name()
                );
                app.state = AppState::ShowStatus;
            }
        }
        BackgroundResult::LaunchedAgent(issue_number, agent_type, result) => {
            app.pending_launches
                .retain(|p| p.issue_number != issue_number);

            match result {
                Ok(response) => {
                    log::debug!(
                        "[AGENT] Remote {} agent launched for #{}: task_id={}",
                        agent_type,
                        issue_number,
                        response.task_id
                    );
                    app.launched_task_id = Some(response.task_id.clone());
                    app.launched_task_state = Some("QUEUED".to_string());
                    app.launched_agent_type = Some(agent_type.clone());
                    app.last_session_url = None;
                    app.last_agent_prompt = response.prompt.unwrap_or_default();
                    app.brief_error = Some((
                        format!("✓ {} agent launched for #{}", agent_type, issue_number),
                        Instant::now(),
                    ));
                }
                Err(e) => {
                    log::debug!(
                        "[ERROR] Failed to launch {} agent for #{}: {}",
                        agent_type,
                        issue_number,
                        e
                    );
                    app.brief_error = Some((
                        format!("✗ Failed to launch agent for #{}: {}", issue_number, e),
                        Instant::now(),
                    ));
                }
            }
        }
        BackgroundResult::InitialAgentSync(data) => {
            log::debug!(
                "[DB] Initial agent sync complete\nagents: {}\ntriage_runs: {}\ninbox_states: {}",
                data.agents.len(),
                data.triage_runs.len(),
                data.inbox_states.len()
            );
            app.cached_agents = data.agents;
            app.cached_triage_runs = data.triage_runs;
            app.inbox_states = data
                .inbox_states
                .into_iter()
                .map(|s| (s.agent_id, s.is_archived))
                .collect();
            app.initial_agent_sync_complete = true;
            app.set_server_connected();
            app.build_inbox_items();
        }
        BackgroundResult::InitialSyncFailed(error) => {
            log::debug!("[ERROR] Initial agent sync failed: {}", error);
            app.set_server_disconnected(error);
            app.initial_agent_sync_complete = false;
        }
        BackgroundResult::SyncedAgentStatuses => {
            app.stop_loading();
            app.build_inbox_items();
            app.status_message = "Agent statuses synced".to_string();
            app.state = AppState::ViewAgentIssues;
        }
        BackgroundResult::DedupeExecuted(canonical_number, closed_count, failed_count) => {
            app.stop_loading();
            if let Some(issue) = &app.current_issue {
                app.processed_issues.push(issue.number);
            }
            app.dedupe_reviewing_agent_id = None;
            app.dedupe_result = None;
            app.dedupe_candidates.clear();
            app.dedupe_task_id = None;
            app.dedupe_task_state = None;
            app.dedupe_session_url = None;
            app.status_message = format!(
                "Closed {} issues as duplicates of #{} ({} failed)",
                closed_count, canonical_number, failed_count
            );
            load_next_issue(app);
        }
        BackgroundResult::DedupeLaunched(issue_number, result) => {
            app.pending_launches
                .retain(|p| p.issue_number != issue_number);

            match result {
                Ok(_response) => {
                    log::debug!("[AGENT] Dedupe agent launched for #{}", issue_number);
                    app.dedupe_candidates.clear();
                    app.brief_error = Some((
                        format!("✓ dedupe agent launched for #{}", issue_number),
                        Instant::now(),
                    ));
                }
                Err(e) => {
                    log::debug!(
                        "[ERROR] Failed to launch dedupe agent for #{}: {}",
                        issue_number,
                        e
                    );
                    app.brief_error = Some((
                        format!("✗ Failed to launch dedupe for #{}: {}", issue_number, e),
                        Instant::now(),
                    ));
                }
            }
        }
        BackgroundResult::TriageCommented(success) => {
            app.stop_loading();
            if let Some(issue) = &app.current_issue {
                if success {
                    app.processed_issues.push(issue.number);
                    app.selected_slack_channel = 0;
                    app.slack_channel_scroll = 0;
                    app.state = AppState::OfferSlack;
                } else {
                    app.status_message =
                        format!("Failed to add triage comment to issue #{}", issue.number);
                    app.state = AppState::ShowStatus;
                }
            }
        }
        BackgroundResult::PostActionCommented(success) => {
            app.stop_loading();
            if success {
                app.selected_slack_channel = 0;
                app.slack_channel_scroll = 0;
                app.state = AppState::OfferSlack;
            } else {
                if let Some(issue) = &app.current_issue {
                    app.status_message =
                        format!("Failed to add comment to issue #{}", issue.number);
                } else {
                    app.status_message = "Failed to add comment".to_string();
                }
                app.state = AppState::ShowStatus;
            }
        }
        BackgroundResult::SlackPosted(success, channel) => {
            app.stop_loading();
            app.launched_task_id = None;
            app.last_session_url = None;
            if success {
                if let Some(issue) = &app.current_issue {
                    app.processed_issues.push(issue.number);
                }
                load_next_issue(app);
            } else {
                app.status_message = format!(
                    "Failed to post to {}. Check SLACK_BOT_TOKEN env var.",
                    channel.display_name()
                );
                app.state = AppState::ShowStatus;
            }
        }
        BackgroundResult::ClearedAgentAssignment(success, agent_id) => {
            app.stop_loading();
            if success {
                app.cached_agents.retain(|a| a.id != agent_id);
                app.inbox_states.remove(&agent_id);
                if app.agent_issue_scroll >= app.cached_agents.len() && app.agent_issue_scroll > 0 {
                    app.agent_issue_scroll = app.cached_agents.len() - 1;
                }
                app.build_inbox_items();
                app.status_message = format!("Cleared agent assignment (id={})", agent_id);
            } else {
                app.status_message = format!("Failed to clear agent assignment (id={})", agent_id);
            }
            app.state = AppState::ViewAgentIssues;
        }
        BackgroundResult::LogLine(line) => {
            app.log_tail_lines.push(line);
            let max_lines = 1000;
            if app.log_tail_lines.len() > max_lines {
                app.log_tail_lines.remove(0);
            }
        }
        BackgroundResult::LogSummaryCompleted(result) => {
            app.log_summary_loading = false;
            match result {
                Ok(summary) => {
                    app.log_summary = Some(summary);
                }
                Err(e) => {
                    app.log_summary = Some(format!("Error generating summary: {}", e));
                }
            }
        }
        BackgroundResult::TriageAgentsLaunched(agent_ids) => {
            app.stop_loading();
            app.triage_agents_launched = agent_ids.len();
            app.triage_agents_completed = 0;
            app.triage_candidates_found = 0;
            app.triage_agent_ids = agent_ids;
            app.triage_start_time = Some(Instant::now());
            app.agent_inbox_filter = AgentInboxFilter::Triage;
            app.build_inbox_items();
            app.inbox_scroll = 0;
            app.push_state(AppState::ViewAgentIssues);
        }
        BackgroundResult::TriageResultsFetched(candidates, rejected) => {
            app.stop_loading();
            app.ready_for_agent_candidates = candidates;
            app.ready_for_agent_rejected = rejected;
            app.ready_for_agent_scroll = 0;
            app.state = AppState::ReadyForAgent;
        }
        BackgroundResult::TriageConfigFetched {
            preview_issues,
            excluded_count,
            runs,
            coverage,
        } => {
            app.triage_preview_loading = false;
            app.triage_preview_issues = preview_issues;
            app.triage_excluded_count = excluded_count;
            app.triage_runs = runs;
            app.triage_coverage = coverage;
        }
        BackgroundResult::IssuesInboxLoaded(issues, has_more) => {
            app.issues_inbox_loading = false;
            if issues.is_empty() && app.issues_inbox_page > 0 {
                app.issues_inbox_page = app.issues_inbox_page.saturating_sub(1);
                app.brief_error = Some(("No more issues".to_string(), Instant::now()));
            } else {
                app.issues_inbox_items = issues;
                app.issues_inbox_has_more = has_more;
                app.issues_inbox_scroll = 0;
            }
        }
        BackgroundResult::UpdateCheckCompleted(update_info) => {
            app.update_available = update_info;
        }
    }
}

/// Checks if this is a local development build (running from target/ directory).
fn is_local_build() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(|s| s.contains("/target/")))
        .unwrap_or(false)
}

/// Checks if a newer version of PowerFixer is available.
/// Compares the embedded build commit against the latest commit on main.
/// Skips the check for local development builds.
pub fn check_for_updates(app: &mut App) {
    let tx = app.bg_tx.clone();
    std::thread::spawn(move || {
        if is_local_build() {
            let _ = tx.send(BackgroundResult::UpdateCheckCompleted(None));
            return;
        }

        let build_commit = env!("BUILD_GIT_COMMIT");
        if build_commit == "unknown" {
            let _ = tx.send(BackgroundResult::UpdateCheckCompleted(None));
            return;
        }

        let Some(update_repo) = config::update_repo() else {
            let _ = tx.send(BackgroundResult::UpdateCheckCompleted(None));
            return;
        };

        let endpoint = format!("repos/{}/commits/main", update_repo);
        let output = match Command::new("gh")
            .args(["api", &endpoint, "--jq", ".sha"])
            .output()
        {
            Ok(o) => o,
            Err(_) => {
                let _ = tx.send(BackgroundResult::UpdateCheckCompleted(None));
                return;
            }
        };

        if !output.status.success() {
            let _ = tx.send(BackgroundResult::UpdateCheckCompleted(None));
            return;
        }

        let latest_commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if latest_commit.is_empty() || latest_commit == build_commit {
            let _ = tx.send(BackgroundResult::UpdateCheckCompleted(None));
        } else {
            let _ = tx.send(BackgroundResult::UpdateCheckCompleted(Some(latest_commit)));
        }
    });
}

/// Initial sync of agent state from server at startup.
/// This doesn't show loading UI or change app state.
pub fn initial_agent_sync(app: &mut App) {
    log::debug!("[SERVER] Starting initial agent sync from server");
    let agent_client = app.agent_client.clone();
    let tx = app.bg_tx.clone();
    std::thread::spawn(move || {
        if let Some(client) = agent_client {
            let mut attempts = 0;
            let max_attempts = 10;
            let mut last_error = String::new();

            while attempts < max_attempts {
                match client.get_state() {
                    Ok(response) => {
                        let _ = tx.send(BackgroundResult::InitialAgentSync(InitialAgentSyncData {
                            agents: response.agents,
                            triage_runs: response.triage_runs,
                            inbox_states: response.inbox_states,
                        }));
                        return;
                    }
                    Err(e) => {
                        attempts += 1;
                        last_error = e.clone();
                        log::debug!(
                            "[SERVER] Failed to connect to server (attempt {}/{}): {}",
                            attempts,
                            max_attempts,
                            e
                        );
                        if attempts < max_attempts {
                            std::thread::sleep(std::time::Duration::from_secs(1));
                        }
                    }
                }
            }

            log::debug!("[ERROR] Failed to get state from server after max retries");
            let _ = tx.send(BackgroundResult::InitialSyncFailed(last_error));
        } else {
            let _ = tx.send(BackgroundResult::InitialAgentSync(InitialAgentSyncData {
                agents: Vec::new(),
                triage_runs: Vec::new(),
                inbox_states: Vec::new(),
            }));
        }
    });
}

/// Syncs agent statuses from the server.
pub fn sync_agent_issue_statuses(app: &mut App) {
    if app.agent_client.is_none() {
        app.status_message = "No agent client configured.".to_string();
        return;
    }
    app.start_loading(LoadingTask::SyncAgentIssues, None);
    let tx = app.bg_tx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(BackgroundResult::SyncedAgentStatuses);
    });
}

/// Re-runs a triage agent with the same external_ids.
pub fn rerun_triage_agent(app: &mut App, external_ids: Vec<String>) {
    use crate::server::{CreateTriageRunRequest, TriageAgentSpec};

    let agent_client = match &app.agent_client {
        Some(c) => c.clone(),
        None => {
            app.status_message = "No agent client configured.".to_string();
            app.state = AppState::ShowStatus;
            return;
        }
    };

    let repo = app.repo.clone();
    let tx = app.bg_tx.clone();
    let issue_count = external_ids.len();

    log_action(
        app,
        "Re-running Triage Agent",
        Some(&format!("Re-launching triage for {} issues", issue_count)),
    );
    app.start_loading_with_override(
        LoadingTask::PowerTriage,
        format!("Re-launching triage for {} issues", issue_count),
    );

    std::thread::spawn(move || {
        let request = CreateTriageRunRequest {
            repo,
            agents: vec![TriageAgentSpec { external_ids }],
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

/// Clears an agent assignment in the background.
pub fn clear_agent_assignment_bg(app: &mut App, agent_id: i32, _issue_number: Option<u32>) {
    log::debug!("[AGENT] Clearing agent assignment id={}", agent_id);
    app.start_loading(
        LoadingTask::ClearAgentAssignment,
        Some("Clearing agent assignment...".to_string()),
    );

    let tx = app.bg_tx.clone();
    let agent_client = app.agent_client.clone();
    std::thread::spawn(move || {
        let mut success = true;

        if let Some(client) = agent_client {
            if let Err(e) = client.delete_agent(agent_id) {
                log::debug!("[ERROR] Failed to delete agent via server: {}", e);
                success = false;
            }
        }

        let _ = tx.send(BackgroundResult::ClearedAgentAssignment(success, agent_id));
    });
}

/// Fetches triage configuration data (preview issues, runs, coverage).
pub fn fetch_triage_config_data(app: &mut App) {
    use crate::app::state::TriageCoverage;
    use std::collections::HashSet;

    let agent_client = app.agent_client.clone();
    let repo = app.repo.clone();
    let issues_per_agent = app.triage_issues_per_agent;
    let num_agents = app.triage_num_agents;
    let tx = app.bg_tx.clone();

    std::thread::spawn(move || {
        let excluded_issues: HashSet<String> = if let Some(ref client) = agent_client {
            client
                .get_excluded_issues(7)
                .unwrap_or_default()
                .into_iter()
                .collect()
        } else {
            HashSet::new()
        };

        let total_issues = issues_per_agent * num_agents;
        let (preview, excluded_count) = fetch_triage_preview(&repo, total_issues, &excluded_issues);

        let runs: Vec<TriageRunSummary> = if let Some(ref client) = agent_client {
            client
                .get_triage_summary()
                .map(|resp| {
                    resp.runs
                        .into_iter()
                        .map(|r| TriageRunSummary {
                            date: r.run_date,
                            min_external_id: r.min_external_id,
                            max_external_id: r.max_external_id,
                            count: r.issue_count as i32,
                            agent_count: r.agent_count as i32,
                            candidates_count: r.candidates_count as i32,
                            rejected_count: r.rejected_count as i32,
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let total_open = fetch_open_issue_count(&repo);

        let coverage: TriageCoverage = if let Some(ref client) = agent_client {
            client
                .get_triage_coverage()
                .map(|resp| TriageCoverage {
                    total_open_issues: total_open,
                    examined_count: resp.examined_count as u32,
                    candidates_count: resp.candidates_count as u32,
                    min_triaged: resp.min_triaged,
                    max_triaged: resp.max_triaged,
                })
                .unwrap_or_else(|_| TriageCoverage {
                    total_open_issues: total_open,
                    ..Default::default()
                })
        } else {
            TriageCoverage {
                total_open_issues: total_open,
                ..Default::default()
            }
        };

        let _ = tx.send(BackgroundResult::TriageConfigFetched {
            preview_issues: preview,
            excluded_count,
            runs,
            coverage,
        });
    });
}

/// Fetches triage results (candidates and rejected issues).
pub fn fetch_triage_results(app: &mut App) {
    if app.agent_client.is_none() {
        app.status_message = "No agent client configured.".to_string();
        app.state = AppState::ShowStatus;
        return;
    }

    app.start_loading(
        LoadingTask::FetchTriageResults,
        Some("Fetching triage results...".to_string()),
    );

    let agent_client = app.agent_client.clone();
    let repo = app.repo.clone();
    let tx = app.bg_tx.clone();
    std::thread::spawn(move || {
        use crate::app::state::{TriageCandidateInfo, TriageRejectedInfo};

        let mut candidates: Vec<TriageCandidateInfo> = Vec::new();
        let mut rejected: Vec<TriageRejectedInfo> = Vec::new();
        let mut titles_to_cache: Vec<(u32, String)> = Vec::new();

        if let Some(ref client) = agent_client {
            match client.get_triage_results() {
                Ok(results) => {
                    candidates = results
                        .candidates
                        .into_iter()
                        .map(|c| {
                            let had_title = c.title.is_some();
                            let title = c.title.or_else(|| {
                                c.external_id
                                    .parse::<u32>()
                                    .ok()
                                    .and_then(|n| github::fetch_issue(&repo, n).map(|i| i.title))
                            });
                            if !had_title {
                                if let (Some(ref t), Ok(n)) = (&title, c.external_id.parse::<u32>())
                                {
                                    titles_to_cache.push((n, t.clone()));
                                }
                            }
                            TriageCandidateInfo {
                                external_id: c.external_id,
                                title,
                            }
                        })
                        .collect();
                    rejected = results
                        .rejected
                        .into_iter()
                        .map(|r| {
                            let had_title = r.title.is_some();
                            let title = r.title.or_else(|| {
                                r.external_id
                                    .parse::<u32>()
                                    .ok()
                                    .and_then(|n| github::fetch_issue(&repo, n).map(|i| i.title))
                            });
                            if !had_title {
                                if let (Some(ref t), Ok(n)) = (&title, r.external_id.parse::<u32>())
                                {
                                    titles_to_cache.push((n, t.clone()));
                                }
                            }
                            TriageRejectedInfo {
                                external_id: r.external_id,
                                title,
                                reason: r.reason,
                            }
                        })
                        .collect();

                    if !titles_to_cache.is_empty() {
                        log::debug!(
                            "[SERVER] Caching {} issue titles to server",
                            titles_to_cache.len()
                        );
                        if let Err(e) = client.cache_issue_titles(titles_to_cache) {
                            log::debug!("[ERROR] Failed to cache titles: {}", e);
                        }
                    }

                    log::debug!(
                        "[SERVER] Fetched triage results: {} candidates, {} rejected",
                        candidates.len(),
                        rejected.len()
                    );
                }
                Err(e) => {
                    log::debug!("[ERROR] Failed to fetch triage results: {}", e);
                }
            }
        }

        let _ = tx.send(BackgroundResult::TriageResultsFetched(candidates, rejected));
    });
}

/// Loads the next issue matching the current filter.
pub fn load_next_issue(app: &mut App) {
    if let Some(issue) = app.current_issue.take() {
        app.issue_history.push(issue);
        if app.issue_history.len() > 50 {
            app.issue_history.remove(0);
        }
    }
    app.launched_task_id = None;
    app.last_session_url = None;
    let processed_count = app.processed_issues.len();
    let issue_word = if processed_count == 1 {
        "issue"
    } else {
        "issues"
    };
    let context = format!("Processed {} {} this session", processed_count, issue_word);
    app.start_loading(LoadingTask::FetchIssue, Some(context));

    let repo = app.repo.clone();
    let filter = app.issue_filter;
    let tx = app.bg_tx.clone();
    std::thread::spawn(move || {
        let issues = github::fetch_issues(&repo, filter, 50);
        let _ = tx.send(BackgroundResult::FetchedIssues(issues));
    });
}

/// Launches a dedupe analysis agent for the current issue.
pub fn start_dedupe(app: &mut App, additional_prompt: Option<String>) {
    let agent_client = match &app.agent_client {
        Some(c) => c.clone(),
        None => {
            app.brief_error = Some(("No agent client configured.".to_string(), Instant::now()));
            return;
        }
    };

    let issue = match &app.current_issue {
        Some(i) => i.clone(),
        None => {
            app.brief_error = Some(("No issue selected".to_string(), Instant::now()));
            return;
        }
    };

    app.pending_launches.push(PendingLaunch {
        issue_number: issue.number,
        agent_type: "dedupe".to_string(),
        started_at: Instant::now(),
    });

    app.processed_issues.push(issue.number);

    let tx = app.bg_tx.clone();
    let issue_number = issue.number;
    let issue_title = issue.title.clone();
    let issue_body = issue.body.clone();
    let repo = app.repo.clone();
    std::thread::spawn(move || {
        let request = LaunchAgentRequest {
            external_id: issue_number.to_string(),
            repo: repo.clone(),
            agent_type: "dedupe".to_string(),
            issue_url: None,
            issue_title: Some(issue_title),
            issue_body,
            additional_prompt,
            secrets: Some(vec!["POWERFIXER_GH_TOKEN".to_string()]),
            custom_prompt: None,
        };

        let result = agent_client
            .launch_agent(request)
            .map(|(task_id, prompt)| LaunchTaskResponse { task_id, prompt });

        let _ = tx.send(BackgroundResult::DedupeLaunched(issue_number, result));
    });

    app.dedupe_prompt_buffer.clear();
    app.dedupe_prompt_cursor = 0;
    app.clear_nav_stack();
    app.state = AppState::SelectAction;
}

/// Executes the dedupe operation (closes selected duplicates).
pub fn execute_dedupe(app: &mut App) {
    let result = match &app.dedupe_result {
        Some(r) => r.clone(),
        None => {
            app.status_message = "No dedupe result available".to_string();
            app.state = AppState::ShowStatus;
            return;
        }
    };

    let canonical_idx = app.dedupe_selected_canonical;
    let canonical_external_id = result
        .duplicates
        .get(canonical_idx)
        .map(|d| d.external_id.clone())
        .unwrap_or_default();
    let canonical_number = canonical_external_id.parse::<u32>().unwrap_or(0);

    if canonical_external_id.is_empty() {
        app.status_message = "Invalid canonical issue selection".to_string();
        app.state = AppState::ShowStatus;
        return;
    }

    let duplicates_to_close: Vec<(String, u32)> = result
        .duplicates
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            *i != canonical_idx
                && app
                    .dedupe_selected_duplicates
                    .get(*i)
                    .copied()
                    .unwrap_or(false)
        })
        .filter_map(|(_, d)| {
            d.external_id
                .parse::<u32>()
                .ok()
                .map(|n| (d.external_id.clone(), n))
        })
        .collect();

    if duplicates_to_close.is_empty() {
        app.status_message = "No duplicates selected to close".to_string();
        app.state = AppState::ShowStatus;
        return;
    }

    log_action(
        app,
        "DeDupe Executed",
        Some(&format!(
            "Canonical: #{}, Closing {} duplicates",
            canonical_number,
            duplicates_to_close.len()
        )),
    );

    app.start_loading(LoadingTask::DedupeExecute, None);

    let repo = app.repo.clone();
    let agent_client = app.agent_client.clone();
    let source_issue_number = app.current_issue.as_ref().map(|i| i.number);
    let reviewing_agent_id = app.dedupe_reviewing_agent_id;
    let tx = app.bg_tx.clone();
    std::thread::spawn(move || {
        let mut closed_count = 0;
        let mut failed_count = 0;
        let mut closed_external_ids: Vec<String> = Vec::new();

        for (dup_external_id, dup_number) in &duplicates_to_close {
            if github::close_as_duplicate(&repo, *dup_number, canonical_number) {
                closed_count += 1;
                closed_external_ids.push(dup_external_id.clone());
                if let Some(ref client) = agent_client {
                    client.log_issue_action(LogIssueActionRequest {
                        external_id: dup_external_id.clone(),
                        repo: repo.clone(),
                        action_type: IssueActionType::Close,
                        label: None,
                        comment: Some(format!("Closed as duplicate of #{}", canonical_number)),
                        performed_by: "powerfixer".to_string(),
                    });
                }
            } else {
                failed_count += 1;
            }
        }

        if let Some(ref client) = agent_client {
            if let Some(source_num) = source_issue_number {
                for closed_ext_id in &closed_external_ids {
                    let _ = client.record_dedupe_closure(
                        &source_num.to_string(),
                        closed_ext_id,
                        &canonical_external_id,
                    );
                }
            }
            if let Some(agent_id) = reviewing_agent_id {
                let _ = client.mark_dedupe_addressed(agent_id);
                let _ = client.update_agent_inbox_state(agent_id, true);
            }
        }

        let _ = tx.send(BackgroundResult::DedupeExecuted(
            canonical_number,
            closed_count,
            failed_count,
        ));
    });
}

/// Handles the currently selected action from the action menu.
pub fn handle_action(app: &mut App) {
    if app.current_issue.is_some() {
        match app.selected_action {
            0 => {
                if let Some(issue) = &app.current_issue {
                    app.processed_issues.push(issue.number);
                }
                load_next_issue(app);
            }
            1 => {
                app.triage_comment_buffer.clear();
                app.triage_comment_cursor = 0;
                app.triage_mention_query_start = None;
                app.triage_mention_suggestions.clear();
                app.selected_triage_mention = 0;
                app.state = AppState::TriageComment;
            }
            2 => {
                app.selected_agent_mode = 0;
                app.push_state(AppState::AgentModeSelect);
            }
            3 => {
                if let Some(issue) = &app.current_issue {
                    if let Some(agent) = app.get_dedupe_agent_for_issue(issue.number) {
                        let is_done = matches!(agent.task_state.as_str(), "SUCCEEDED" | "SUCCESS");
                        if is_done {
                            if let Some(ref client) = app.agent_client {
                                if let Ok(dr) = client.get_dedupe_result(agent.id) {
                                    if dr.found {
                                        let canonical_external_id = dr
                                            .canonical_issue_number
                                            .map(|n| n.to_string())
                                            .unwrap_or_default();
                                        let mut gh_dups: Vec<github::DuplicateCandidate> =
                                            Vec::with_capacity(dr.duplicates.len() + 1);
                                        gh_dups.push(github::DuplicateCandidate {
                                            external_id: canonical_external_id.clone(),
                                            confidence: 1.0,
                                            reason: "Canonical issue (oldest/most complete)"
                                                .to_string(),
                                        });
                                        for d in dr.duplicates {
                                            gh_dups.push(github::DuplicateCandidate {
                                                external_id: d.issue_number.to_string(),
                                                confidence: d.confidence,
                                                reason: d.reason,
                                            });
                                        }
                                        let result = github::DedupeResult {
                                            canonical_external_id,
                                            duplicates: gh_dups,
                                            analysis_summary: dr
                                                .analysis_summary
                                                .unwrap_or_default(),
                                        };
                                        app.dedupe_reviewing_agent_id = Some(agent.id);
                                        app.dedupe_result = Some(result.clone());
                                        let canonical_idx = result
                                            .duplicates
                                            .iter()
                                            .position(|d| {
                                                d.external_id == result.canonical_external_id
                                            })
                                            .unwrap_or(0);
                                        app.dedupe_selected_canonical = canonical_idx;
                                        app.dedupe_selected_duplicates =
                                            vec![false; result.duplicates.len()];
                                        for (i, dup) in result.duplicates.iter().enumerate() {
                                            if i != canonical_idx && dup.confidence > 0.7 {
                                                app.dedupe_selected_duplicates[i] = true;
                                            }
                                        }
                                        app.dedupe_scroll = 0;
                                        app.push_state(AppState::DedupeReview);
                                    } else {
                                        app.status_message =
                                            "No duplicates found (from previous dedupe run)"
                                                .to_string();
                                        app.state = AppState::ShowStatus;
                                    }
                                } else {
                                    app.status_message =
                                        "Failed to fetch dedupe result".to_string();
                                    app.state = AppState::ShowStatus;
                                }
                            } else {
                                app.status_message = "Not connected to server".to_string();
                                app.state = AppState::ShowStatus;
                            }
                        } else {
                            app.status_message =
                                "Dedupe agent already running; check Agent view (a)".to_string();
                            app.state = AppState::ShowStatus;
                        }
                        return;
                    }
                }
                start_dedupe(app, None);
            }
            4 => {
                app.selected_slack_channel = 0;
                app.slack_channel_scroll = 0;
                app.state = AppState::SelectSlackChannel;
            }
            _ => {}
        }
    }
}

/// Launches a fix agent (local or remote based on agent_mode).
pub fn launch_fix_agent(app: &mut App, post_comment: bool) {
    let issue = match &app.current_issue {
        Some(i) => i.clone(),
        None => return,
    };

    log::debug!(
        "[AGENT] Launching fix agent for issue #{} (mode: {:?}, comment: {})",
        issue.number,
        app.agent_mode,
        post_comment
    );
    let additional_prompt = if app.agent_prompt_buffer.trim().is_empty() {
        None
    } else {
        Some(app.agent_prompt_buffer.trim().to_string())
    };

    match app.agent_mode {
        AgentMode::Local => {
            launch_local_agent(app, &issue, additional_prompt.as_deref());
        }
        AgentMode::Remote => {
            launch_remote_agent(app, &issue, additional_prompt.as_deref(), post_comment);
        }
    }
}

fn launch_local_agent(app: &mut App, issue: &Issue, additional_prompt: Option<&str>) {
    log::debug!("[AGENT] Launching LOCAL agent for issue #{}", issue.number);
    let callback_token = generate_callback_token();
    let callback_url = std::env::var("POWERFIXER_CALLBACK_URL")
        .unwrap_or_else(|_| "https://powerfixer-callback.ngrok.io".to_string());

    let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let log_filename = format!("local_agent_{}_{}.log", issue.number, timestamp);
    let log_path = get_agents_log_dir().join(&log_filename);

    let base_prompt = build_fix_base_prompt(&issue.url, additional_prompt);

    let db_agent_id: Option<i32> = if let Some(ref client) = app.agent_client {
        let req = CreateLocalAgentRequest {
            external_id: Some(issue.number.to_string()),
            issue_title: Some(issue.title.clone()),
            issue_url: Some(issue.url.clone()),
            prompt: base_prompt.clone(),
            log_path: Some(log_path.to_string_lossy().to_string()),
            callback_token: Some(callback_token.clone()),
        };
        match client.create_local_agent(req) {
            Ok(resp) => resp.id,
            Err(e) => {
                app.status_message = format!("Failed to create server record: {}", e);
                app.state = AppState::ShowStatus;
                return;
            }
        }
    } else {
        None
    };

    let full_prompt = if db_agent_id.is_some() {
        build_remote_agent_prompt(&base_prompt, &callback_token, &callback_url)
    } else {
        base_prompt.clone()
    };

    app.last_agent_prompt = full_prompt.clone();
    log_action(app, "Launching Local Agent", Some(&full_prompt));
    app.agent_prompt_buffer.clear();
    app.agent_prompt_cursor = 0;

    let log_file = match File::create(&log_path) {
        Ok(f) => f,
        Err(e) => {
            app.status_message = format!("Failed to create log file: {}", e);
            app.state = AppState::ShowStatus;
            return;
        }
    };
    let log_file_err = match log_file.try_clone() {
        Ok(f) => f,
        Err(e) => {
            app.status_message = format!("Failed to clone log file: {}", e);
            app.state = AppState::ShowStatus;
            return;
        }
    };

    let mcp_servers = fetch_mcp_server_ids();
    let mut args: Vec<&str> = vec!["agent", "run", "--output-format", "json"];
    for uuid in &mcp_servers {
        args.push("--mcp-server");
        args.push(uuid);
    }
    args.push("--prompt");
    args.push(&full_prompt);

    let child = unsafe {
        Command::new(config::local_agent_bin())
            .args(&args)
            .stdout(Stdio::from(log_file))
            .stderr(Stdio::from(log_file_err))
            .pre_exec(|| {
                libc::setsid();
                Ok(())
            })
            .spawn()
    };

    match child {
        Ok(child) => {
            if let (Some(ref client), Some(agent_id)) = (&app.agent_client, db_agent_id) {
                let pid = child.id() as i32;
                let _ = client.update_local_agent_pid(agent_id, pid);
            }
            app.processed_issues.push(issue.number);
            app.status_message = format!(
                "Local agent launched (PID {}, DB ID {}). Log: {}",
                child.id(),
                db_agent_id
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "none".to_string()),
                log_path.display()
            );
        }
        Err(e) => {
            app.status_message = format!("Failed to launch local agent: {}", e);
        }
    }
    app.state = AppState::ShowStatus;
}

fn build_fix_base_prompt(issue_url: &str, additional_prompt: Option<&str>) -> String {
    let mut prompt = format!(
        "You are helping fix a GitHub issue. The issue URL is: {}\n\n\
         Please analyze this issue and implement a fix. Follow best practices and \
         ensure the code compiles and tests pass.",
        issue_url
    );
    if let Some(additional) = additional_prompt {
        if !additional.is_empty() {
            prompt.push_str("\n\nAdditional context from the user:\n");
            prompt.push_str(additional);
        }
    }
    prompt
}

fn build_remote_agent_prompt(
    base_prompt: &str,
    callback_token: &str,
    callback_url: &str,
) -> String {
    format!(
        "{}\n\n\
         When you complete or make progress on this task, please report your status \
         by making an HTTP POST request to {}/api/v1/agent/status with a JSON body \
         containing: {{\"token\": \"{}\", \"status\": \"<your_status>\", \
         \"message\": \"<details>\"}}. Status can be 'in_progress', 'completed', or 'failed'.",
        base_prompt, callback_url, callback_token
    )
}

fn launch_remote_agent(
    app: &mut App,
    issue: &Issue,
    additional_prompt: Option<&str>,
    post_comment: bool,
) {
    let agent_client = match &app.agent_client {
        Some(c) => c.clone(),
        None => {
            log::debug!("[ERROR] Cannot launch remote agent: no agent client");
            app.brief_error = Some(("No agent client configured.".to_string(), Instant::now()));
            app.agent_prompt_buffer.clear();
            return;
        }
    };

    log::debug!("[AGENT] Launching REMOTE agent for issue #{}", issue.number);

    log_action(app, "Launching Remote Agent", additional_prompt);
    app.agent_prompt_buffer.clear();

    app.pending_launches.push(PendingLaunch {
        issue_number: issue.number,
        agent_type: "fix".to_string(),
        started_at: Instant::now(),
    });

    app.processed_issues.push(issue.number);

    let tx = app.bg_tx.clone();
    let issue_number = issue.number;
    let issue_url = issue.url.clone();
    let repo = app.repo.clone();
    let additional = additional_prompt.map(|s| s.to_string());
    std::thread::spawn(move || {
        let request = LaunchAgentRequest {
            external_id: issue_number.to_string(),
            repo: repo.clone(),
            agent_type: "fix".to_string(),
            issue_url: Some(issue_url),
            issue_title: None,
            issue_body: None,
            additional_prompt: additional,
            secrets: None,
            custom_prompt: None,
        };

        let result = agent_client
            .launch_agent(request)
            .map(|(task_id, prompt)| LaunchTaskResponse { task_id, prompt });

        if result.is_ok() && post_comment {
            let comment_text = "An [Oz Agent](https://oz.warp.dev) is investigating this issue.";
            github::add_comment(&repo, issue_number, comment_text);
            agent_client.log_issue_action(LogIssueActionRequest {
                external_id: issue_number.to_string(),
                repo: repo.clone(),
                action_type: IssueActionType::Comment,
                label: None,
                comment: Some(comment_text.to_string()),
                performed_by: "powerfixer".to_string(),
            });
        }
        let _ = tx.send(BackgroundResult::LaunchedAgent(
            issue_number,
            "fix".to_string(),
            result,
        ));
    });

    app.agent_prompt_buffer.clear();
    app.agent_prompt_cursor = 0;
    app.clear_nav_stack();
    app.state = AppState::SelectAction;
}

/// Goes back to the previous issue in history.
pub fn go_back_issue(app: &mut App) {
    if let Some(previous_issue) = app.issue_history.pop() {
        if let Some(current) = app.current_issue.take() {
            app.processed_issues.retain(|&n| n != current.number);
        }
        app.current_issue = Some(previous_issue);
        app.selected_action = 0;
        app.action_scroll = 0;
        app.issue_scroll = 0;
        app.current_issue_task_state = None;
        app.current_issue_session_url = None;
    } else {
        app.status_message = "No previous issue in history".to_string();
        app.state = AppState::ShowStatus;
    }
}

/// Loads issues for the inbox view based on current filter and page.
pub fn load_issues_inbox(app: &mut App) {
    let filter = app.issue_inbox_filter;
    let page = app.issues_inbox_page;
    let tx = app.bg_tx.clone();
    app.issues_inbox_loading = true;

    match filter {
        IssueInboxFilter::AgentCandidates => {
            let issue_numbers: Vec<u32> = app
                .ready_for_agent_candidates
                .iter()
                .filter_map(|c| c.external_id.parse::<u32>().ok())
                .collect();
            let repo = app.repo.clone();
            std::thread::spawn(move || {
                let mut issues = Vec::new();
                for num in issue_numbers {
                    if let Some(issue) = fetch_issue(&repo, num) {
                        issues.push(issue);
                    }
                }
                let _ = tx.send(BackgroundResult::IssuesInboxLoaded(issues, false));
            });
        }
        IssueInboxFilter::HasAgent => {
            let mut issue_numbers: Vec<u32> = Vec::new();
            for info in &app.cached_agents {
                if let Some(issue_num) = info.issue_number_u32() {
                    if !issue_numbers.contains(&issue_num) {
                        issue_numbers.push(issue_num);
                    }
                }
            }
            let repo = app.repo.clone();
            std::thread::spawn(move || {
                let mut issues = Vec::new();
                for num in issue_numbers {
                    if let Some(issue) = fetch_issue(&repo, num) {
                        issues.push(issue);
                    }
                }
                let _ = tx.send(BackgroundResult::IssuesInboxLoaded(issues, false));
            });
        }
        IssueInboxFilter::HasPR => {
            let mut issue_numbers: Vec<u32> = Vec::new();
            for info in &app.cached_agents {
                if info.pr_url.is_some() {
                    if let Some(issue_num) = info.issue_number_u32() {
                        if !issue_numbers.contains(&issue_num) {
                            issue_numbers.push(issue_num);
                        }
                    }
                }
            }
            let repo = app.repo.clone();
            std::thread::spawn(move || {
                let mut issues = Vec::new();
                for num in issue_numbers {
                    if let Some(issue) = fetch_issue(&repo, num) {
                        issues.push(issue);
                    }
                }
                let _ = tx.send(BackgroundResult::IssuesInboxLoaded(issues, false));
            });
        }
        IssueInboxFilter::TriageRun => {
            let issue_numbers: Vec<u32> = app
                .triage_run_filter_issues
                .iter()
                .map(|n| *n as u32)
                .collect();
            let repo = app.repo.clone();
            std::thread::spawn(move || {
                let mut issues = Vec::new();
                for num in issue_numbers {
                    if let Some(issue) = fetch_issue(&repo, num) {
                        issues.push(issue);
                    }
                }
                let _ = tx.send(BackgroundResult::IssuesInboxLoaded(issues, false));
            });
        }
        IssueInboxFilter::Overdue => {
            let repo = app.repo.clone();
            let page_size = calculate_issues_inbox_page_size();
            let target_count = (page + 1) * page_size + 1;
            std::thread::spawn(move || {
                let issues = fetch_issues_filtered(&repo, target_count, None, |issue| {
                    is_overdue(issue, TEAM_MEMBERS)
                });
                let has_more = issues.len() > page * page_size + page_size;
                let page_issues: Vec<Issue> = issues
                    .into_iter()
                    .skip(page * page_size)
                    .take(page_size)
                    .collect();
                let _ = tx.send(BackgroundResult::IssuesInboxLoaded(page_issues, has_more));
            });
        }
        _ => {
            let repo = app.repo.clone();
            std::thread::spawn(move || {
                let github_filter = match filter {
                    IssueInboxFilter::Untriaged => IssueFilter::Untriaged,
                    IssueInboxFilter::WaitingUser => IssueFilter::WaitingUser,
                    IssueInboxFilter::WaitingWarper => IssueFilter::WaitingWarper,
                    IssueInboxFilter::Triaged => IssueFilter::Triaged,
                    IssueInboxFilter::All => IssueFilter::All,
                    _ => IssueFilter::All,
                };
                let page_size = calculate_issues_inbox_page_size();
                let skip = page * page_size;
                let (issues, has_more) = fetch_issues_exact(&repo, github_filter, page_size, skip);
                let _ = tx.send(BackgroundResult::IssuesInboxLoaded(issues, has_more));
            });
        }
    }
}
