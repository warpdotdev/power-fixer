//! HTTP and WebSocket client for the PowerFixer server.
//!
//! Provides `AgentClient` which handles agent launching, status polling,
//! inbox management, and real-time WebSocket updates.

use futures_util::{SinkExt, StreamExt};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
};

use crate::server::types::{
    CreateDedupeClosureRequest, CreateTriageHistoryRequest, PollRequest, PollResponse,
    UpdateAgentInboxStateRequest, UpdatePidRequest,
};
use crate::server::ws_types::WsMessage;

pub use crate::server::types::{
    AgentEvent, AgentInfo, CreateLocalAgentRequest, CreateLocalAgentResponse,
    CreateTriageRunRequest, CreateTriageRunResponse, DedupeResultResponse,
    DeleteTriageHistoryResponse, DuplicateCandidateInfo, ExcludedIssuesResponse, FullStateResponse,
    GenericResponse, InboxStateInfo, IssueActionType, LaunchAgentRequest, LaunchAgentResponse,
    LogIssueActionRequest, PolledStatus, TaskStatusResponse, TriageAgentSpec,
    TriageCandidateInfoResponse, TriageCoverageResponse, TriageRejectedInfoResponse,
    TriageResultsResponse, TriageRunInfo, TriageRunSummaryResponse, TriageSummaryResponse,
};

const POLL_INTERVAL: Duration = Duration::from_secs(30);
const WS_RECONNECT_INTERVAL: Duration = Duration::from_secs(5);

/// Client for communicating with the PowerFixer server via HTTP and WebSocket.
#[derive(Clone)]
pub struct AgentClient {
    base_url: String,
    auth_token: Option<Arc<String>>,
    event_tx: Sender<AgentEvent>,
    active_task_ids: Arc<Mutex<Vec<String>>>,
    polling_active: Arc<Mutex<bool>>,
}

impl AgentClient {
    /// Creates a new client and returns it along with an event receiver.
    /// If auth_token is provided, it will be included as a Bearer token in all requests.
    pub fn new(base_url: String, auth_token: Option<String>) -> (Self, Receiver<AgentEvent>) {
        let (event_tx, event_rx) = mpsc::channel();
        let client = AgentClient {
            base_url,
            auth_token: auth_token.map(Arc::new),
            event_tx,
            active_task_ids: Arc::new(Mutex::new(Vec::new())),
            polling_active: Arc::new(Mutex::new(false)),
        };
        (client, event_rx)
    }

    fn build_http_client(&self, timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
        let mut builder =
            reqwest::blocking::Client::builder().timeout(Duration::from_secs(timeout_secs));

        if let Some(ref token) = self.auth_token {
            let mut headers = reqwest::header::HeaderMap::new();
            let auth_value = format!("Bearer {}", token);
            headers.insert(
                reqwest::header::AUTHORIZATION,
                reqwest::header::HeaderValue::from_str(&auth_value)
                    .map_err(|e| format!("Invalid auth token: {}", e))?,
            );
            builder = builder.default_headers(headers);
        }

        builder
            .build()
            .map_err(|e| format!("Failed to create HTTP client: {}", e))
    }

    /// Launches an agent and returns the task ID and prompt on success.
    pub fn launch_agent(
        &self,
        request: LaunchAgentRequest,
    ) -> Result<(String, Option<String>), String> {
        let url = format!("{}/api/v1/agent/launch", self.base_url);
        log::debug!(
            "[AGENT_CLIENT] Launching agent for issue #{}",
            request.external_id
        );

        let client = self.build_http_client(60)?;

        let response = client
            .post(&url)
            .json(&request)
            .send()
            .map_err(|e| format!("Launch request failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Launch failed: {} - {}", status, body));
        }

        let launch_response: LaunchAgentResponse = response
            .json()
            .map_err(|e| format!("Failed to parse launch response: {}", e))?;

        if !launch_response.success {
            return Err(launch_response.message);
        }

        let task_id = launch_response
            .task_id
            .ok_or_else(|| "No task_id in response".to_string())?;

        log::debug!("[AGENT_CLIENT] Agent launched: task_id={}", task_id);

        if let Ok(mut ids) = self.active_task_ids.lock() {
            if !ids.contains(&task_id) {
                ids.push(task_id.clone());
            }
        }

        let _ = self.event_tx.send(AgentEvent::Launched {
            task_id: task_id.clone(),
            issue_number: request.external_id.parse().unwrap_or(0),
        });

        Ok((task_id, launch_response.prompt))
    }

    /// Gets the current status of a task by ID.
    pub fn get_task(&self, task_id: &str) -> Result<TaskStatusResponse, String> {
        let url = format!("{}/api/v1/agent/task/{}", self.base_url, task_id);
        log::debug!("[AGENT_CLIENT] Getting task status for {}", task_id);

        let client = self.build_http_client(30)?;

        let response = client
            .get(&url)
            .send()
            .map_err(|e| format!("Get task request failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Get task failed: {} - {}", status, body));
        }

        let task_response: TaskStatusResponse = response
            .json()
            .map_err(|e| format!("Failed to parse task response: {}", e))?;

        log::debug!(
            "[AGENT_CLIENT] Task {} state: {}",
            task_id,
            task_response.state
        );

        Ok(task_response)
    }

    /// Polls status for multiple tasks in a single request.
    pub fn poll_statuses(&self, task_ids: &[String]) -> Result<Vec<PolledStatus>, String> {
        if task_ids.is_empty() {
            return Ok(vec![]);
        }

        let url = format!("{}/api/v1/agent/poll", self.base_url);
        log::debug!("[AGENT_CLIENT] Polling {} task(s)", task_ids.len());

        let client = self.build_http_client(30)?;

        let request = PollRequest {
            task_ids: task_ids.to_vec(),
        };

        let response = client
            .post(&url)
            .json(&request)
            .send()
            .map_err(|e| format!("Poll request failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Poll failed: {} - {}", status, body));
        }

        let poll_response: PollResponse = response
            .json()
            .map_err(|e| format!("Failed to parse poll response: {}", e))?;

        log::debug!(
            "[AGENT_CLIENT] Received {} status(es)",
            poll_response.statuses.len()
        );

        Ok(poll_response.statuses)
    }

    /// Fetches the complete state snapshot from the server.
    pub fn get_state(&self) -> Result<FullStateResponse, String> {
        let url = format!("{}/api/v1/state", self.base_url);
        log::debug!("[AGENT_CLIENT] Getting full state from server");

        let client = self.build_http_client(60)?;

        let response = client
            .get(&url)
            .send()
            .map_err(|e| format!("Get state request failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Get state failed: {} - {}", status, body));
        }

        response
            .json()
            .map_err(|e| format!("Failed to parse state response: {}", e))
    }

    /// Updates whether an agent is archived in the inbox.
    pub fn update_agent_inbox_state(&self, agent_id: i32, is_archived: bool) -> Result<(), String> {
        let url = format!("{}/api/v1/inbox/agent", self.base_url);

        let client = self.build_http_client(30)?;

        let request = UpdateAgentInboxStateRequest {
            agent_id,
            is_archived,
        };

        let response = client
            .post(&url)
            .json(&request)
            .send()
            .map_err(|e| format!("Update agent inbox state failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!(
                "Update agent inbox state failed: {} - {}",
                status, body
            ));
        }

        Ok(())
    }

    /// Deletes an agent record from the server.
    pub fn delete_agent(&self, agent_id: i32) -> Result<(), String> {
        let url = format!("{}/api/v1/agent/{}", self.base_url, agent_id);

        let client = self.build_http_client(30)?;

        let response = client
            .delete(&url)
            .send()
            .map_err(|e| format!("Delete agent failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Delete agent failed: {} - {}", status, body));
        }

        Ok(())
    }

    #[allow(dead_code)]
    pub fn delete_agent_assignment(&self, issue_number: u32) -> Result<(), String> {
        let url = format!("{}/api/v1/agent/assignment/{}", self.base_url, issue_number);

        let client = self.build_http_client(30)?;

        let response = client
            .delete(&url)
            .send()
            .map_err(|e| format!("Delete assignment failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Delete assignment failed: {} - {}", status, body));
        }

        Ok(())
    }

    /// Creates a local agent record on the server.
    pub fn create_local_agent(
        &self,
        request: CreateLocalAgentRequest,
    ) -> Result<CreateLocalAgentResponse, String> {
        let url = format!("{}/api/v1/local-agent", self.base_url);

        let client = self.build_http_client(30)?;

        let response = client
            .post(&url)
            .json(&request)
            .send()
            .map_err(|e| format!("Create local agent failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Create local agent failed: {} - {}", status, body));
        }

        response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))
    }

    #[allow(dead_code)]
    pub fn delete_local_agent(&self, id: i32) -> Result<(), String> {
        let url = format!("{}/api/v1/local-agent/{}", self.base_url, id);

        let client = self.build_http_client(30)?;

        let response = client
            .delete(&url)
            .send()
            .map_err(|e| format!("Delete local agent failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Delete local agent failed: {} - {}", status, body));
        }

        Ok(())
    }

    /// Updates the PID for a local agent.
    pub fn update_local_agent_pid(&self, id: i32, pid: i32) -> Result<(), String> {
        let url = format!("{}/api/v1/local-agent/{}/pid", self.base_url, id);

        let client = self.build_http_client(30)?;

        let response = client
            .patch(&url)
            .json(&UpdatePidRequest { pid })
            .send()
            .map_err(|e| format!("Update PID failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Update PID failed: {} - {}", status, body));
        }

        Ok(())
    }

    /// Deletes a triage agent by task ID.
    pub fn delete_triage_agent(&self, task_id: &str) -> Result<(), String> {
        let url = format!("{}/api/v1/triage-agent/{}", self.base_url, task_id);

        let client = self.build_http_client(30)?;

        let response = client
            .delete(&url)
            .send()
            .map_err(|e| format!("Delete triage agent failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Delete triage agent failed: {} - {}", status, body));
        }

        Ok(())
    }

    /// Creates a triage run with multiple agents, each analyzing a batch of issues.
    /// This is the single endpoint for launching power triage - it handles
    /// prompt generation, Warp API calls, and all database record creation.
    pub fn create_triage_run(
        &self,
        request: CreateTriageRunRequest,
    ) -> Result<CreateTriageRunResponse, String> {
        let url = format!("{}/api/v1/triage/run", self.base_url);
        log::debug!(
            "[AGENT_CLIENT] Creating triage run with {} agents",
            request.agents.len()
        );

        let client = self.build_http_client(120)?;

        let response = client
            .post(&url)
            .json(&request)
            .send()
            .map_err(|e| format!("Create triage run failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Create triage run failed: {} - {}", status, body));
        }

        let triage_response: CreateTriageRunResponse = response
            .json()
            .map_err(|e| format!("Failed to parse triage run response: {}", e))?;

        if !triage_response.success {
            return Err(triage_response.message);
        }

        log::debug!(
            "[AGENT_CLIENT] Triage run created: run_id={:?}, agents={}",
            triage_response.run_id,
            triage_response.agent_ids.len()
        );

        Ok(triage_response)
    }

    /// Gets issues to exclude from triage (recently processed).
    pub fn get_excluded_issues(&self, days: i32) -> Result<Vec<String>, String> {
        let url = format!(
            "{}/api/v1/triage/excluded-issues?days={}",
            self.base_url, days
        );

        let client = self.build_http_client(30)?;

        let response = client
            .get(&url)
            .send()
            .map_err(|e| format!("Get excluded issues failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Get excluded issues failed: {} - {}", status, body));
        }

        let resp: ExcludedIssuesResponse = response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))?;

        Ok(resp.external_ids)
    }

    #[allow(dead_code)]
    pub fn record_triage_history(
        &self,
        issue_number: i32,
        triage_agent_id: Option<i32>,
        result: &str,
        rejection_reason: Option<String>,
    ) -> Result<(), String> {
        let url = format!("{}/api/v1/triage/history", self.base_url);

        let client = self.build_http_client(30)?;

        let request = CreateTriageHistoryRequest {
            external_id: issue_number.to_string(),
            triage_agent_id,
            result: result.to_string(),
            rejection_reason,
        };

        let response = client
            .post(&url)
            .json(&request)
            .send()
            .map_err(|e| format!("Record triage history failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!(
                "Record triage history failed: {} - {}",
                status, body
            ));
        }

        Ok(())
    }

    /// Gets summary statistics for all triage runs.
    pub fn get_triage_summary(&self) -> Result<TriageSummaryResponse, String> {
        let url = format!("{}/api/v1/triage/summary", self.base_url);
        log::debug!("[AGENT_CLIENT] Getting triage summary from server");

        let client = self.build_http_client(30)?;

        let response = client
            .get(&url)
            .send()
            .map_err(|e| format!("Get triage summary failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Get triage summary failed: {} - {}", status, body));
        }

        response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))
    }

    /// Gets triage coverage statistics.
    pub fn get_triage_coverage(&self) -> Result<TriageCoverageResponse, String> {
        let url = format!("{}/api/v1/triage/coverage", self.base_url);
        log::debug!("[AGENT_CLIENT] Getting triage coverage from server");

        let client = self.build_http_client(30)?;

        let response = client
            .get(&url)
            .send()
            .map_err(|e| format!("Get triage coverage failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Get triage coverage failed: {} - {}", status, body));
        }

        response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))
    }

    /// Clears triage history for a specific date.
    pub fn clear_triage_history_by_date(
        &self,
        date: &str,
    ) -> Result<DeleteTriageHistoryResponse, String> {
        let url = format!("{}/api/v1/triage/history?date={}", self.base_url, date);
        log::debug!("[AGENT_CLIENT] Clearing triage history for date: {}", date);

        let client = self.build_http_client(30)?;

        let response = client
            .delete(&url)
            .send()
            .map_err(|e| format!("Clear triage history failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!(
                "Clear triage history failed: {} - {}",
                status, body
            ));
        }

        response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))
    }

    /// Gets dedupe analysis results for an agent.
    pub fn get_dedupe_result(&self, agent_id: i32) -> Result<DedupeResultResponse, String> {
        let url = format!("{}/api/v1/dedupe/{}", self.base_url, agent_id);

        let client = self.build_http_client(30)?;

        let response = client
            .get(&url)
            .send()
            .map_err(|e| format!("Get dedupe result failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Get dedupe result failed: {} - {}", status, body));
        }

        response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))
    }

    /// Records that an issue was closed as a duplicate.
    pub fn record_dedupe_closure(
        &self,
        source_external_id: &str,
        closed_external_id: &str,
        canonical_external_id: &str,
    ) -> Result<(), String> {
        let url = format!("{}/api/v1/dedupe/closure", self.base_url);

        let client = self.build_http_client(30)?;

        let request = CreateDedupeClosureRequest {
            source_external_id: source_external_id.to_string(),
            closed_external_id: closed_external_id.to_string(),
            canonical_external_id: canonical_external_id.to_string(),
        };

        let response = client
            .post(&url)
            .json(&request)
            .send()
            .map_err(|e| format!("Record dedupe closure failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!(
                "Record dedupe closure failed: {} - {}",
                status, body
            ));
        }

        Ok(())
    }

    /// Marks a dedupe as addressed (reviewed and acted upon by user).
    pub fn mark_dedupe_addressed(&self, agent_id: i32) -> Result<(), String> {
        let url = format!("{}/api/v1/dedupe/{}/addressed", self.base_url, agent_id);

        let client = self.build_http_client(30)?;

        let response = client
            .post(&url)
            .send()
            .map_err(|e| format!("Mark dedupe addressed failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!(
                "Mark dedupe addressed failed: {} - {}",
                status, body
            ));
        }

        Ok(())
    }

    /// Gets all triage results (candidates and rejected issues).
    pub fn get_triage_results(&self) -> Result<TriageResultsResponse, String> {
        let url = format!("{}/api/v1/triage/results", self.base_url);

        let client = self.build_http_client(30)?;

        let response = client
            .get(&url)
            .send()
            .map_err(|e| format!("Get triage results failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Get triage results failed: {} - {}", status, body));
        }

        response
            .json()
            .map_err(|e| format!("Failed to parse response: {}", e))
    }

    /// Logs an action taken on an issue to the server (fire-and-forget).
    /// This is non-blocking; failures are logged but don't affect the caller.
    pub fn log_issue_action(&self, request: LogIssueActionRequest) {
        let url = format!("{}/api/v1/issue/action", self.base_url);
        log::debug!(
            "[AGENT_CLIENT] Logging {:?} action for issue #{}",
            request.action_type,
            request.external_id
        );

        let auth_token = self.auth_token.clone();
        std::thread::spawn(move || {
            let mut builder = reqwest::blocking::Client::builder().timeout(Duration::from_secs(10));

            if let Some(ref token) = auth_token {
                let mut headers = reqwest::header::HeaderMap::new();
                if let Ok(auth_value) =
                    reqwest::header::HeaderValue::from_str(&format!("Bearer {}", token))
                {
                    headers.insert(reqwest::header::AUTHORIZATION, auth_value);
                    builder = builder.default_headers(headers);
                }
            }

            let client = match builder.build() {
                Ok(c) => c,
                Err(e) => {
                    log::warn!(
                        "[AGENT_CLIENT] Failed to create HTTP client for action log: {}",
                        e
                    );
                    return;
                }
            };

            match client.post(&url).json(&request).send() {
                Ok(response) => {
                    if !response.status().is_success() {
                        log::warn!(
                            "[AGENT_CLIENT] Failed to log issue action: {}",
                            response.status()
                        );
                    }
                }
                Err(e) => {
                    log::warn!("[AGENT_CLIENT] Failed to log issue action: {}", e);
                }
            }
        });
    }

    /// Caches issue titles on the server for display.
    pub fn cache_issue_titles(&self, issues: Vec<(u32, String)>) -> Result<(), String> {
        if issues.is_empty() {
            return Ok(());
        }

        let url = format!("{}/api/v1/issues/cache", self.base_url);

        let client = self.build_http_client(30)?;

        let request_body = serde_json::json!({
            "issues": issues.iter().map(|(num, title)| {
                serde_json::json!({
                    "issue_number": *num as i32,
                    "title": title
                })
            }).collect::<Vec<_>>()
        });

        let response = client
            .post(&url)
            .json(&request_body)
            .send()
            .map_err(|e| format!("Cache issue titles failed: {}", e))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().unwrap_or_default();
            return Err(format!("Cache issue titles failed: {} - {}", status, body));
        }

        Ok(())
    }

    /// Starts background polling and WebSocket listener.
    pub fn start_background_tasks(&self) {
        self.start_polling_loop();
        self.start_websocket_listener();
    }

    fn start_polling_loop(&self) {
        let client = self.clone();
        let polling_active = self.polling_active.clone();

        if let Ok(mut active) = polling_active.lock() {
            if *active {
                return;
            }
            *active = true;
        }

        std::thread::spawn(move || {
            log::debug!("[AGENT_CLIENT] Polling loop started (5 second interval)");
            loop {
                std::thread::sleep(POLL_INTERVAL);

                let task_ids: Vec<String> = client
                    .active_task_ids
                    .lock()
                    .map(|ids| ids.iter().filter(|_| true).cloned().collect())
                    .unwrap_or_default();

                if task_ids.is_empty() {
                    continue;
                }

                match client.poll_statuses(&task_ids) {
                    Ok(statuses) => {
                        if !statuses.is_empty() {
                            let _ = client.event_tx.send(AgentEvent::PolledStatuses(statuses));
                        }
                    }
                    Err(e) => {
                        log::debug!("[AGENT_CLIENT] Polling error: {}", e);
                    }
                }
            }
        });
    }

    fn start_websocket_listener(&self) {
        let ws_url = self
            .base_url
            .replace("http://", "ws://")
            .replace("https://", "wss://");
        let ws_url = format!("{}/ws", ws_url);
        let event_tx = self.event_tx.clone();
        let auth_token = self.auth_token.clone();

        std::thread::spawn(move || {
            let rt = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = event_tx.send(AgentEvent::Error(format!(
                        "Failed to create tokio runtime: {}",
                        e
                    )));
                    return;
                }
            };

            rt.block_on(async {
                loop {
                    log::debug!("[AGENT_CLIENT] Connecting to WebSocket: {}", ws_url);
                    match connect_ws(
                        &ws_url,
                        &event_tx,
                        auth_token.as_deref().map(|s| s.as_str()),
                    )
                    .await
                    {
                        Ok(_) => {
                            let _ = event_tx.send(AgentEvent::WebSocketDisconnected);
                            let _ = event_tx.send(AgentEvent::ConnectionStateChanged {
                                connected: false,
                                error: Some("WebSocket disconnected".to_string()),
                            });
                        }
                        Err(e) => {
                            let error_msg = format!("WebSocket error: {}", e);
                            let _ = event_tx.send(AgentEvent::Error(error_msg.clone()));
                            let _ = event_tx.send(AgentEvent::ConnectionStateChanged {
                                connected: false,
                                error: Some(error_msg),
                            });
                        }
                    }
                    log::debug!(
                        "[AGENT_CLIENT] WebSocket disconnected, reconnecting in {:?}...",
                        WS_RECONNECT_INTERVAL
                    );
                    tokio::time::sleep(WS_RECONNECT_INTERVAL).await;
                }
            });
        });
    }
}

async fn connect_ws(
    url: &str,
    tx: &Sender<AgentEvent>,
    auth_token: Option<&str>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let ws_stream = {
        let mut request = url
            .into_client_request()
            .map_err(|e| format!("Failed to build WebSocket request: {}", e))?;
        if let Some(token) = auth_token {
            request.headers_mut().insert(
                "Authorization",
                format!("Bearer {}", token)
                    .parse()
                    .map_err(|e| format!("Invalid auth token: {}", e))?,
            );
        }
        let (stream, _) = connect_async(request).await?;
        stream
    };
    let _ = tx.send(AgentEvent::WebSocketConnected);
    let _ = tx.send(AgentEvent::ConnectionStateChanged {
        connected: true,
        error: None,
    });
    log::debug!("[AGENT_CLIENT] WebSocket connected");

    let (mut write, mut read) = ws_stream.split();

    let ping_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            if let Ok(json) = serde_json::to_string(&WsMessage::Ping) {
                if write.send(Message::Text(json)).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(msg_result) = read.next().await {
        match msg_result {
            Ok(Message::Text(text)) => {
                log::debug!("[WS_RAW] Received: {}", text);
                if let Ok(ws_msg) = serde_json::from_str::<WsMessage>(&text) {
                    match ws_msg {
                        WsMessage::AgentUpdate { agent } => {
                            log::debug!(
                                "[AGENT_CLIENT] WebSocket agent update: id={} type={} state={}",
                                agent.id,
                                agent.agent_type,
                                agent.task_state
                            );
                            let _ = tx.send(AgentEvent::AgentUpdate(agent));
                        }
                        WsMessage::AgentDeleted { agent_id } => {
                            log::debug!("[AGENT_CLIENT] WebSocket agent deleted: id={}", agent_id);
                            let _ = tx.send(AgentEvent::AgentDeleted { agent_id });
                        }
                        WsMessage::TriageRunUpdate { triage_run } => {
                            log::debug!(
                                "[AGENT_CLIENT] WebSocket triage run update: id={}",
                                triage_run.id
                            );
                            let _ = tx.send(AgentEvent::TriageRunUpdate(triage_run));
                        }
                        WsMessage::InboxStateUpdate { inbox_state } => {
                            log::debug!("[AGENT_CLIENT] WebSocket inbox state update: agent_id={} archived={}", inbox_state.agent_id, inbox_state.is_archived);
                            let _ = tx.send(AgentEvent::InboxStateUpdate(inbox_state));
                        }
                        WsMessage::Pong => {}
                        WsMessage::Ping => {}
                    }
                }
            }
            Ok(Message::Close(_)) => {
                log::debug!("[AGENT_CLIENT] WebSocket received close frame");
                break;
            }
            Ok(Message::Ping(_)) => {}
            Ok(Message::Pong(_)) => {}
            Ok(_) => {}
            Err(e) => {
                log::debug!("[AGENT_CLIENT] WebSocket read error: {}", e);
                break;
            }
        }
    }

    ping_handle.abort();
    Ok(())
}
