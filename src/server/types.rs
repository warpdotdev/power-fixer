//! Request and response types for PowerFixer server API.
//!
//! Contains DTOs for agent launching, task polling, triage operations,
//! and dedupe management.

use serde::{Deserialize, Serialize};
use std::fmt;

pub use crate::server::ws_types::{AgentInfo, InboxStateInfo, TriageRunInfo};

/// Centralized error type for server communication failures.
#[derive(Debug, Clone)]
pub enum ServerError {
    NetworkUnreachable(String),
    RequestFailed(String),
    ParseError(String),
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServerError::NetworkUnreachable(msg) => write!(f, "Server unreachable: {}", msg),
            ServerError::RequestFailed(msg) => write!(f, "Request failed: {}", msg),
            ServerError::ParseError(msg) => write!(f, "Parse error: {}", msg),
        }
    }
}

impl ServerError {
    pub fn is_network_error(&self) -> bool {
        matches!(self, ServerError::NetworkUnreachable(_))
    }
}

/// Response from launching an agent task via Warp API.
#[derive(Debug, Clone, Deserialize)]
pub struct LaunchTaskResponse {
    pub task_id: String,
    pub prompt: Option<String>,
}

/// Events emitted by the agent client for the TUI to handle.
#[derive(Debug, Clone)]
pub enum AgentEvent {
    Launched {
        task_id: String,
        issue_number: u32,
    },
    AgentUpdate(Box<AgentInfo>),
    AgentDeleted {
        agent_id: i32,
    },
    TriageRunUpdate(TriageRunInfo),
    InboxStateUpdate(InboxStateInfo),
    PolledStatuses(Vec<PolledStatus>),
    WebSocketConnected,
    WebSocketDisconnected,
    ConnectionStateChanged {
        connected: bool,
        error: Option<String>,
    },
    Error(String),
}

/// Status of a polled task from the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolledStatus {
    pub task_id: String,
    pub state: String,
    pub session_link: Option<String>,
}

/// Request to launch an agent (fix or dedupe). Triage agents use `/triage/run`.
#[derive(Debug, Clone, Serialize)]
pub struct LaunchAgentRequest {
    pub external_id: String,
    pub repo: String,
    pub agent_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub additional_prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_prompt: Option<String>,
}

/// Response from the server after launching an agent.
#[derive(Debug, Clone, Deserialize)]
pub struct LaunchAgentResponse {
    pub success: bool,
    pub task_id: Option<String>,
    pub message: String,
    pub prompt: Option<String>,
}

/// Detailed status of a single task.
#[derive(Debug, Clone, Deserialize)]
pub struct TaskStatusResponse {
    #[allow(dead_code)]
    pub task_id: String,
    pub state: String,
    #[allow(dead_code)]
    pub session_link: Option<String>,
    pub result: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct PollRequest {
    pub task_ids: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct PollResponse {
    pub statuses: Vec<PolledStatus>,
}

/// Complete state snapshot from the server (agents, triage runs, inbox states).
#[derive(Debug, Clone, Deserialize)]
pub struct FullStateResponse {
    pub agents: Vec<AgentInfo>,
    pub triage_runs: Vec<TriageRunInfo>,
    pub inbox_states: Vec<InboxStateInfo>,
}

/// A duplicate issue candidate with confidence score.
#[derive(Debug, Clone, Deserialize)]
pub struct DuplicateCandidateInfo {
    pub issue_url: String,
    pub issue_number: u32,
    pub confidence: f32,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct GenericResponse {
    pub success: bool,
    pub message: String,
}

/// Summary of a triage run for display.
#[derive(Debug, Clone, Deserialize)]
pub struct TriageRunSummaryResponse {
    pub run_date: String,
    pub min_external_id: String,
    pub max_external_id: String,
    pub issue_count: i64,
    pub agent_count: i64,
    #[serde(default)]
    pub candidates_count: i64,
    #[serde(default)]
    pub rejected_count: i64,
}

/// Collection of triage run summaries.
#[derive(Debug, Clone, Deserialize)]
pub struct TriageSummaryResponse {
    pub runs: Vec<TriageRunSummaryResponse>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeleteTriageHistoryResponse {
    #[allow(dead_code)]
    pub success: bool,
    #[allow(dead_code)]
    pub deleted_count: u64,
    pub message: String,
}

/// Statistics about triage coverage across issues.
#[derive(Debug, Clone, Deserialize)]
pub struct TriageCoverageResponse {
    pub examined_count: i64,
    pub candidates_count: i64,
    #[allow(dead_code)]
    pub rejected_count: i64,
    #[allow(dead_code)]
    pub agent_assigned_count: i64,
    pub min_triaged: Option<String>,
    pub max_triaged: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct UpdateAgentInboxStateRequest {
    pub agent_id: i32,
    pub is_archived: bool,
}

/// Request to create a local agent record on the server.
#[derive(Debug, Clone, Serialize)]
pub struct CreateLocalAgentRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_url: Option<String>,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateLocalAgentResponse {
    #[allow(dead_code)]
    pub success: bool,
    pub id: Option<i32>,
    #[allow(dead_code)]
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct UpdatePidRequest {
    pub pid: i32,
}

/// Request to create a triage run with multiple agent batches.
#[derive(Debug, Clone, Serialize)]
pub struct CreateTriageRunRequest {
    pub repo: String,
    pub agents: Vec<TriageAgentSpec>,
}

/// Specification for a single triage agent's issue batch.
#[derive(Debug, Clone, Serialize)]
pub struct TriageAgentSpec {
    pub external_ids: Vec<String>,
}

/// Response from creating a triage run.
#[derive(Debug, Clone, Deserialize)]
pub struct CreateTriageRunResponse {
    pub success: bool,
    pub run_id: Option<i32>,
    pub agent_ids: Vec<i32>,
    pub task_ids: Vec<String>,
    pub message: String,
}

/// List of issues to exclude from triage (already processed).
#[derive(Debug, Clone, Deserialize)]
pub struct ExcludedIssuesResponse {
    pub external_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[allow(dead_code)]
pub(crate) struct CreateTriageHistoryRequest {
    pub external_id: String,
    pub triage_agent_id: Option<i32>,
    pub result: String,
    pub rejection_reason: Option<String>,
}

/// Response containing dedupe analysis results.
#[derive(Debug, Clone, Deserialize)]
pub struct DedupeResultResponse {
    pub found: bool,
    pub canonical_issue_url: Option<String>,
    pub canonical_issue_number: Option<u32>,
    pub duplicates: Vec<DuplicateCandidateInfo>,
    pub analysis_summary: Option<String>,
}

/// An issue identified as a good agent candidate.
#[derive(Debug, Clone, Deserialize)]
pub struct TriageCandidateInfoResponse {
    pub external_id: String,
    pub title: Option<String>,
    #[allow(dead_code)]
    pub triaged_at: String,
}

/// An issue rejected by triage with reason.
#[derive(Debug, Clone, Deserialize)]
pub struct TriageRejectedInfoResponse {
    pub external_id: String,
    pub title: Option<String>,
    pub reason: Option<String>,
    #[allow(dead_code)]
    pub triaged_at: String,
}

/// Combined triage results (candidates and rejected issues).
#[derive(Debug, Clone, Deserialize)]
pub struct TriageResultsResponse {
    pub candidates: Vec<TriageCandidateInfoResponse>,
    pub rejected: Vec<TriageRejectedInfoResponse>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CreateDedupeClosureRequest {
    pub source_external_id: String,
    pub closed_external_id: String,
    pub canonical_external_id: String,
}

/// Type of action taken on an issue (matches server's issue_action_type enum).
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueActionType {
    Comment,
    Close,
    LabelAdd,
    LabelRemove,
    Assign,
    Other,
}

/// Request to log an action taken on an issue.
#[derive(Debug, Clone, Serialize)]
pub struct LogIssueActionRequest {
    pub external_id: String,
    pub repo: String,
    pub action_type: IssueActionType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    pub performed_by: String,
}
