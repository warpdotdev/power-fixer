//! Utility functions for logging, clipboard, and UI helpers.

use crate::app::state::{App, TEAM_MEMBERS};
use crate::services::slack;
use chrono::Local;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use uuid::Uuid;

/// Generates a unique callback token for agent communication.
pub fn generate_callback_token() -> String {
    Uuid::new_v4().to_string()
}

/// Returns the path to the debug log file.
pub fn get_debug_log_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".power-fixer")
        .join("debug.log")
}

/// Reads the last N lines from the debug log.
pub fn read_debug_log_tail(lines: usize) -> Vec<String> {
    let path = get_debug_log_path();
    match std::fs::read_to_string(&path) {
        Ok(content) => content
            .lines()
            .rev()
            .take(lines)
            .map(String::from)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect(),
        Err(_) => vec!["No debug log found".to_string()],
    }
}

#[allow(dead_code)]
pub fn update_mention_suggestions(app: &mut App) {
    if let Some(start) = app.mention_query_start {
        let query = &app.comment_buffer[start..].to_lowercase();
        app.mention_suggestions = TEAM_MEMBERS
            .iter()
            .filter(|(username, name)| {
                username.to_lowercase().contains(query) || name.to_lowercase().contains(query)
            })
            .take(8)
            .map(|(u, n)| (u.to_string(), n.to_string()))
            .collect();
        app.selected_mention = 0;
    } else {
        app.mention_suggestions.clear();
    }
}

#[allow(dead_code)]
pub fn complete_mention(app: &mut App) {
    if let Some(start) = app.mention_query_start {
        if let Some((username, _)) = app.mention_suggestions.get(app.selected_mention) {
            app.comment_buffer.truncate(start);
            app.comment_buffer.push_str(username);
            app.comment_buffer.push(' ');
        }
    }
    app.mention_query_start = None;
    app.mention_suggestions.clear();
}

/// Updates Slack mention suggestions based on current input.
pub fn update_slack_mention_suggestions(app: &mut App) {
    if let Some(start) = app.slack_mention_query_start {
        let query = &app.slack_comment_buffer[start..].to_lowercase();
        app.slack_mention_suggestions = app
            .cached_slack_users
            .iter()
            .filter(|user| {
                user.name.to_lowercase().contains(query)
                    || user.real_name.to_lowercase().contains(query)
            })
            .take(8)
            .cloned()
            .collect();
        app.selected_slack_mention = 0;
    } else {
        app.slack_mention_suggestions.clear();
    }
}

/// Completes a Slack mention by inserting the selected user.
pub fn complete_slack_mention(app: &mut App) {
    if let Some(start) = app.slack_mention_query_start {
        if let Some(user) = app
            .slack_mention_suggestions
            .get(app.selected_slack_mention)
        {
            app.slack_comment_buffer.truncate(start.saturating_sub(1));
            app.slack_comment_buffer
                .push_str(&format!("<@{}>", user.id));
            app.slack_comment_buffer.push(' ');
        }
    }
    app.slack_mention_query_start = None;
    app.slack_mention_suggestions.clear();
}

/// Ensures Slack users are loaded (lazy load).
pub fn ensure_slack_users_loaded(app: &mut App) {
    if app.cached_slack_users.is_empty() {
        app.cached_slack_users = slack::fetch_slack_users();
    }
}

/// Updates mention suggestions for post-action comments.
pub fn update_post_action_mention_suggestions(app: &mut App) {
    if let Some(start) = app.post_action_mention_query_start {
        let query = &app.post_action_comment_buffer[start..].to_lowercase();
        app.post_action_mention_suggestions = TEAM_MEMBERS
            .iter()
            .filter(|(username, name)| {
                username.to_lowercase().contains(query) || name.to_lowercase().contains(query)
            })
            .take(8)
            .map(|(u, n)| (u.to_string(), n.to_string()))
            .collect();
        app.selected_post_action_mention = 0;
    } else {
        app.post_action_mention_suggestions.clear();
    }
}

/// Completes a mention in post-action comments.
pub fn complete_post_action_mention(app: &mut App) {
    if let Some(start) = app.post_action_mention_query_start {
        if let Some((username, _)) = app
            .post_action_mention_suggestions
            .get(app.selected_post_action_mention)
        {
            app.post_action_comment_buffer.truncate(start);
            app.post_action_comment_buffer.push_str(username);
            app.post_action_comment_buffer.push(' ');
        }
    }
    app.post_action_mention_query_start = None;
    app.post_action_mention_suggestions.clear();
}

/// Updates mention suggestions for triage comments.
pub fn update_triage_mention_suggestions(app: &mut App) {
    if let Some(start) = app.triage_mention_query_start {
        let query = &app.triage_comment_buffer[start..].to_lowercase();
        app.triage_mention_suggestions = TEAM_MEMBERS
            .iter()
            .filter(|(username, name)| {
                username.to_lowercase().contains(query) || name.to_lowercase().contains(query)
            })
            .take(8)
            .map(|(u, n)| (u.to_string(), n.to_string()))
            .collect();
        app.selected_triage_mention = 0;
    } else {
        app.triage_mention_suggestions.clear();
    }
}

/// Completes a mention in triage comments.
pub fn complete_triage_mention(app: &mut App) {
    if let Some(start) = app.triage_mention_query_start {
        if let Some((username, _)) = app
            .triage_mention_suggestions
            .get(app.selected_triage_mention)
        {
            app.triage_comment_buffer.truncate(start);
            app.triage_comment_buffer.push_str(username);
            app.triage_comment_buffer.push(' ');
        }
    }
    app.triage_mention_query_start = None;
    app.triage_mention_suggestions.clear();
}

/// Inserts a character at the cursor position and returns the new cursor position.
pub fn insert_char_at_cursor(buffer: &mut String, cursor: usize, ch: char) -> usize {
    if cursor >= buffer.len() {
        buffer.push(ch);
    } else {
        buffer.insert(cursor, ch);
    }
    cursor + ch.len_utf8()
}

/// Deletes the character before the cursor position and returns the new cursor position.
pub fn delete_char_before_cursor(buffer: &mut String, cursor: usize) -> usize {
    if cursor == 0 || buffer.is_empty() {
        return cursor;
    }
    let mut char_start = cursor;
    loop {
        if char_start == 0 {
            break;
        }
        char_start -= 1;
        if buffer.is_char_boundary(char_start) {
            break;
        }
    }
    buffer.remove(char_start);
    char_start
}

/// Moves cursor left by one character, returning the new cursor position.
pub fn move_cursor_left(buffer: &str, cursor: usize) -> usize {
    if cursor == 0 {
        return 0;
    }
    let mut new_cursor = cursor;
    loop {
        if new_cursor == 0 {
            break;
        }
        new_cursor -= 1;
        if buffer.is_char_boundary(new_cursor) {
            break;
        }
    }
    new_cursor
}

/// Moves cursor right by one character, returning the new cursor position.
pub fn move_cursor_right(buffer: &str, cursor: usize) -> usize {
    if cursor >= buffer.len() {
        return buffer.len();
    }
    let mut new_cursor = cursor + 1;
    while new_cursor < buffer.len() && !buffer.is_char_boundary(new_cursor) {
        new_cursor += 1;
    }
    new_cursor
}

/// Computes cursor position accounting for text wrapping.
/// cursor_byte_pos is the byte index in the text where the cursor should be.
pub fn compute_wrapped_cursor_position(
    text: &str,
    cursor_byte_pos: usize,
    max_width: u16,
) -> (u16, u16) {
    use unicode_width::UnicodeWidthStr;

    if max_width == 0 {
        return (0, 0);
    }

    let max_width = max_width as usize;
    let mut x: usize = 0;
    let mut y: u16 = 0;
    let mut line_start = 0usize;

    let text_to_cursor = if cursor_byte_pos <= text.len() {
        &text[..cursor_byte_pos]
    } else {
        text
    };

    for (i, ch) in text_to_cursor.char_indices() {
        if ch == '\n' {
            y += 1;
            x = 0;
            line_start = i + ch.len_utf8();
            continue;
        }

        let line_so_far = &text_to_cursor[line_start..i + ch.len_utf8()];
        let line_display_width = line_so_far.width();

        if line_display_width > max_width {
            if ch == ' ' {
                y += 1;
                line_start = i + ch.len_utf8();
                x = 0;
            } else if let Some(last_space_rel) =
                line_so_far[..line_so_far.len() - ch.len_utf8()].rfind(' ')
            {
                y += 1;
                line_start = line_start + last_space_rel + 1;
                let new_line_content = &text_to_cursor[line_start..i + ch.len_utf8()];
                x = new_line_content.width();
            } else {
                y += 1;
                line_start = i;
                let new_line_content = &text_to_cursor[line_start..i + ch.len_utf8()];
                x = new_line_content.width();
            }
        } else {
            x = line_display_width;
        }
    }

    (x as u16, y)
}

/// Copies text to the system clipboard (macOS).
pub fn copy_to_clipboard(text: &str) {
    let _ = std::process::Command::new("pbcopy")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            if let Some(stdin) = child.stdin.as_mut() {
                use std::io::Write;
                stdin.write_all(text.as_bytes())?;
            }
            child.wait()
        });
}

/// Logs an action to the session log file.
pub fn log_action(app: &App, action: &str, details: Option<&str>) {
    if let Some(issue) = &app.current_issue {
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let log_entry = if let Some(d) = details {
            format!(
                "[{}]\nIssue: #{} - {}\nURL: {}\nAction: {}\nDetails: {}\n{}\n",
                timestamp,
                issue.number,
                issue.title,
                issue.url,
                action,
                d,
                "-".repeat(60)
            )
        } else {
            format!(
                "[{}]\nIssue: #{} - {}\nURL: {}\nAction: {}\n{}\n",
                timestamp,
                issue.number,
                issue.title,
                issue.url,
                action,
                "-".repeat(60)
            )
        };

        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&app.log_path)
        {
            let _ = writeln!(file, "{}", log_entry);
        }
    }
}
