//! WebSocket message types shared between TUI client and server.
//!
//! Defines the protocol for real-time communication including agent updates,
//! triage run notifications, and inbox state changes.

use serde::{Deserialize, Serialize};

/// WebSocket message envelope for client-server communication.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum WsMessage {
    /// Agent created or updated - client should upsert by id
    #[serde(rename = "agent_update")]
    AgentUpdate { agent: Box<AgentInfo> },
    /// Agent deleted - client should remove by id
    #[serde(rename = "agent_deleted")]
    AgentDeleted { agent_id: i32 },
    /// Triage run created or updated
    #[serde(rename = "triage_run_update")]
    TriageRunUpdate { triage_run: TriageRunInfo },
    /// Inbox state changed
    #[serde(rename = "inbox_state_update")]
    InboxStateUpdate { inbox_state: InboxStateInfo },
    #[serde(rename = "ping")]
    Ping,
    #[serde(rename = "pong")]
    Pong,
}

/// Unified agent information from the server, covering fix, dedupe, and triage agents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInfo {
    pub id: i32,
    pub agent_type: String,
    pub execution_mode: String,
    pub trigger_issue_id: Option<i32>,
    pub trigger_issue_number: Option<String>,
    pub trigger_issue_title: Option<String>,
    pub trigger_issue_url: Option<String>,
    pub task_id: Option<String>,
    pub task_state: String,
    pub session_url: Option<String>,
    pub branch_name: Option<String>,
    pub pr_url: Option<String>,
    pub summary: Option<String>,
    pub started_at: String,
    // Trigger source (tui, github_webhook)
    #[serde(default)]
    pub trigger_source: Option<String>,
    // Local agent fields
    #[serde(default)]
    pub pid: Option<i32>,
    #[serde(default)]
    pub log_path: Option<String>,
    // Triage agent fields
    #[serde(default)]
    pub external_ids: Option<Vec<String>>,
    #[serde(default)]
    pub triage_results: Option<Vec<TriageResultInfo>>,
    // Dedupe agent fields
    #[serde(default)]
    pub dedupe_result: Option<DedupeResultInfoWs>,
}

impl AgentInfo {
    pub fn is_fix(&self) -> bool {
        self.agent_type == "fix"
    }

    pub fn is_dedupe(&self) -> bool {
        self.agent_type == "dedupe"
    }

    pub fn is_triage(&self) -> bool {
        self.agent_type == "triage"
    }

    pub fn is_local(&self) -> bool {
        self.execution_mode == "local"
    }

    #[allow(dead_code)]
    pub fn is_remote(&self) -> bool {
        self.execution_mode == "remote"
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self.task_state.to_uppercase().as_str(),
            "SUCCEEDED" | "SUCCESS" | "FAILED" | "FAILURE" | "COMPLETED"
        )
    }

    pub fn issue_number_u32(&self) -> Option<u32> {
        self.trigger_issue_number
            .as_ref()
            .and_then(|s| s.parse().ok())
    }

    /// Get triage external IDs
    pub fn triage_external_ids(&self) -> Option<Vec<String>> {
        self.external_ids.clone()
    }

    /// Check if agent was triggered from GitHub webhook
    pub fn is_from_github_webhook(&self) -> bool {
        self.trigger_source
            .as_ref()
            .map(|s| s == "github_webhook")
            .unwrap_or(false)
    }
}

/// Outcome of triage evaluation for an issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TriageResultType {
    Candidate,
    Rejected,
}

/// Result of triage analysis for a single issue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageResultInfo {
    pub external_id: String,
    pub result: TriageResultType,
    pub reason: String,
}

/// Dedupe analysis result delivered via WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupeResultInfoWs {
    pub canonical_issue_url: String,
    pub analysis_summary: Option<String>,
    pub duplicates: Vec<DuplicateCandidateInfoWs>,
    #[serde(default)]
    pub is_addressed: bool,
    #[serde(default)]
    pub addressed_at: Option<String>,
    #[serde(default)]
    pub closures: Vec<DedupeClosureInfoWs>,
}

/// A closure record from a dedupe run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupeClosureInfoWs {
    pub closed_issue_url: String,
    pub closed_issue_number: u32,
    pub closed_at: String,
}

/// A potential duplicate issue identified by dedupe analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateCandidateInfoWs {
    pub issue_url: String,
    pub confidence: f32,
    pub reason: String,
}

/// Information about a power triage batch run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageRunInfo {
    pub id: i32,
    pub started_at: String,
    pub min_external_id: String,
    pub max_external_id: String,
    pub agent_ids: Vec<i32>,
}

/// Tracks whether an agent has been archived in the inbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxStateInfo {
    pub agent_id: i32,
    pub is_archived: bool,
}
