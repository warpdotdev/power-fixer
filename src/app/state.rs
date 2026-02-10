//! Application state and type definitions.
//!
//! Contains the main `App` struct, `AppState` enum for the state machine,
//! and supporting types for background tasks and UI state.

use std::collections::{HashMap, HashSet};

use crate::app::theme::{Palette, ThemeMode};
use crate::app::ui::TIPS;
use crate::config;
use crate::server::{AgentClient, AgentInfo, InboxStateInfo, LaunchTaskResponse, TriageRunInfo};
use crate::services::github::{DedupeResult, Issue, IssueFilter};
use crate::services::slack::{SlackChannel, SlackUser};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;

fn random_tip_index() -> usize {
    rand::thread_rng().gen_range(0..TIPS.len())
}

/// Team member GitHub usernames and display names.
/// Used for @mention autocomplete in comments and for determining if issues are overdue.
/// Format: ("github-username", "Display Name")
pub const TEAM_MEMBERS: &[(&str, &str)] = &[];

/// Execution mode for launching agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentMode {
    Remote,
    Local,
}

/// Items in the home menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeMenuItem {
    TriageIssues,
    IssuesInbox,
    AgentInbox,
    PowerTriage,
    DebugLogs,
    DebugPrintCache,
    Quit,
}

impl HomeMenuItem {
    pub fn all() -> &'static [HomeMenuItem] {
        &[
            HomeMenuItem::IssuesInbox,
            HomeMenuItem::AgentInbox,
            HomeMenuItem::TriageIssues,
            HomeMenuItem::PowerTriage,
            HomeMenuItem::DebugLogs,
            HomeMenuItem::DebugPrintCache,
            HomeMenuItem::Quit,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            HomeMenuItem::TriageIssues => "Triage",
            HomeMenuItem::IssuesInbox => "Issues",
            HomeMenuItem::AgentInbox => "Agents",
            HomeMenuItem::PowerTriage => "Power Triage",
            HomeMenuItem::DebugLogs => "Logs",
            HomeMenuItem::DebugPrintCache => "Dump",
            HomeMenuItem::Quit => "Quit",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            HomeMenuItem::TriageIssues => "Issue-by-issue triage flow",
            HomeMenuItem::IssuesInbox => "Browse all GitHub issues",
            HomeMenuItem::AgentInbox => "View agent-assigned issues and status",
            HomeMenuItem::PowerTriage => "Launch batch agent triage",
            HomeMenuItem::DebugLogs => "View PowerFixer debug logs",
            HomeMenuItem::DebugPrintCache => "Dump agent cache state",
            HomeMenuItem::Quit => "Exit PowerFixer",
        }
    }

    pub fn is_debug(&self) -> bool {
        matches!(
            self,
            HomeMenuItem::DebugLogs | HomeMenuItem::DebugPrintCache
        )
    }
}

/// The current view/mode of the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    Home,
    SelectAction,
    SelectFilter,
    SelectLabelOnNext,
    OfferPostActionComment,
    PostActionComment,
    TriageComment,
    TriageLabel,
    AgentModeSelect,
    AgentPromptInput,
    DedupePromptInput,
    AgentLaunched,
    ShowStatus,
    Loading,
    ViewAgentIssues,
    AgentDetail,
    IssuesInbox,
    DedupeReview,
    DedupeConfirm,
    SelectSlackChannel,
    SlackCommentInput,
    OfferSlack,
    ViewLogTail,
    PowerTriageConfig,
    PowerTriageRunning,
    TriageRunsList,
    TriageRunDetail,
    ViewDebugLogs,
    ReadyForAgent,
    #[allow(dead_code)]
    TriageActiveRuns,
}

impl AppState {
    pub fn display_name(&self) -> &'static str {
        match self {
            AppState::Home => "Home",
            AppState::SelectAction => "Issue",
            AppState::SelectFilter => "Filter",
            AppState::SelectLabelOnNext => "Label",
            AppState::OfferPostActionComment => "Comment?",
            AppState::PostActionComment => "Comment",
            AppState::TriageComment => "Triage",
            AppState::TriageLabel => "Label",
            AppState::AgentModeSelect => "Mode",
            AppState::AgentPromptInput => "Prompt",
            AppState::DedupePromptInput => "Dedupe",
            AppState::AgentLaunched => "Launched",
            AppState::ShowStatus => "Status",
            AppState::Loading => "Loading",
            AppState::ViewAgentIssues => "Agents",
            AppState::AgentDetail => "Agent",
            AppState::IssuesInbox => "Issues",
            AppState::DedupeReview => "Dupes",
            AppState::DedupeConfirm => "Confirm",
            AppState::SelectSlackChannel => "Slack",
            AppState::SlackCommentInput => "Message",
            AppState::OfferSlack => "Slack?",
            AppState::ViewLogTail => "Logs",
            AppState::PowerTriageConfig => "Power Triage",
            AppState::PowerTriageRunning => "Running",
            AppState::TriageRunsList => "Runs",
            AppState::TriageRunDetail => "Run",
            AppState::ViewDebugLogs => "Debug",
            AppState::ReadyForAgent => "Candidates",
            AppState::TriageActiveRuns => "Active",
        }
    }
}

/// Type of task being performed during a loading state.
pub enum LoadingTask {
    FetchIssue,
    AddComment,
    LaunchAgent,
    SyncAgentIssues,
    DedupeExecute,
    PostToSlack,
    PostActionAddComment,
    ClearAgentAssignment,
    PowerTriage,
    FetchTriageResults,
}

/// Type of agent for notification display.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentNotificationType {
    Cloud,
    Local,
    Dedupe,
    Triage,
}

#[allow(dead_code)]
impl AgentNotificationType {
    pub fn icon(&self) -> &'static str {
        match self {
            AgentNotificationType::Cloud => "☁",
            AgentNotificationType::Local => "💻",
            AgentNotificationType::Dedupe => "🔍",
            AgentNotificationType::Triage => "📋",
        }
    }
}

/// A notification about agent status changes.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AgentNotification {
    pub agent_type: AgentNotificationType,
    pub issue_number: u32,
    pub status: String,
    pub created_at: Instant,
    pub session_url: Option<String>,
    pub log_path: Option<PathBuf>,
    pub triage_info: Option<TriageNotificationInfo>,
}

/// Additional info for triage notifications.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TriageNotificationInfo {
    pub issue_range: String,
    pub candidates_found: usize,
}

/// An issue identified as a candidate for agent fix.
#[derive(Debug, Clone)]
pub struct TriageCandidateInfo {
    pub external_id: String,
    pub title: Option<String>,
}

/// An issue rejected by triage analysis.
#[derive(Debug, Clone)]
pub struct TriageRejectedInfo {
    pub external_id: String,
    pub title: Option<String>,
    pub reason: Option<String>,
}

/// Tracks an agent launch that is in progress.
#[derive(Debug, Clone)]
pub struct PendingLaunch {
    pub issue_number: u32,
    pub agent_type: String,
    pub started_at: Instant,
}

/// Summary of a triage run for display.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageRunSummary {
    pub date: String,
    pub min_external_id: String,
    pub max_external_id: String,
    pub count: i32,
    pub agent_count: i32,
    pub candidates_count: i32,
    pub rejected_count: i32,
}

/// Statistics about triage coverage.
#[derive(Debug, Clone, Default)]
pub struct TriageCoverage {
    pub total_open_issues: Option<u32>,
    pub examined_count: u32,
    #[allow(dead_code)]
    pub candidates_count: u32,
    #[allow(dead_code)]
    pub min_triaged: Option<String>,
    #[allow(dead_code)]
    pub max_triaged: Option<String>,
}

/// Filter for the agent inbox view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentInboxFilter {
    All,
    Fix,
    Dedupe,
    Triage,
}

impl AgentInboxFilter {
    pub fn all() -> &'static [AgentInboxFilter] {
        &[
            AgentInboxFilter::All,
            AgentInboxFilter::Fix,
            AgentInboxFilter::Dedupe,
            AgentInboxFilter::Triage,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            AgentInboxFilter::All => "All",
            AgentInboxFilter::Fix => "Fix",
            AgentInboxFilter::Dedupe => "Dedupe",
            AgentInboxFilter::Triage => "Triage",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            AgentInboxFilter::All => AgentInboxFilter::Fix,
            AgentInboxFilter::Fix => AgentInboxFilter::Dedupe,
            AgentInboxFilter::Dedupe => AgentInboxFilter::Triage,
            AgentInboxFilter::Triage => AgentInboxFilter::All,
        }
    }

    pub fn prev(&self) -> Self {
        match self {
            AgentInboxFilter::All => AgentInboxFilter::Triage,
            AgentInboxFilter::Fix => AgentInboxFilter::All,
            AgentInboxFilter::Dedupe => AgentInboxFilter::Fix,
            AgentInboxFilter::Triage => AgentInboxFilter::Dedupe,
        }
    }
}

/// Calculates the page size for issues inbox based on terminal height.
/// Layout: 3 (title) + 3 (filter) + list + 3 (help) = terminal height
/// List has 2 lines of border, so visible rows = terminal_height - 11
pub fn calculate_issues_inbox_page_size() -> usize {
    match crossterm::terminal::size() {
        Ok((_, rows)) => {
            let rows = rows as usize;
            if rows > 11 {
                rows - 11
            } else {
                10
            }
        }
        Err(_) => 20,
    }
}

/// Filter for the issue inbox view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueInboxFilter {
    Untriaged,
    Overdue,
    WaitingUser,
    WaitingWarper,
    Triaged,
    AgentCandidates,
    HasAgent,
    HasPR,
    TriageRun,
    All,
}

impl IssueInboxFilter {
    pub fn all() -> &'static [IssueInboxFilter] {
        &[
            IssueInboxFilter::Untriaged,
            IssueInboxFilter::Overdue,
            IssueInboxFilter::HasAgent,
            IssueInboxFilter::HasPR,
            IssueInboxFilter::AgentCandidates,
            IssueInboxFilter::WaitingWarper,
            IssueInboxFilter::WaitingUser,
            IssueInboxFilter::Triaged,
            IssueInboxFilter::All,
        ]
    }

    pub fn label(&self) -> &'static str {
        match self {
            IssueInboxFilter::Untriaged => "Untriaged",
            IssueInboxFilter::Overdue => "Overdue",
            IssueInboxFilter::WaitingUser => "Waiting User",
            IssueInboxFilter::WaitingWarper => "Waiting Warper",
            IssueInboxFilter::Triaged => "Triaged",
            IssueInboxFilter::AgentCandidates => "Agent Candidates",
            IssueInboxFilter::HasAgent => "Has Agent",
            IssueInboxFilter::HasPR => "Has PR",
            IssueInboxFilter::TriageRun => "Triage Run",
            IssueInboxFilter::All => "All",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            IssueInboxFilter::Untriaged => IssueInboxFilter::Overdue,
            IssueInboxFilter::Overdue => IssueInboxFilter::HasAgent,
            IssueInboxFilter::HasAgent => IssueInboxFilter::HasPR,
            IssueInboxFilter::HasPR => IssueInboxFilter::AgentCandidates,
            IssueInboxFilter::AgentCandidates => IssueInboxFilter::WaitingWarper,
            IssueInboxFilter::WaitingWarper => IssueInboxFilter::WaitingUser,
            IssueInboxFilter::WaitingUser => IssueInboxFilter::Triaged,
            IssueInboxFilter::Triaged => IssueInboxFilter::All,
            IssueInboxFilter::TriageRun => IssueInboxFilter::Untriaged,
            IssueInboxFilter::All => IssueInboxFilter::Untriaged,
        }
    }

    pub fn prev(&self) -> Self {
        match self {
            IssueInboxFilter::Untriaged => IssueInboxFilter::All,
            IssueInboxFilter::Overdue => IssueInboxFilter::Untriaged,
            IssueInboxFilter::HasAgent => IssueInboxFilter::Overdue,
            IssueInboxFilter::HasPR => IssueInboxFilter::HasAgent,
            IssueInboxFilter::AgentCandidates => IssueInboxFilter::HasPR,
            IssueInboxFilter::WaitingWarper => IssueInboxFilter::AgentCandidates,
            IssueInboxFilter::WaitingUser => IssueInboxFilter::WaitingWarper,
            IssueInboxFilter::Triaged => IssueInboxFilter::WaitingUser,
            IssueInboxFilter::All => IssueInboxFilter::Triaged,
            IssueInboxFilter::TriageRun => IssueInboxFilter::All,
        }
    }
}

/// Section headers in the inbox view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxSection {
    Running,
    #[allow(dead_code)]
    Done,
    Archived,
}

impl InboxSection {
    pub fn header(&self) -> &'static str {
        match self {
            InboxSection::Running => "━━━ ⏳ RUNNING ━━━",
            InboxSection::Done => "━━━ ✅ DONE ━━━",
            InboxSection::Archived => "━━━ 📦 ARCHIVED ━━━",
        }
    }
}

/// An item in the inbox list (agent or section header).
#[derive(Debug, Clone)]
pub enum InboxItem {
    Agent(i32),
    #[allow(dead_code)]
    SectionHeader(InboxSection),
}

/// Data received from initial server sync.
pub struct InitialAgentSyncData {
    pub agents: Vec<AgentInfo>,
    pub triage_runs: Vec<TriageRunInfo>,
    pub inbox_states: Vec<InboxStateInfo>,
}

/// Results from background tasks sent back to the main thread.
pub enum BackgroundResult {
    FetchedIssues(Vec<Issue>),
    LaunchedAgent(u32, String, Result<LaunchTaskResponse, String>),
    InitialAgentSync(InitialAgentSyncData),
    InitialSyncFailed(String),
    SyncedAgentStatuses,
    DedupeExecuted(u32, usize, usize),
    DedupeLaunched(u32, Result<LaunchTaskResponse, String>),
    TriageCommented(bool),
    SlackPosted(bool, SlackChannel),
    PostActionCommented(bool),
    ClearedAgentAssignment(bool, i32),
    LogLine(String),
    TriageAgentsLaunched(Vec<i32>),
    LogSummaryCompleted(Result<String, String>),
    TriageResultsFetched(Vec<TriageCandidateInfo>, Vec<TriageRejectedInfo>),
    TriageConfigFetched {
        preview_issues: Vec<u32>,
        excluded_count: usize,
        runs: Vec<TriageRunSummary>,
        coverage: TriageCoverage,
    },
    IssuesInboxLoaded(Vec<Issue>, bool),
    UpdateCheckCompleted(Option<String>),
}

/// Main application state containing all UI and data state.
pub struct App {
    pub state: AppState,
    pub repo: String,
    pub sender_slack_id: Option<String>,
    pub current_issue: Option<Issue>,
    pub issue_filter: IssueFilter,
    pub selected_action: usize,
    pub action_scroll: usize,
    pub selected_filter: usize,
    #[allow(dead_code)]
    pub comment_buffer: String,
    pub status_message: String,
    pub loading_task: Option<LoadingTask>,
    pub loading_start: Option<Instant>,
    pub loading_tip_idx: usize,
    pub processed_issues: Vec<u32>,
    pub log_path: PathBuf,
    pub agent_prompt_buffer: String,
    pub agent_prompt_cursor: usize,
    pub last_agent_prompt: String,
    pub prompt_scroll: u16,
    pub last_session_url: Option<String>,
    pub launched_task_id: Option<String>,
    pub launched_task_state: Option<String>,
    pub launched_agent_type: Option<String>,
    pub agent_client: Option<AgentClient>,
    pub cached_agents: Vec<AgentInfo>,
    pub cached_triage_runs: Vec<TriageRunInfo>,
    pub inbox_states: HashMap<i32, bool>,
    pub agent_issue_scroll: usize,
    pub issue_scroll: u16,
    #[allow(dead_code)]
    pub mention_suggestions: Vec<(String, String)>,
    #[allow(dead_code)]
    pub selected_mention: usize,
    #[allow(dead_code)]
    pub mention_query_start: Option<usize>,
    pub dedupe_task_id: Option<String>,
    pub dedupe_task_state: Option<String>,
    pub dedupe_session_url: Option<String>,
    pub nav_stack: Vec<AppState>,
    pub dedupe_candidates: Vec<Issue>,
    pub dedupe_result: Option<DedupeResult>,
    pub dedupe_selected_canonical: usize,
    pub dedupe_selected_duplicates: Vec<bool>,
    pub dedupe_scroll: usize,
    pub dedupe_prompt_buffer: String,
    pub dedupe_prompt_cursor: usize,
    pub selected_next_label: usize,
    pub loading_context: Option<String>,
    pub loading_task_override: Option<String>,
    pub bg_tx: Sender<BackgroundResult>,
    pub bg_rx: Receiver<BackgroundResult>,
    pub selected_slack_channel: usize,
    pub slack_channel_scroll: usize,
    pub slack_comment_buffer: String,
    pub slack_comment_cursor: usize,
    pub pending_slack_channel: Option<SlackChannel>,
    pub cached_slack_users: Vec<SlackUser>,
    pub slack_mention_suggestions: Vec<SlackUser>,
    pub selected_slack_mention: usize,
    pub slack_mention_query_start: Option<usize>,
    pub post_action_comment_buffer: String,
    pub post_action_comment_cursor: usize,
    pub post_action_default_comment: Option<String>,
    pub post_action_mention_suggestions: Vec<(String, String)>,
    pub selected_post_action_mention: usize,
    pub post_action_mention_query_start: Option<usize>,
    pub selected_post_action_option: usize,
    pub current_issue_task_state: Option<String>,
    pub current_issue_session_url: Option<String>,
    pub selected_agent_mode: usize,
    pub agent_mode: AgentMode,
    pub agent_post_comment: bool,
    pub log_tail_lines: Vec<String>,
    pub log_tail_path: Option<PathBuf>,
    pub log_tail_scroll: usize,
    pub log_tail_issue_number: Option<u32>,
    pub log_summary: Option<String>,
    pub log_summary_loading: bool,
    pub notifications: Vec<AgentNotification>,
    pub issue_history: Vec<Issue>,
    pub triage_issues_per_agent: usize,
    pub triage_num_agents: usize,
    pub triage_issues_per_agent_input: String,
    pub triage_num_agents_input: String,
    pub triage_selected_item: usize,
    pub triage_preview_issues: Vec<u32>,
    pub triage_excluded_count: usize,
    pub triage_preview_loading: bool,
    pub triage_runs: Vec<TriageRunSummary>,
    pub triage_coverage: TriageCoverage,
    pub triage_agents_launched: usize,
    pub triage_agents_completed: usize,
    pub triage_candidates_found: usize,
    pub triage_agent_ids: Vec<i32>,
    pub triage_start_time: Option<Instant>,
    pub last_cache_update: Option<String>,
    pub inbox_show_archived: bool,
    pub inbox_items: Vec<(InboxSection, InboxItem)>,
    pub inbox_scroll: usize,
    pub inbox_view_offset: usize,
    pub agent_inbox_filter: AgentInboxFilter,
    pub selected_agent_id: Option<i32>,
    pub issue_inbox_filter: IssueInboxFilter,
    pub triage_run_filter_issues: Vec<i32>,
    pub triage_run_filter_agent_id: Option<i32>,
    pub issues_inbox_items: Vec<Issue>,
    pub issues_inbox_scroll: usize,
    pub issues_inbox_page: usize,
    pub issues_inbox_has_more: bool,
    pub issues_inbox_loading: bool,
    pub debug_log_lines: Vec<String>,
    pub debug_log_scroll: usize,
    pub micro_task: Option<String>,
    pub brief_error: Option<(String, Instant)>,
    pub initial_agent_sync_complete: bool,
    pub server_connected: bool,
    pub last_connection_error: Option<String>,
    pub triage_comment_buffer: String,
    pub triage_comment_cursor: usize,
    pub triage_mention_suggestions: Vec<(String, String)>,
    pub selected_triage_mention: usize,
    pub triage_mention_query_start: Option<usize>,
    pub selected_triage_label: usize,
    pub ready_for_agent_candidates: Vec<TriageCandidateInfo>,
    pub ready_for_agent_rejected: Vec<TriageRejectedInfo>,
    pub ready_for_agent_scroll: usize,
    pub ready_for_agent_show_rejected: bool,
    pub selected_home_item: usize,
    pub selected_triage_run: Option<usize>,
    pub triage_runs_scroll: usize,
    pub active_runs_scroll: usize,
    pub dedupe_reviewing_agent_id: Option<i32>,
    pub theme_mode: ThemeMode,
    pub palette: Palette,
    pub update_available: Option<String>,
    pub triaged_this_session: HashSet<u32>,
    pub pending_launches: Vec<PendingLaunch>,
}

impl App {
    pub fn new(agent_client: Option<AgentClient>) -> Self {
        let (bg_tx, bg_rx) = mpsc::channel();
        let base_path = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".power-fixer");

        let log_path = base_path.join("actions.log");

        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let sender_slack_id = std::env::var("POWERFIXER_SLACK_USER_ID").ok();

        Self {
            state: AppState::Loading,
            repo: config::default_repo(),
            sender_slack_id,
            current_issue: None,
            issue_filter: IssueFilter::Untriaged,
            selected_action: 0,
            action_scroll: 0,
            selected_filter: 0,
            comment_buffer: String::new(),
            status_message: String::new(),
            loading_task: Some(LoadingTask::FetchIssue),
            loading_start: Some(Instant::now()),
            loading_tip_idx: random_tip_index(),
            processed_issues: Vec::new(),
            log_path,
            agent_prompt_buffer: String::new(),
            agent_prompt_cursor: 0,
            last_agent_prompt: String::new(),
            prompt_scroll: 0,
            last_session_url: None,
            launched_task_id: None,
            launched_task_state: None,
            launched_agent_type: None,
            agent_client,
            cached_agents: Vec::new(),
            cached_triage_runs: Vec::new(),
            inbox_states: HashMap::new(),
            agent_issue_scroll: 0,
            issue_scroll: 0,
            mention_suggestions: Vec::new(),
            selected_mention: 0,
            mention_query_start: None,
            dedupe_task_id: None,
            dedupe_task_state: None,
            dedupe_session_url: None,
            nav_stack: Vec::new(),
            dedupe_candidates: Vec::new(),
            dedupe_result: None,
            dedupe_selected_canonical: 0,
            dedupe_selected_duplicates: Vec::new(),
            dedupe_scroll: 0,
            dedupe_prompt_buffer: String::new(),
            dedupe_prompt_cursor: 0,
            selected_next_label: 0,
            loading_context: None,
            loading_task_override: None,
            bg_tx,
            bg_rx,
            selected_slack_channel: 0,
            slack_channel_scroll: 0,
            slack_comment_buffer: String::new(),
            slack_comment_cursor: 0,
            pending_slack_channel: None,
            cached_slack_users: Vec::new(),
            slack_mention_suggestions: Vec::new(),
            selected_slack_mention: 0,
            slack_mention_query_start: None,
            post_action_comment_buffer: String::new(),
            post_action_comment_cursor: 0,
            post_action_default_comment: None,
            post_action_mention_suggestions: Vec::new(),
            selected_post_action_mention: 0,
            post_action_mention_query_start: None,
            selected_post_action_option: 0,
            current_issue_task_state: None,
            current_issue_session_url: None,
            selected_agent_mode: 0,
            agent_mode: AgentMode::Remote,
            agent_post_comment: false,
            log_tail_lines: Vec::new(),
            log_tail_path: None,
            log_tail_scroll: 0,
            log_tail_issue_number: None,
            log_summary: None,
            log_summary_loading: false,
            notifications: Vec::new(),
            issue_history: Vec::new(),
            triage_issues_per_agent: 5,
            triage_num_agents: 3,
            triage_issues_per_agent_input: "5".to_string(),
            triage_num_agents_input: "3".to_string(),
            triage_selected_item: 0,
            triage_preview_issues: Vec::new(),
            triage_excluded_count: 0,
            triage_preview_loading: false,
            triage_runs: Vec::new(),
            triage_coverage: TriageCoverage::default(),
            triage_agents_launched: 0,
            triage_agents_completed: 0,
            triage_candidates_found: 0,
            triage_agent_ids: Vec::new(),
            triage_start_time: None,
            last_cache_update: None,
            inbox_show_archived: false,
            inbox_items: Vec::new(),
            inbox_scroll: 0,
            inbox_view_offset: 0,
            agent_inbox_filter: AgentInboxFilter::All,
            selected_agent_id: None,
            issue_inbox_filter: IssueInboxFilter::Untriaged,
            triage_run_filter_issues: Vec::new(),
            triage_run_filter_agent_id: None,
            issues_inbox_items: Vec::new(),
            issues_inbox_scroll: 0,
            issues_inbox_page: 0,
            issues_inbox_has_more: true,
            issues_inbox_loading: false,
            debug_log_lines: Vec::new(),
            debug_log_scroll: 0,
            micro_task: None,
            brief_error: None,
            initial_agent_sync_complete: false,
            server_connected: true,
            last_connection_error: None,
            triage_comment_buffer: String::new(),
            triage_comment_cursor: 0,
            triage_mention_suggestions: Vec::new(),
            selected_triage_mention: 0,
            triage_mention_query_start: None,
            selected_triage_label: 0,
            ready_for_agent_candidates: Vec::new(),
            ready_for_agent_rejected: Vec::new(),
            ready_for_agent_scroll: 0,
            ready_for_agent_show_rejected: false,
            selected_home_item: 0,
            selected_triage_run: None,
            triage_runs_scroll: 0,
            active_runs_scroll: 0,
            dedupe_reviewing_agent_id: None,
            theme_mode: ThemeMode::Auto,
            palette: Palette::from_mode(ThemeMode::Auto),
            update_available: None,
            triaged_this_session: HashSet::new(),
            pending_launches: Vec::new(),
        }
    }

    pub fn with_theme(mut self, mode: ThemeMode) -> Self {
        self.theme_mode = mode;
        self.palette = Palette::from_mode(mode);
        self
    }

    pub fn start_loading(&mut self, task: LoadingTask, context: Option<String>) {
        self.loading_task = Some(task);
        self.loading_start = Some(Instant::now());
        self.loading_tip_idx = random_tip_index();
        self.loading_context = context;
        self.loading_task_override = None;
        self.state = AppState::Loading;
    }

    pub fn start_loading_with_override(&mut self, task: LoadingTask, task_description: String) {
        self.loading_task = Some(task);
        self.loading_start = Some(Instant::now());
        self.loading_tip_idx = random_tip_index();
        self.loading_context = None;
        self.loading_task_override = Some(task_description);
        self.state = AppState::Loading;
    }

    pub fn stop_loading(&mut self) {
        self.loading_task = None;
        self.loading_start = None;
        self.loading_context = None;
    }

    pub fn set_server_connected(&mut self) {
        self.server_connected = true;
        self.last_connection_error = None;
    }

    pub fn set_server_disconnected(&mut self, error: String) {
        self.server_connected = false;
        self.last_connection_error = Some(error);
    }

    pub fn get_agent_for_issue(&self, issue_number: u32) -> Option<&AgentInfo> {
        self.cached_agents.iter().find(|a| {
            let is_archived = self.inbox_states.get(&a.id).copied().unwrap_or(false);
            if is_archived {
                return false;
            }
            a.trigger_issue_number
                .as_ref()
                .and_then(|s| s.parse::<u32>().ok())
                == Some(issue_number)
        })
    }

    pub fn get_agent_by_id(&self, agent_id: i32) -> Option<&AgentInfo> {
        self.cached_agents.iter().find(|a| a.id == agent_id)
    }

    pub fn get_dedupe_agent_for_issue(&self, issue_number: u32) -> Option<&AgentInfo> {
        self.cached_agents.iter().find(|a| {
            a.is_dedupe()
                && a.trigger_issue_number
                    .as_ref()
                    .and_then(|s| s.parse::<u32>().ok())
                    == Some(issue_number)
        })
    }

    #[allow(dead_code)]
    pub fn get_fix_agents(&self) -> Vec<&AgentInfo> {
        self.cached_agents.iter().filter(|a| a.is_fix()).collect()
    }

    #[allow(dead_code)]
    pub fn get_dedupe_agents(&self) -> Vec<&AgentInfo> {
        self.cached_agents
            .iter()
            .filter(|a| a.is_dedupe())
            .collect()
    }

    #[allow(dead_code)]
    pub fn get_triage_agents(&self) -> Vec<&AgentInfo> {
        self.cached_agents
            .iter()
            .filter(|a| a.is_triage())
            .collect()
    }

    pub fn is_agent_archived(&self, agent_id: i32) -> bool {
        self.inbox_states.get(&agent_id).copied().unwrap_or(false)
    }

    pub fn push_state(&mut self, new_state: AppState) {
        if self.state != AppState::Loading {
            self.nav_stack.push(self.state);
        }
        self.state = new_state;
    }

    pub fn pop_state(&mut self) {
        while let Some(prev_state) = self.nav_stack.pop() {
            if prev_state != AppState::Loading {
                self.state = prev_state;
                return;
            }
        }
        self.state = AppState::Home;
    }

    pub fn go_home(&mut self) {
        self.nav_stack.clear();
        self.state = AppState::Home;
    }

    pub fn clear_nav_stack(&mut self) {
        self.nav_stack.clear();
    }

    pub fn nav_breadcrumb(&self) -> String {
        let mut crumbs: Vec<&str> = self
            .nav_stack
            .iter()
            .filter(|s| **s != AppState::Loading)
            .map(|s| s.display_name())
            .collect();
        crumbs.push(self.state.display_name());
        crumbs.join(" > ")
    }
}

/// Returns the directory for storing local agent logs.
pub fn get_agents_log_dir() -> PathBuf {
    let dir = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".power-fixer")
        .join("agents");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

impl App {
    pub fn build_inbox_items(&mut self) {
        self.inbox_items.clear();

        struct AgentEntry {
            agent_id: i32,
            timestamp: String,
            is_archived: bool,
        }

        let mut entries: Vec<AgentEntry> = Vec::new();

        for agent in &self.cached_agents {
            let is_archived = self.inbox_states.get(&agent.id).copied().unwrap_or(false);
            if is_archived && !self.inbox_show_archived {
                continue;
            }

            if !self.matches_agent_filter(&agent.agent_type) {
                continue;
            }

            entries.push(AgentEntry {
                agent_id: agent.id,
                timestamp: agent.started_at.clone(),
                is_archived,
            });
        }

        entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));

        for entry in entries {
            let section = if entry.is_archived {
                InboxSection::Archived
            } else {
                InboxSection::Running
            };
            self.inbox_items
                .push((section, InboxItem::Agent(entry.agent_id)));
        }
    }

    fn matches_agent_filter(&self, agent_type: &str) -> bool {
        match self.agent_inbox_filter {
            AgentInboxFilter::All => true,
            AgentInboxFilter::Fix => agent_type == "fix",
            AgentInboxFilter::Dedupe => agent_type == "dedupe",
            AgentInboxFilter::Triage => agent_type == "triage",
        }
    }
}
