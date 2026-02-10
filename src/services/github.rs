//! GitHub issue operations via the `gh` CLI.
//!
//! Provides functions for fetching, commenting, labeling, and closing issues.

use chrono::{DateTime, Datelike, Duration, Utc, Weekday};
use serde::{Deserialize, Serialize};
use std::process::Command;

/// Result of a duplicate detection analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupeResult {
    pub canonical_external_id: String,
    pub duplicates: Vec<DuplicateCandidate>,
    pub analysis_summary: String,
}

impl DedupeResult {
    pub fn has_duplicates(&self) -> bool {
        !self.duplicates.is_empty()
    }

    #[allow(dead_code)]
    pub fn duplicate_count(&self) -> usize {
        self.duplicates.len()
    }

    #[allow(dead_code)]
    pub fn summary_text(&self) -> String {
        let count = self.duplicate_count();
        if count == 0 {
            "No duplicates found".to_string()
        } else if count == 1 {
            "1 duplicate found".to_string()
        } else {
            format!("{} duplicates found", count)
        }
    }
}

/// A potential duplicate issue with confidence score and reasoning.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateCandidate {
    pub external_id: String,
    pub confidence: f32,
    pub reason: String,
}

pub const PF_LABEL_WAITING_USER: &str = "pf:waiting-user";
pub const PF_LABEL_WAITING_WARPER: &str = "pf:waiting-warper";
pub const PF_LABEL_TRIAGED: &str = "pf:triaged";

/// Filter for categorizing issues by triage state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IssueFilter {
    Untriaged,
    WaitingUser,
    WaitingWarper,
    Triaged,
    All,
}

impl IssueFilter {
    pub fn label(&self) -> Option<&'static str> {
        match self {
            IssueFilter::Untriaged => None,
            IssueFilter::WaitingUser => Some(PF_LABEL_WAITING_USER),
            IssueFilter::WaitingWarper => Some(PF_LABEL_WAITING_WARPER),
            IssueFilter::Triaged => Some(PF_LABEL_TRIAGED),
            IssueFilter::All => None,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            IssueFilter::Untriaged => "Untriaged",
            IssueFilter::WaitingUser => "Waiting for User",
            IssueFilter::WaitingWarper => "Waiting for Warper",
            IssueFilter::Triaged => "Triaged",
            IssueFilter::All => "All",
        }
    }

    pub fn all() -> &'static [IssueFilter] {
        &[
            IssueFilter::Untriaged,
            IssueFilter::WaitingUser,
            IssueFilter::WaitingWarper,
            IssueFilter::Triaged,
            IssueFilter::All,
        ]
    }
}

/// A GitHub issue with metadata and comments.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    pub number: u32,
    pub title: String,
    pub body: Option<String>,
    pub state: String,
    pub url: String,
    pub author: Author,
    pub labels: Vec<Label>,
    pub comments: Option<Vec<Comment>>,
    #[serde(rename = "createdAt")]
    pub created_at: Option<String>,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

/// GitHub user who authored an issue or comment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Author {
    pub login: String,
}

/// A comment on a GitHub issue.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Comment {
    pub author: Author,
    pub body: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(default)]
    pub id: String,
}

/// A label attached to a GitHub issue.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Label {
    pub name: String,
}

impl Issue {
    pub fn has_pf_label(&self) -> bool {
        self.labels.iter().any(|l| l.name.starts_with("pf:"))
    }

    pub fn has_label(&self, label: &str) -> bool {
        self.labels.iter().any(|l| l.name == label)
    }

    pub fn derived_state_name(&self, task_state: Option<&str>) -> &'static str {
        if let Some(state) = task_state {
            match state {
                "LAUNCHING" => "Launching...",
                "QUEUED" => "Agent: Queued",
                "INPROGRESS" | "IN_PROGRESS" => "Agent: Running",
                "SUCCEEDED" | "SUCCESS" | "COMPLETED" => "Agent: Done",
                "FAILED" | "FAILURE" => "Agent: Failed",
                _ => "Has Agent",
            }
        } else if self.has_label(PF_LABEL_WAITING_USER) {
            "Waiting for User"
        } else if self.has_label(PF_LABEL_WAITING_WARPER) {
            "Waiting for Warper"
        } else {
            "Untriaged"
        }
    }
}

/// Fetches issues from GitHub matching the specified filter.
pub fn fetch_issues(repo: &str, filter: IssueFilter, limit: usize) -> Vec<Issue> {
    fetch_issues_paginated(repo, filter, limit).0
}

/// Fetches issues with pagination info. Returns (issues, has_more).
/// The has_more flag is based on pre-filter count to handle client-side filtering correctly.
pub fn fetch_issues_paginated(repo: &str, filter: IssueFilter, limit: usize) -> (Vec<Issue>, bool) {
    let mut args = vec![
        "issue".to_string(),
        "list".to_string(),
        "--repo".to_string(),
        repo.to_string(),
        "--limit".to_string(),
        limit.to_string(),
        "--json".to_string(),
        "number,title,body,state,url,author,labels,comments,createdAt,updatedAt".to_string(),
    ];

    if let Some(label) = filter.label() {
        args.push("--label".to_string());
        args.push(label.to_string());
    }

    let output = match Command::new("gh").args(&args).output() {
        Ok(output) => output,
        Err(_) => return (Vec::new(), false),
    };

    if !output.status.success() {
        return (Vec::new(), false);
    }

    let mut issues: Vec<Issue> = match serde_json::from_slice(&output.stdout) {
        Ok(issues) => issues,
        Err(_) => return (Vec::new(), false),
    };

    let pre_filter_count = issues.len();
    let has_more = pre_filter_count >= limit;

    issues.sort_by(|a, b| b.number.cmp(&a.number));

    let filtered = match filter {
        IssueFilter::Untriaged => issues.into_iter().filter(|i| !i.has_pf_label()).collect(),
        IssueFilter::All => issues,
        _ => issues,
    };

    (filtered, has_more)
}

/// Fetches issues matching a custom filter predicate.
/// Iteratively fetches from GitHub API in batches until target count is reached.
/// Optionally applies a label filter server-side for efficiency.
pub fn fetch_issues_filtered<F>(
    repo: &str,
    count: usize,
    label_filter: Option<&str>,
    filter_fn: F,
) -> Vec<Issue>
where
    F: Fn(&Issue) -> bool,
{
    const BATCH_SIZE: usize = 100;
    const MAX_ITERATIONS: usize = 20;

    let mut all_filtered: Vec<Issue> = Vec::new();
    let mut api_offset = 0usize;
    let mut iterations = 0;

    loop {
        iterations += 1;
        if iterations > MAX_ITERATIONS {
            break;
        }

        let fetch_limit = api_offset + BATCH_SIZE;
        let mut args = vec![
            "issue".to_string(),
            "list".to_string(),
            "--repo".to_string(),
            repo.to_string(),
            "--limit".to_string(),
            fetch_limit.to_string(),
            "--json".to_string(),
            "number,title,body,state,url,author,labels,comments,createdAt,updatedAt".to_string(),
        ];

        if let Some(label) = label_filter {
            args.push("--label".to_string());
            args.push(label.to_string());
        }

        let output = match Command::new("gh").args(&args).output() {
            Ok(output) => output,
            Err(_) => break,
        };

        if !output.status.success() {
            break;
        }

        let mut issues: Vec<Issue> = match serde_json::from_slice(&output.stdout) {
            Ok(issues) => issues,
            Err(_) => break,
        };

        let fetched_count = issues.len();

        issues.sort_by(|a, b| b.number.cmp(&a.number));

        let new_issues: Vec<Issue> = issues.into_iter().skip(api_offset).collect();
        let filtered_batch: Vec<Issue> = new_issues.into_iter().filter(&filter_fn).collect();

        all_filtered.extend(filtered_batch);

        if all_filtered.len() >= count {
            break;
        }

        if fetched_count < fetch_limit {
            break;
        }

        api_offset = fetch_limit;
    }

    all_filtered.into_iter().take(count).collect()
}

/// Fetches exactly `count` issues after applying filter, skipping `skip` filtered issues.
/// Iteratively fetches from GitHub API until we have enough filtered issues.
/// Returns (issues, has_more) where has_more indicates if more filtered issues exist.
pub fn fetch_issues_exact(
    repo: &str,
    filter: IssueFilter,
    count: usize,
    skip: usize,
) -> (Vec<Issue>, bool) {
    let target = skip + count + 1;
    let label_filter = filter.label();

    let filter_fn = move |issue: &Issue| -> bool {
        match filter {
            IssueFilter::Untriaged => !issue.has_pf_label(),
            _ => true,
        }
    };

    let all_filtered = fetch_issues_filtered(repo, target, label_filter, filter_fn);

    let has_more = all_filtered.len() > skip + count;
    let result: Vec<Issue> = all_filtered.into_iter().skip(skip).take(count).collect();

    (result, has_more)
}

/// Adds a label to an issue.
pub fn add_label(repo: &str, issue_number: u32, label: &str) -> bool {
    Command::new("gh")
        .args([
            "issue",
            "edit",
            &issue_number.to_string(),
            "--repo",
            repo,
            "--add-label",
            label,
        ])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Removes a label from an issue.
pub fn remove_label(repo: &str, issue_number: u32, label: &str) -> bool {
    Command::new("gh")
        .args([
            "issue",
            "edit",
            &issue_number.to_string(),
            "--repo",
            repo,
            "--remove-label",
            label,
        ])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Sets the PowerFixer triage state for an issue via labels.
pub fn set_pf_state(repo: &str, issue_number: u32, filter: IssueFilter) -> bool {
    update_github_visibility_labels(repo, issue_number, filter);
    if let Some(label) = filter.label() {
        add_label(repo, issue_number, label)
    } else {
        true
    }
}

/// Updates GitHub visibility labels (pf:waiting-user, pf:waiting-warper, pf:triaged).
/// These labels are kept on GitHub for visibility even though DB is the source of truth.
/// This is GitHub-specific behavior - other issue providers wouldn't need this.
pub fn update_github_visibility_labels(repo: &str, issue_number: u32, new_state: IssueFilter) {
    match new_state {
        IssueFilter::WaitingUser => {
            remove_label(repo, issue_number, PF_LABEL_WAITING_WARPER);
            remove_label(repo, issue_number, PF_LABEL_TRIAGED);
            add_label(repo, issue_number, PF_LABEL_WAITING_USER);
        }
        IssueFilter::WaitingWarper => {
            remove_label(repo, issue_number, PF_LABEL_WAITING_USER);
            remove_label(repo, issue_number, PF_LABEL_TRIAGED);
            add_label(repo, issue_number, PF_LABEL_WAITING_WARPER);
        }
        IssueFilter::Triaged => {
            remove_label(repo, issue_number, PF_LABEL_WAITING_USER);
            remove_label(repo, issue_number, PF_LABEL_WAITING_WARPER);
            add_label(repo, issue_number, PF_LABEL_TRIAGED);
        }
        _ => {
            remove_label(repo, issue_number, PF_LABEL_WAITING_USER);
            remove_label(repo, issue_number, PF_LABEL_WAITING_WARPER);
            remove_label(repo, issue_number, PF_LABEL_TRIAGED);
        }
    }
}

/// Closes an issue.
pub fn close_issue(repo: &str, issue_number: u32) -> bool {
    Command::new("gh")
        .args(["issue", "close", &issue_number.to_string(), "--repo", repo])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Adds a comment to an issue.
pub fn add_comment(repo: &str, issue_number: u32, comment: &str) -> bool {
    Command::new("gh")
        .args([
            "issue",
            "comment",
            &issue_number.to_string(),
            "--repo",
            repo,
            "--body",
            comment,
        ])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Fetches a single issue by number.
pub fn fetch_issue(repo: &str, issue_number: u32) -> Option<Issue> {
    let output = Command::new("gh")
        .args([
            "issue",
            "view",
            &issue_number.to_string(),
            "--repo",
            repo,
            "--json",
            "number,title,body,state,url,author,labels,comments,createdAt",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    serde_json::from_slice(&output.stdout).ok()
}

/// Closes an issue as a duplicate of another.
pub fn close_as_duplicate(repo: &str, duplicate_number: u32, canonical_number: u32) -> bool {
    let comment = format!(
        "Closing as duplicate of #{}.\n\nPlease follow that issue for updates.",
        canonical_number
    );

    let comment_success = add_comment(repo, duplicate_number, &comment);
    if !comment_success {
        return false;
    }

    close_issue(repo, duplicate_number)
}

/// Checks if an issue is overdue for a warper response.
///
/// An issue is overdue if:
/// 1. It has the pf:waiting-user label (waiting for user, not warper) → NOT overdue
/// 2. No warper has ever commented AND issue is > 1 business day old → overdue
/// 3. Last warper comment is > 7 days old → overdue
pub fn is_overdue(issue: &Issue, team_members: &[(&str, &str)]) -> bool {
    if issue.has_label(PF_LABEL_WAITING_USER) {
        return false;
    }

    let now = Utc::now();
    let team_usernames: Vec<&str> = team_members.iter().map(|(username, _)| *username).collect();

    let warper_comments: Vec<&Comment> = issue
        .comments
        .as_ref()
        .map(|comments| {
            comments
                .iter()
                .filter(|c| team_usernames.contains(&c.author.login.as_str()))
                .collect()
        })
        .unwrap_or_default();

    if warper_comments.is_empty() {
        if let Some(ref created_at) = issue.created_at {
            if let Ok(created) = DateTime::parse_from_rfc3339(created_at) {
                let created_utc = created.with_timezone(&Utc);
                if is_over_one_business_day(created_utc, now) {
                    return true;
                }
            }
        }
        return false;
    }

    let latest_warper_comment = warper_comments
        .iter()
        .filter_map(|c| {
            DateTime::parse_from_rfc3339(&c.created_at)
                .ok()
                .map(|dt| dt.with_timezone(&Utc))
        })
        .max();

    if let Some(latest) = latest_warper_comment {
        let days_since = (now - latest).num_days();
        if days_since > 7 {
            return true;
        }
    }

    false
}

fn is_over_one_business_day(start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
    let mut business_days = 0;
    let mut current = start;

    while current < end && business_days < 2 {
        let weekday = current.weekday();
        if weekday != Weekday::Sat && weekday != Weekday::Sun {
            business_days += 1;
        }
        current += Duration::days(1);
    }

    business_days > 1
}
