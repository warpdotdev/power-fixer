//! Slack integration for posting messages to feedback channels.
//!
//! Requires `SLACK_BOT_TOKEN` environment variable to be set.

use serde::{Deserialize, Serialize};
use std::env;

/// Predefined Slack channels for different feedback types.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlackChannel {
    FeedbackCodeUx,
    FeedbackWarp3,
    FeedbackAgentsUx,
    FeedbackQuality,
    FeedbackRevenue,
    FeedbackCoreBugs,
}

impl SlackChannel {
    pub fn channel_id(&self) -> &'static str {
        match self {
            SlackChannel::FeedbackCodeUx => "C08MZKW1TL0",
            SlackChannel::FeedbackWarp3 => "C09E37H1NMA",
            SlackChannel::FeedbackAgentsUx => "C08KTPNQN65",
            SlackChannel::FeedbackQuality => "C09769R5GBT",
            SlackChannel::FeedbackRevenue => "C097ZGA1AMB",
            SlackChannel::FeedbackCoreBugs => "C08LHKKMLTA",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            SlackChannel::FeedbackCodeUx => "#feedback-code-ux",
            SlackChannel::FeedbackWarp3 => "#feedback-warp-3",
            SlackChannel::FeedbackAgentsUx => "#feedback-agents-ux",
            SlackChannel::FeedbackQuality => "#feedback-quality",
            SlackChannel::FeedbackRevenue => "#feedback-revenue",
            SlackChannel::FeedbackCoreBugs => "#feedback-core-bugs",
        }
    }

    pub fn all() -> &'static [SlackChannel] {
        &[
            SlackChannel::FeedbackAgentsUx,
            SlackChannel::FeedbackCodeUx,
            SlackChannel::FeedbackCoreBugs,
            SlackChannel::FeedbackQuality,
            SlackChannel::FeedbackRevenue,
            SlackChannel::FeedbackWarp3,
        ]
    }
}

#[derive(Serialize)]
struct SlackMessage {
    channel: String,
    text: String,
    unfurl_links: bool,
}

/// A Slack workspace member.
#[derive(Debug, Clone)]
pub struct SlackUser {
    pub id: String,
    pub name: String,
    pub real_name: String,
}

#[derive(Deserialize)]
struct SlackUserProfile {
    real_name: Option<String>,
}

#[derive(Deserialize)]
struct SlackUserMember {
    id: String,
    name: String,
    profile: Option<SlackUserProfile>,
    deleted: Option<bool>,
    is_bot: Option<bool>,
}

#[derive(Deserialize)]
struct SlackUsersResponse {
    ok: bool,
    members: Option<Vec<SlackUserMember>>,
}

/// Fetches all non-bot users from the Slack workspace.
pub fn fetch_slack_users() -> Vec<SlackUser> {
    let token = match env::var("SLACK_BOT_TOKEN") {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };

    let client = reqwest::blocking::Client::new();
    let response = client
        .get("https://slack.com/api/users.list")
        .header("Authorization", format!("Bearer {}", token))
        .send();

    match response {
        Ok(resp) => {
            if let Ok(data) = resp.json::<SlackUsersResponse>() {
                if data.ok {
                    return data
                        .members
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|m| !m.deleted.unwrap_or(false) && !m.is_bot.unwrap_or(false))
                        .map(|m| {
                            let real_name = m
                                .profile
                                .as_ref()
                                .and_then(|p| p.real_name.clone())
                                .unwrap_or_else(|| m.name.clone());
                            SlackUser {
                                id: m.id,
                                name: m.name,
                                real_name,
                            }
                        })
                        .collect();
                }
            }
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

/// Optional agent info to include in Slack messages.
pub struct AgentMetadata {
    pub task_id: Option<String>,
    pub session_url: Option<String>,
}

/// Posts a message to a Slack channel with issue and optional agent info.
pub fn post_to_channel(
    channel: SlackChannel,
    issue_url: &str,
    comment: Option<&str>,
    agent_metadata: Option<AgentMetadata>,
    sender_slack_id: Option<&str>,
) -> bool {
    let token = match env::var("SLACK_BOT_TOKEN") {
        Ok(t) => t,
        Err(_) => return false,
    };

    let mut parts: Vec<String> = Vec::new();

    if let Some(sender_id) = sender_slack_id {
        parts.push(format!("via <@{}>", sender_id));
    }

    if let Some(c) = comment {
        if !c.is_empty() {
            parts.push(c.to_string());
        }
    }

    parts.push(issue_url.to_string());

    if let Some(meta) = agent_metadata {
        if let Some(session) = meta.session_url {
            parts.push(format!("Agent session: {}", session));
        }
        if let Some(task_id) = meta.task_id {
            parts.push(format!("Task ID: `{}`", task_id));
        }
    }

    let text = parts.join("\n");

    let message = SlackMessage {
        channel: channel.channel_id().to_string(),
        text,
        unfurl_links: true,
    };

    let client = reqwest::blocking::Client::new();
    let response = client
        .post("https://slack.com/api/chat.postMessage")
        .header("Authorization", format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .json(&message)
        .send();

    match response {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}
