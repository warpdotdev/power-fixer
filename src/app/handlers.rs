//! Keyboard input handlers for each application state.
//!
//! Maps key events to actions based on the current `AppState`.

use crate::app::background::{
    clear_agent_assignment_bg, execute_dedupe, fetch_triage_config_data, fetch_triage_results,
    go_back_issue, handle_action, launch_fix_agent, load_issues_inbox, load_next_issue,
    rerun_triage_agent, start_dedupe, sync_agent_issue_statuses,
};
use crate::app::state::{
    AgentMode, App, AppState, BackgroundResult, HomeMenuItem, InboxItem, IssueInboxFilter,
    LoadingTask,
};
use crate::features::triage::start_power_triage;
use crate::server::{AgentClient, IssueActionType, LaunchAgentRequest, LogIssueActionRequest};
use crate::services::github::{self, IssueFilter};
use crate::services::slack::{self, SlackChannel};
use crate::utils::{
    complete_post_action_mention, complete_slack_mention, complete_triage_mention,
    copy_to_clipboard, delete_char_before_cursor, ensure_slack_users_loaded, get_debug_log_path,
    insert_char_at_cursor, log_action, move_cursor_left, move_cursor_right, read_debug_log_tail,
    update_post_action_mention_suggestions, update_slack_mention_suggestions,
    update_triage_mention_suggestions,
};
use crossterm::event::{KeyCode, KeyModifiers};

/// Enters the power triage configuration screen.
pub fn enter_power_triage_config(app: &mut App) {
    app.triage_issues_per_agent_input = app.triage_issues_per_agent.to_string();
    app.triage_num_agents_input = app.triage_num_agents.to_string();
    app.triage_selected_item = 0;
    app.triage_preview_loading = true;
    app.push_state(AppState::PowerTriageConfig);

    fetch_triage_config_data(app);
}

/// Result of handling a key event.
pub enum HandleResult {
    Continue,
    Exit,
}

/// Main key event dispatcher based on current application state.
pub fn handle_key_event(
    app: &mut App,
    key_code: KeyCode,
    _modifiers: KeyModifiers,
) -> HandleResult {
    match &app.state {
        AppState::Home => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Up => {
                if app.selected_home_item > 0 {
                    app.selected_home_item -= 1;
                }
            }
            KeyCode::Down => {
                let max = HomeMenuItem::all().len() - 1;
                if app.selected_home_item < max {
                    app.selected_home_item += 1;
                }
            }
            KeyCode::Enter => {
                let items = HomeMenuItem::all();
                if let Some(item) = items.get(app.selected_home_item) {
                    match item {
                        HomeMenuItem::TriageIssues => {
                            app.selected_filter = IssueFilter::all()
                                .iter()
                                .position(|f| *f == app.issue_filter)
                                .unwrap_or(0);
                            app.push_state(AppState::SelectFilter);
                        }
                        HomeMenuItem::IssuesInbox => {
                            app.issues_inbox_items.clear();
                            app.issues_inbox_scroll = 0;
                            app.issues_inbox_page = 0;
                            app.issues_inbox_has_more = true;
                            load_issues_inbox(app);
                            app.push_state(AppState::IssuesInbox);
                        }
                        HomeMenuItem::AgentInbox => {
                            log::debug!("[UI] Viewing agents: {} total", app.cached_agents.len());
                            app.build_inbox_items();
                            app.inbox_scroll = 0;
                            app.push_state(AppState::ViewAgentIssues);
                        }
                        HomeMenuItem::PowerTriage => {
                            enter_power_triage_config(app);
                        }
                        HomeMenuItem::DebugLogs => {
                            log::debug!("[UI] Entering debug log view");
                            app.debug_log_lines = read_debug_log_tail(500);
                            app.debug_log_scroll = app
                                .debug_log_scroll
                                .max(app.debug_log_lines.len().saturating_sub(1));
                            app.push_state(AppState::ViewDebugLogs);
                        }
                        HomeMenuItem::DebugPrintCache => {
                            let timestamp = app
                                .last_cache_update
                                .clone()
                                .unwrap_or_else(|| "Never".to_string());
                            let cache_info = format!(
                                "Cache Updated: {}\n\nAGENTS ({}):\n{:#?}\n\nINBOX STATES ({}):\n{:#?}",
                                timestamp,
                                app.cached_agents.len(),
                                app.cached_agents,
                                app.inbox_states.len(),
                                app.inbox_states
                            );
                            app.debug_log_lines =
                                cache_info.lines().map(|s| s.to_string()).collect();
                            app.debug_log_scroll = 0;
                            app.push_state(AppState::ViewDebugLogs);
                        }
                        HomeMenuItem::Quit => {
                            return HandleResult::Exit;
                        }
                    }
                }
            }
            _ => {}
        },
        AppState::SelectAction => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Char('H') => {
                app.go_home();
            }
            KeyCode::Esc => {
                app.pop_state();
                if app.state == AppState::ViewAgentIssues {
                    app.build_inbox_items();
                }
            }
            KeyCode::Char('n') => {
                if let Some(issue) = &app.current_issue {
                    log_action(app, "Skipped", None);
                    app.processed_issues.push(issue.number);
                }
                load_next_issue(app);
            }
            KeyCode::Char('t') => {
                app.selected_action = 1;
                handle_action(app);
            }
            KeyCode::Char('a') => {
                app.selected_action = 2;
                handle_action(app);
            }
            KeyCode::Char('d') => {
                app.selected_action = 3;
                handle_action(app);
            }
            KeyCode::Char('s') => {
                app.selected_action = 4;
                handle_action(app);
            }
            KeyCode::Char('b') | KeyCode::Char('p') => {
                go_back_issue(app);
            }
            KeyCode::Char('f') | KeyCode::Char('F') => {
                app.selected_filter = IssueFilter::all()
                    .iter()
                    .position(|f| *f == app.issue_filter)
                    .unwrap_or(0);
                app.push_state(AppState::SelectFilter);
            }
            KeyCode::Char('T') => {
                enter_power_triage_config(app);
            }
            KeyCode::Char('A') => {
                let issue_number = app.current_issue.as_ref().map(|i| i.number);
                if let Some(num) = issue_number {
                    let agent_id = app.get_agent_for_issue(num).map(|a| a.id);
                    if let Some(target_id) = agent_id {
                        app.selected_agent_id = Some(target_id);
                        app.push_state(AppState::AgentDetail);
                    } else {
                        app.build_inbox_items();
                        app.inbox_scroll = 0;
                        app.push_state(AppState::ViewAgentIssues);
                    }
                } else {
                    app.build_inbox_items();
                    app.inbox_scroll = 0;
                    app.push_state(AppState::ViewAgentIssues);
                }
            }
            KeyCode::Char('o') => {
                if let Some(issue) = &app.current_issue {
                    let _ = std::process::Command::new("open").arg(&issue.url).spawn();
                }
            }
            KeyCode::Char('S') => {
                if let Some(issue) = &app.current_issue {
                    let session_url = app
                        .get_agent_for_issue(issue.number)
                        .and_then(|a| a.session_url.as_deref());
                    if let Some(url) = session_url {
                        let _ = std::process::Command::new("open").arg(url).spawn();
                    }
                }
            }
            KeyCode::Char('r') => {
                fetch_triage_results(app);
            }
            KeyCode::Char('y') => {
                let task_id = app
                    .current_issue
                    .as_ref()
                    .and_then(|i| app.get_agent_for_issue(i.number))
                    .and_then(|a| a.task_id.clone());
                if let Some(id) = task_id {
                    copy_to_clipboard(&id);
                }
            }
            KeyCode::Char('l') => {
                if let Some(issue) = &app.current_issue {
                    if let Some(agent) = app.get_agent_for_issue(issue.number) {
                        if let Some(log_path_str) = &agent.log_path {
                            let log_path = std::path::PathBuf::from(log_path_str);
                            app.log_tail_path = Some(log_path.clone());
                            app.log_tail_issue_number = Some(issue.number);
                            app.log_tail_scroll = 0;
                            app.log_summary = None;
                            app.log_summary_loading = false;
                            if let Ok(contents) = std::fs::read_to_string(&log_path) {
                                app.log_tail_lines =
                                    contents.lines().map(|s| s.to_string()).collect();
                                if !app.log_tail_lines.is_empty() {
                                    app.log_tail_scroll =
                                        app.log_tail_lines.len().saturating_sub(1);
                                }
                            }
                            app.push_state(AppState::ViewLogTail);
                        }
                    }
                }
            }
            KeyCode::Char('j') | KeyCode::PageDown => {
                app.issue_scroll = app.issue_scroll.saturating_add(3);
            }
            KeyCode::Char('k') | KeyCode::PageUp => {
                app.issue_scroll = app.issue_scroll.saturating_sub(3);
            }
            KeyCode::Up => {
                if app.selected_action > 0 {
                    app.selected_action -= 1;
                }
            }
            KeyCode::Down => {
                let max = 4;
                if app.selected_action < max {
                    app.selected_action += 1;
                }
            }
            KeyCode::Home => {
                app.selected_action = 0;
            }
            KeyCode::End => {
                app.selected_action = 4;
            }
            KeyCode::Enter => {
                handle_action(app);
            }
            KeyCode::Char(c @ '1'..='9') => {
                let idx = (c as usize) - ('1' as usize);
                if idx < app.notifications.len() {
                    let notif = &app.notifications[idx];
                    if let Some(url) = &notif.session_url {
                        let _ = std::process::Command::new("open").arg(url).spawn();
                    } else if let Some(log_path) = &notif.log_path {
                        app.log_tail_path = Some(log_path.clone());
                        app.log_tail_issue_number = Some(notif.issue_number);
                        app.log_tail_scroll = 0;
                        if let Ok(contents) = std::fs::read_to_string(log_path) {
                            app.log_tail_lines = contents.lines().map(|s| s.to_string()).collect();
                            if !app.log_tail_lines.is_empty() {
                                app.log_tail_scroll = app.log_tail_lines.len().saturating_sub(1);
                            }
                        }
                        app.push_state(AppState::ViewLogTail);
                    }
                    app.notifications.remove(idx);
                }
            }
            _ => {}
        },
        AppState::SelectLabelOnNext => match key_code {
            KeyCode::Esc => {
                app.state = AppState::SelectAction;
            }
            KeyCode::Up => {
                if app.selected_next_label > 0 {
                    app.selected_next_label -= 1;
                }
            }
            KeyCode::Down => {
                if app.selected_next_label < 3 {
                    app.selected_next_label += 1;
                }
            }
            KeyCode::Enter => {
                if let Some(issue) = &app.current_issue {
                    let issue_number = issue.number;
                    let repo = app.repo.clone();
                    let selected = app.selected_next_label;

                    if selected == 0 {
                        log_action(app, "Skipped (no label)", None);
                        app.processed_issues.push(issue_number);
                        app.selected_post_action_option = 0;
                        app.state = AppState::OfferPostActionComment;
                    } else {
                        let (label_filter, action_name, label_str) = match selected {
                            1 => (
                                IssueFilter::WaitingUser,
                                "Marked Waiting for User",
                                "pf:waiting-user",
                            ),
                            2 => (
                                IssueFilter::WaitingWarper,
                                "Marked Waiting for Warper",
                                "pf:waiting-warper",
                            ),
                            _ => (IssueFilter::Triaged, "Marked Triaged", "pf:triaged"),
                        };
                        log_action(app, action_name, None);
                        if let Some(ref client) = app.agent_client {
                            client.log_issue_action(LogIssueActionRequest {
                                external_id: issue_number.to_string(),
                                repo: repo.clone(),
                                action_type: IssueActionType::LabelAdd,
                                label: Some(label_str.to_string()),
                                comment: None,
                                performed_by: "powerfixer".to_string(),
                            });
                        }
                        app.processed_issues.push(issue_number);
                        app.triaged_this_session.insert(issue_number);
                        let tx = app.bg_tx.clone();
                        app.start_loading(LoadingTask::AddComment, None);
                        std::thread::spawn(move || {
                            github::set_pf_state(&repo, issue_number, label_filter);
                            let _ = tx.send(BackgroundResult::TriageCommented(true));
                        });
                    }
                }
            }
            _ => {}
        },
        AppState::TriageComment => match key_code {
            KeyCode::Esc => {
                app.triage_comment_buffer.clear();
                app.triage_comment_cursor = 0;
                app.triage_mention_query_start = None;
                app.triage_mention_suggestions.clear();
                app.state = AppState::SelectAction;
            }
            KeyCode::Enter => {
                if !app.triage_mention_suggestions.is_empty() {
                    complete_triage_mention(app);
                    app.triage_comment_cursor = app.triage_comment_buffer.len();
                } else {
                    app.selected_triage_label = 0;
                    app.state = AppState::TriageLabel;
                }
            }
            KeyCode::Tab => {
                if !app.triage_mention_suggestions.is_empty() {
                    complete_triage_mention(app);
                    app.triage_comment_cursor = app.triage_comment_buffer.len();
                }
            }
            KeyCode::Left => {
                if app.triage_mention_suggestions.is_empty() {
                    app.triage_comment_cursor =
                        move_cursor_left(&app.triage_comment_buffer, app.triage_comment_cursor);
                }
            }
            KeyCode::Right => {
                if app.triage_mention_suggestions.is_empty() {
                    app.triage_comment_cursor =
                        move_cursor_right(&app.triage_comment_buffer, app.triage_comment_cursor);
                }
            }
            KeyCode::Up => {
                if !app.triage_mention_suggestions.is_empty() && app.selected_triage_mention > 0 {
                    app.selected_triage_mention -= 1;
                }
            }
            KeyCode::Down => {
                if !app.triage_mention_suggestions.is_empty()
                    && app.selected_triage_mention < app.triage_mention_suggestions.len() - 1
                {
                    app.selected_triage_mention += 1;
                }
            }
            KeyCode::Backspace => {
                app.triage_comment_cursor = delete_char_before_cursor(
                    &mut app.triage_comment_buffer,
                    app.triage_comment_cursor,
                );
                if let Some(start) = app.triage_mention_query_start {
                    if app.triage_comment_cursor < start {
                        app.triage_mention_query_start = None;
                        app.triage_mention_suggestions.clear();
                    } else {
                        update_triage_mention_suggestions(app);
                    }
                }
            }
            KeyCode::Char('@') => {
                app.triage_comment_cursor = insert_char_at_cursor(
                    &mut app.triage_comment_buffer,
                    app.triage_comment_cursor,
                    '@',
                );
                app.triage_mention_query_start = Some(app.triage_comment_cursor);
                update_triage_mention_suggestions(app);
            }
            KeyCode::Char(' ') => {
                app.triage_comment_cursor = insert_char_at_cursor(
                    &mut app.triage_comment_buffer,
                    app.triage_comment_cursor,
                    ' ',
                );
                app.triage_mention_query_start = None;
                app.triage_mention_suggestions.clear();
            }
            KeyCode::Char(c) => {
                app.triage_comment_cursor = insert_char_at_cursor(
                    &mut app.triage_comment_buffer,
                    app.triage_comment_cursor,
                    c,
                );
                if app.triage_mention_query_start.is_some() {
                    update_triage_mention_suggestions(app);
                }
            }
            _ => {}
        },
        AppState::TriageLabel => match key_code {
            KeyCode::Esc => {
                app.state = AppState::TriageComment;
            }
            KeyCode::Up => {
                if app.selected_triage_label > 0 {
                    app.selected_triage_label -= 1;
                }
            }
            KeyCode::Down => {
                if app.selected_triage_label < 3 {
                    app.selected_triage_label += 1;
                }
            }
            KeyCode::Enter => {
                if let Some(issue) = &app.current_issue {
                    let issue_number = issue.number;
                    let repo = app.repo.clone();
                    let selected = app.selected_triage_label;
                    let comment = if app.triage_comment_buffer.trim().is_empty() {
                        None
                    } else {
                        Some(app.triage_comment_buffer.clone())
                    };
                    app.triage_comment_buffer.clear();

                    let (label_filter, label_str) = match selected {
                        0 => (Some(IssueFilter::WaitingUser), Some("pf:waiting-user")),
                        1 => (Some(IssueFilter::WaitingWarper), Some("pf:waiting-warper")),
                        2 => (Some(IssueFilter::Triaged), Some("pf:triaged")),
                        _ => (None, None),
                    };
                    let action_name = match selected {
                        0 => "Waiting for User",
                        1 => "Waiting for Warper",
                        2 => "Triaged",
                        _ => "Skipped",
                    };
                    if let Some(ref c) = comment {
                        log_action(app, &format!("Commented ({})", action_name), Some(c));
                    } else {
                        log_action(app, action_name, None);
                    }
                    if let Some(ref client) = app.agent_client {
                        if let Some(ref c) = comment {
                            client.log_issue_action(LogIssueActionRequest {
                                external_id: issue_number.to_string(),
                                repo: repo.clone(),
                                action_type: IssueActionType::Comment,
                                label: None,
                                comment: Some(c.clone()),
                                performed_by: "powerfixer".to_string(),
                            });
                        }
                        if let Some(label) = label_str {
                            client.log_issue_action(LogIssueActionRequest {
                                external_id: issue_number.to_string(),
                                repo: repo.clone(),
                                action_type: IssueActionType::LabelAdd,
                                label: Some(label.to_string()),
                                comment: None,
                                performed_by: "powerfixer".to_string(),
                            });
                        }
                    }
                    app.processed_issues.push(issue_number);
                    if label_filter.is_some() {
                        app.triaged_this_session.insert(issue_number);
                    }
                    let tx = app.bg_tx.clone();
                    app.start_loading(LoadingTask::AddComment, None);
                    std::thread::spawn(move || {
                        if let Some(c) = comment {
                            github::add_comment(&repo, issue_number, &c);
                        }
                        if let Some(lf) = label_filter {
                            github::set_pf_state(&repo, issue_number, lf);
                        }
                        let _ = tx.send(BackgroundResult::TriageCommented(true));
                    });
                }
            }
            _ => {}
        },
        AppState::OfferPostActionComment => match key_code {
            KeyCode::Esc => {
                app.selected_slack_channel = 0;
                app.slack_channel_scroll = 0;
                app.state = AppState::OfferSlack;
            }
            KeyCode::Up => {
                if app.selected_post_action_option > 0 {
                    app.selected_post_action_option -= 1;
                }
            }
            KeyCode::Down => {
                if app.selected_post_action_option < 1 {
                    app.selected_post_action_option += 1;
                }
            }
            KeyCode::Enter => {
                if app.selected_post_action_option == 0 {
                    app.selected_slack_channel = 0;
                    app.slack_channel_scroll = 0;
                    app.state = AppState::OfferSlack;
                } else {
                    app.post_action_comment_buffer =
                        app.post_action_default_comment.clone().unwrap_or_default();
                    app.post_action_comment_cursor = app.post_action_comment_buffer.len();
                    app.post_action_mention_query_start = None;
                    app.post_action_mention_suggestions.clear();
                    app.state = AppState::PostActionComment;
                }
            }
            _ => {}
        },
        AppState::PostActionComment => match key_code {
            KeyCode::Esc => {
                app.post_action_comment_buffer.clear();
                app.post_action_comment_cursor = 0;
                app.post_action_default_comment = None;
                app.post_action_mention_query_start = None;
                app.post_action_mention_suggestions.clear();
                app.selected_slack_channel = 0;
                app.slack_channel_scroll = 0;
                app.state = AppState::OfferSlack;
            }
            KeyCode::Enter => {
                if !app.post_action_mention_suggestions.is_empty() {
                    complete_post_action_mention(app);
                    app.post_action_comment_cursor = app.post_action_comment_buffer.len();
                } else if !app.post_action_comment_buffer.is_empty() {
                    if let Some(issue) = &app.current_issue {
                        let issue_number = issue.number;
                        let repo = app.repo.clone();
                        let comment = app.post_action_comment_buffer.clone();
                        log_action(app, "Post-Action Comment", Some(&comment));
                        if let Some(ref client) = app.agent_client {
                            client.log_issue_action(LogIssueActionRequest {
                                external_id: issue_number.to_string(),
                                repo: repo.clone(),
                                action_type: IssueActionType::Comment,
                                label: None,
                                comment: Some(comment.clone()),
                                performed_by: "powerfixer".to_string(),
                            });
                        }
                        app.post_action_comment_buffer.clear();
                        app.post_action_default_comment = None;
                        app.start_loading(LoadingTask::PostActionAddComment, None);
                        let tx = app.bg_tx.clone();
                        std::thread::spawn(move || {
                            let success = github::add_comment(&repo, issue_number, &comment);
                            let _ = tx.send(BackgroundResult::PostActionCommented(success));
                        });
                    }
                } else {
                    app.post_action_comment_buffer.clear();
                    app.post_action_default_comment = None;
                    app.selected_slack_channel = 0;
                    app.slack_channel_scroll = 0;
                    app.state = AppState::OfferSlack;
                }
            }
            KeyCode::Tab => {
                if !app.post_action_mention_suggestions.is_empty() {
                    complete_post_action_mention(app);
                    app.post_action_comment_cursor = app.post_action_comment_buffer.len();
                }
            }
            KeyCode::Left => {
                if app.post_action_mention_suggestions.is_empty() {
                    app.post_action_comment_cursor = move_cursor_left(
                        &app.post_action_comment_buffer,
                        app.post_action_comment_cursor,
                    );
                }
            }
            KeyCode::Right => {
                if app.post_action_mention_suggestions.is_empty() {
                    app.post_action_comment_cursor = move_cursor_right(
                        &app.post_action_comment_buffer,
                        app.post_action_comment_cursor,
                    );
                }
            }
            KeyCode::Up => {
                if !app.post_action_mention_suggestions.is_empty()
                    && app.selected_post_action_mention > 0
                {
                    app.selected_post_action_mention -= 1;
                }
            }
            KeyCode::Down => {
                if !app.post_action_mention_suggestions.is_empty()
                    && app.selected_post_action_mention
                        < app.post_action_mention_suggestions.len() - 1
                {
                    app.selected_post_action_mention += 1;
                }
            }
            KeyCode::Backspace => {
                app.post_action_comment_cursor = delete_char_before_cursor(
                    &mut app.post_action_comment_buffer,
                    app.post_action_comment_cursor,
                );
                if let Some(start) = app.post_action_mention_query_start {
                    if app.post_action_comment_cursor < start {
                        app.post_action_mention_query_start = None;
                        app.post_action_mention_suggestions.clear();
                    } else {
                        update_post_action_mention_suggestions(app);
                    }
                }
            }
            KeyCode::Char('@') => {
                app.post_action_comment_cursor = insert_char_at_cursor(
                    &mut app.post_action_comment_buffer,
                    app.post_action_comment_cursor,
                    '@',
                );
                app.post_action_mention_query_start = Some(app.post_action_comment_cursor);
                update_post_action_mention_suggestions(app);
            }
            KeyCode::Char(' ') => {
                app.post_action_comment_cursor = insert_char_at_cursor(
                    &mut app.post_action_comment_buffer,
                    app.post_action_comment_cursor,
                    ' ',
                );
                app.post_action_mention_query_start = None;
                app.post_action_mention_suggestions.clear();
            }
            KeyCode::Char(c) => {
                app.post_action_comment_cursor = insert_char_at_cursor(
                    &mut app.post_action_comment_buffer,
                    app.post_action_comment_cursor,
                    c,
                );
                if app.post_action_mention_query_start.is_some() {
                    update_post_action_mention_suggestions(app);
                }
            }
            _ => {}
        },
        AppState::AgentModeSelect => match key_code {
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Up => {
                if app.selected_agent_mode > 0 {
                    app.selected_agent_mode -= 1;
                }
            }
            KeyCode::Down => {
                if app.selected_agent_mode < 2 {
                    app.selected_agent_mode += 1;
                }
            }
            KeyCode::Enter => match app.selected_agent_mode {
                0 => {
                    app.agent_mode = AgentMode::Remote;
                    app.agent_prompt_buffer = "Create a fix and open a PR.".to_string();
                    app.agent_prompt_cursor = app.agent_prompt_buffer.len();
                    app.state = AppState::AgentPromptInput;
                }
                1 => {
                    app.agent_mode = AgentMode::Local;
                    app.agent_prompt_buffer = "Create a fix and open a PR.".to_string();
                    app.agent_prompt_cursor = app.agent_prompt_buffer.len();
                    app.state = AppState::AgentPromptInput;
                }
                2 => {
                    app.dedupe_prompt_buffer.clear();
                    app.dedupe_prompt_cursor = 0;
                    app.state = AppState::DedupePromptInput;
                }
                _ => {}
            },
            _ => {}
        },
        AppState::AgentPromptInput => match key_code {
            KeyCode::Esc => {
                app.agent_prompt_buffer.clear();
                app.agent_prompt_cursor = 0;
                app.state = AppState::AgentModeSelect;
            }
            KeyCode::Enter => {
                let post_comment = app.agent_mode == AgentMode::Remote && app.agent_post_comment;
                launch_fix_agent(app, post_comment);
            }
            KeyCode::Tab => {
                if app.agent_mode == AgentMode::Remote {
                    app.agent_post_comment = !app.agent_post_comment;
                }
            }
            KeyCode::Left => {
                app.agent_prompt_cursor =
                    move_cursor_left(&app.agent_prompt_buffer, app.agent_prompt_cursor);
            }
            KeyCode::Right => {
                app.agent_prompt_cursor =
                    move_cursor_right(&app.agent_prompt_buffer, app.agent_prompt_cursor);
            }
            KeyCode::Backspace => {
                app.agent_prompt_cursor = delete_char_before_cursor(
                    &mut app.agent_prompt_buffer,
                    app.agent_prompt_cursor,
                );
            }
            KeyCode::Char(c) => {
                app.agent_prompt_cursor =
                    insert_char_at_cursor(&mut app.agent_prompt_buffer, app.agent_prompt_cursor, c);
            }
            _ => {}
        },
        AppState::DedupePromptInput => match key_code {
            KeyCode::Esc => {
                app.dedupe_prompt_buffer.clear();
                app.dedupe_prompt_cursor = 0;
                app.pop_state();
            }
            KeyCode::Enter => {
                let prompt = if app.dedupe_prompt_buffer.trim().is_empty() {
                    None
                } else {
                    Some(app.dedupe_prompt_buffer.trim().to_string())
                };
                start_dedupe(app, prompt);
            }
            KeyCode::Left => {
                app.dedupe_prompt_cursor =
                    move_cursor_left(&app.dedupe_prompt_buffer, app.dedupe_prompt_cursor);
            }
            KeyCode::Right => {
                app.dedupe_prompt_cursor =
                    move_cursor_right(&app.dedupe_prompt_buffer, app.dedupe_prompt_cursor);
            }
            KeyCode::Backspace => {
                app.dedupe_prompt_cursor = delete_char_before_cursor(
                    &mut app.dedupe_prompt_buffer,
                    app.dedupe_prompt_cursor,
                );
            }
            KeyCode::Char(c) => {
                app.dedupe_prompt_cursor = insert_char_at_cursor(
                    &mut app.dedupe_prompt_buffer,
                    app.dedupe_prompt_cursor,
                    c,
                );
            }
            _ => {}
        },
        AppState::AgentLaunched => {}
        AppState::ShowStatus => {
            app.state = AppState::SelectAction;
        }
        AppState::OfferSlack => match key_code {
            KeyCode::Esc => {
                load_next_issue(app);
            }
            KeyCode::Up => {
                if app.selected_slack_channel > 0 {
                    app.selected_slack_channel -= 1;
                }
            }
            KeyCode::Down => {
                let max = SlackChannel::all().len();
                if app.selected_slack_channel < max {
                    app.selected_slack_channel += 1;
                }
            }
            KeyCode::Enter => {
                if app.selected_slack_channel == 0 {
                    load_next_issue(app);
                } else {
                    let channels = SlackChannel::all();
                    let channel_idx = app.selected_slack_channel - 1;
                    if channel_idx < channels.len() {
                        app.pending_slack_channel = Some(channels[channel_idx]);
                        app.slack_comment_buffer.clear();
                        app.slack_comment_cursor = 0;
                        app.state = AppState::SlackCommentInput;
                    }
                }
            }
            _ => {}
        },
        AppState::SelectFilter => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Up => {
                if app.selected_filter > 0 {
                    app.selected_filter -= 1;
                }
            }
            KeyCode::Down => {
                let max = IssueFilter::all().len() - 1;
                if app.selected_filter < max {
                    app.selected_filter += 1;
                }
            }
            KeyCode::Enter => {
                let filters = IssueFilter::all();
                if app.selected_filter < filters.len() {
                    app.issue_filter = filters[app.selected_filter];
                    app.processed_issues.clear();
                    load_next_issue(app);
                }
            }
            _ => {}
        },
        AppState::ViewAgentIssues => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Char('H') => {
                app.go_home();
            }
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Tab => {
                app.inbox_show_archived = !app.inbox_show_archived;
                app.build_inbox_items();
                app.inbox_scroll = app
                    .inbox_scroll
                    .min(app.inbox_items.len().saturating_sub(1));
            }
            KeyCode::Up => {
                if app.inbox_scroll > 0 {
                    app.inbox_scroll -= 1;
                    if let Some((_, InboxItem::SectionHeader(_))) =
                        app.inbox_items.get(app.inbox_scroll)
                    {
                        if app.inbox_scroll > 0 {
                            app.inbox_scroll -= 1;
                        }
                    }
                }
            }
            KeyCode::Down => {
                if app.inbox_scroll + 1 < app.inbox_items.len() {
                    app.inbox_scroll += 1;
                    if let Some((_, InboxItem::SectionHeader(_))) =
                        app.inbox_items.get(app.inbox_scroll)
                    {
                        if app.inbox_scroll + 1 < app.inbox_items.len() {
                            app.inbox_scroll += 1;
                        }
                    }
                }
            }
            KeyCode::Enter => {
                if let Some((_, InboxItem::Agent(agent_id))) = app.inbox_items.get(app.inbox_scroll)
                {
                    let agent_id = *agent_id;
                    let agent_data = app.get_agent_by_id(agent_id).map(|agent| {
                        (
                            agent.is_triage(),
                            agent.external_ids.clone(),
                            agent.task_state.clone(),
                            agent.session_url.clone(),
                            agent.issue_number_u32(),
                        )
                    });
                    if let Some((is_triage, external_ids, task_state, session_url, issue_num)) =
                        agent_data
                    {
                        if is_triage {
                            if let Some(external_ids) = external_ids {
                                app.triage_run_filter_issues = external_ids
                                    .iter()
                                    .filter_map(|id| id.parse::<i32>().ok())
                                    .collect();
                                app.triage_run_filter_agent_id = Some(agent_id);
                                app.issue_inbox_filter = IssueInboxFilter::TriageRun;
                                app.issues_inbox_items.clear();
                                app.issues_inbox_scroll = 0;
                                app.issues_inbox_page = 0;
                                load_issues_inbox(app);
                                app.push_state(AppState::IssuesInbox);
                            }
                        } else {
                            app.selected_agent_id = Some(agent_id);
                            app.current_issue_task_state = Some(task_state);
                            app.current_issue_session_url = session_url;
                            if let Some(num) = issue_num {
                                if let Some(issue) = github::fetch_issue(&app.repo, num) {
                                    app.current_issue = Some(issue);
                                }
                            }
                            app.push_state(AppState::AgentDetail);
                        }
                    }
                }
            }
            KeyCode::Char('f') => {
                app.agent_inbox_filter = app.agent_inbox_filter.next();
                app.build_inbox_items();
                app.inbox_scroll = 0;
            }
            KeyCode::Char('F') => {
                app.agent_inbox_filter = app.agent_inbox_filter.prev();
                app.build_inbox_items();
                app.inbox_scroll = 0;
            }
            KeyCode::Char('a') => {
                if let Some((_, InboxItem::Agent(agent_id))) =
                    app.inbox_items.get(app.inbox_scroll).cloned()
                {
                    let is_archived = app.is_agent_archived(agent_id);
                    let new_is_archived = !is_archived;
                    app.inbox_states.insert(agent_id, new_is_archived);
                    if let Some(ref client) = &app.agent_client {
                        app.micro_task = Some("Saving...".to_string());
                        let result = client.update_agent_inbox_state(agent_id, new_is_archived);
                        app.micro_task = None;
                        if let Err(e) = result {
                            app.brief_error =
                                Some((format!("Server error: {}", e), std::time::Instant::now()));
                        }
                    }
                    app.build_inbox_items();
                    app.inbox_scroll = app
                        .inbox_scroll
                        .min(app.inbox_items.len().saturating_sub(1));
                }
            }
            KeyCode::Char('r') => {
                if let Some((_, InboxItem::Agent(agent_id))) =
                    app.inbox_items.get(app.inbox_scroll).cloned()
                {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        let is_fix = agent.is_fix();
                        let is_dedupe = agent.is_dedupe();
                        let is_triage = agent.is_triage();
                        if is_fix || is_dedupe {
                            if let Some(issue_num) = agent.issue_number_u32() {
                                if let Some(issue) = github::fetch_issue(&app.repo, issue_num) {
                                    app.inbox_states.insert(agent_id, true);
                                    if let Some(ref client) = &app.agent_client {
                                        let _ = client.update_agent_inbox_state(agent_id, true);
                                    }
                                    app.build_inbox_items();
                                    app.current_issue = Some(issue);
                                    if is_dedupe {
                                        app.dedupe_prompt_buffer.clear();
                                        app.state = AppState::DedupePromptInput;
                                    } else {
                                        // Pre-fill with last prompt if available
                                        if !app.last_agent_prompt.is_empty() {
                                            app.agent_prompt_buffer = app.last_agent_prompt.clone();
                                            app.agent_prompt_cursor = app.agent_prompt_buffer.len();
                                        } else {
                                            app.agent_prompt_buffer.clear();
                                            app.agent_prompt_cursor = 0;
                                        }
                                        app.state = AppState::AgentPromptInput;
                                    }
                                }
                            }
                        } else if is_triage {
                            if let Some(external_ids) = agent.external_ids.clone() {
                                app.inbox_states.insert(agent_id, true);
                                if let Some(ref client) = &app.agent_client {
                                    let _ = client.update_agent_inbox_state(agent_id, true);
                                }
                                app.build_inbox_items();
                                rerun_triage_agent(app, external_ids);
                            }
                        }
                    }
                }
            }
            KeyCode::Char('o') => {
                if let Some((_, InboxItem::Agent(agent_id))) = app.inbox_items.get(app.inbox_scroll)
                {
                    if let Some(agent) = app.get_agent_by_id(*agent_id) {
                        if let Some(url) = &agent.session_url {
                            let _ = std::process::Command::new("open").arg(url).spawn();
                        }
                    }
                }
            }
            KeyCode::Char('l') => {
                if let Some((_, InboxItem::Agent(agent_id))) = app.inbox_items.get(app.inbox_scroll)
                {
                    let agent_data = app.get_agent_by_id(*agent_id).and_then(|agent| {
                        agent.log_path.as_ref().map(|log_path_str| {
                            (
                                std::path::PathBuf::from(log_path_str),
                                agent.issue_number_u32(),
                                agent.summary.clone(),
                            )
                        })
                    });
                    if let Some((log_path, issue_number, summary)) = agent_data {
                        app.log_tail_lines.clear();
                        app.log_tail_path = Some(log_path.clone());
                        app.log_tail_scroll = 0;
                        app.log_tail_issue_number = issue_number;
                        app.log_summary = summary;
                        app.log_summary_loading = false;
                        let tx = app.bg_tx.clone();
                        std::thread::spawn(move || {
                            use std::io::{BufRead, BufReader};
                            use std::process::{Command, Stdio};
                            if let Ok(mut child) = Command::new("tail")
                                .arg("-f")
                                .arg("-n")
                                .arg("+1")
                                .arg(&log_path)
                                .stdout(Stdio::piped())
                                .spawn()
                            {
                                if let Some(stdout) = child.stdout.take() {
                                    let reader = BufReader::new(stdout);
                                    for line in reader.lines().map_while(Result::ok) {
                                        if tx.send(BackgroundResult::LogLine(line)).is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                        });
                        app.state = AppState::ViewLogTail;
                    }
                }
            }
            KeyCode::Char('c') => {
                if let Some((_, InboxItem::Agent(agent_id))) = app.inbox_items.get(app.inbox_scroll)
                {
                    if let Some(agent) = app.get_agent_by_id(*agent_id) {
                        if let Some(url) = &agent.session_url {
                            copy_to_clipboard(url);
                        }
                    }
                }
            }
            KeyCode::Char('t') => {
                if let Some((_, InboxItem::Agent(agent_id))) = app.inbox_items.get(app.inbox_scroll)
                {
                    if let Some(agent) = app.get_agent_by_id(*agent_id) {
                        if let Some(task_id) = &agent.task_id {
                            copy_to_clipboard(task_id);
                        }
                    }
                }
            }
            KeyCode::Char('s') => {
                sync_agent_issue_statuses(app);
            }
            KeyCode::Char('x') => {
                if let Some((_, InboxItem::Agent(agent_id))) =
                    app.inbox_items.get(app.inbox_scroll).cloned()
                {
                    let issue_number = app
                        .get_agent_by_id(agent_id)
                        .and_then(|a| a.issue_number_u32());
                    clear_agent_assignment_bg(app, agent_id, issue_number);
                }
            }
            KeyCode::Char('d') => {
                if let Some((_, InboxItem::Agent(agent_id))) = app.inbox_items.get(app.inbox_scroll)
                {
                    let agent_id = *agent_id;
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        let is_dedupe = agent.is_dedupe();
                        let is_done = matches!(agent.task_state.as_str(), "SUCCEEDED" | "SUCCESS");
                        if is_dedupe && is_done {
                            let db_result = if let Some(ref client) = &app.agent_client {
                                client.get_dedupe_result(agent_id).ok().and_then(|dr| {
                                    if dr.found {
                                        let canonical_external_id = dr
                                            .canonical_issue_number
                                            .map(|n| n.to_string())
                                            .unwrap_or_default();
                                        let gh_dups: Vec<github::DuplicateCandidate> = dr
                                            .duplicates
                                            .into_iter()
                                            .map(|d| github::DuplicateCandidate {
                                                external_id: d.issue_number.to_string(),
                                                confidence: d.confidence,
                                                reason: d.reason,
                                            })
                                            .collect();
                                        Some(github::DedupeResult {
                                            canonical_external_id,
                                            duplicates: gh_dups,
                                            analysis_summary: dr
                                                .analysis_summary
                                                .unwrap_or_default(),
                                        })
                                    } else {
                                        None
                                    }
                                })
                            } else {
                                None
                            };

                            let issue_num_str = agent
                                .trigger_issue_number
                                .clone()
                                .unwrap_or_else(|| "?".to_string());
                            if let Some(result) = db_result {
                                if !result.has_duplicates() {
                                    app.status_message = format!(
                                        "No duplicates found for #{}. Press 'x' to clear agent assignment.",
                                        issue_num_str
                                    );
                                } else {
                                    if let Some(issue_num) = agent.issue_number_u32() {
                                        if let Some(issue) =
                                            github::fetch_issue(&app.repo, issue_num)
                                        {
                                            app.current_issue = Some(issue);
                                        }
                                    }
                                    app.dedupe_reviewing_agent_id = Some(agent_id);
                                    app.dedupe_result = Some(result.clone());
                                    let canonical_idx = result
                                        .duplicates
                                        .iter()
                                        .position(|d| d.external_id == result.canonical_external_id)
                                        .unwrap_or(0);
                                    app.dedupe_selected_canonical = canonical_idx;
                                    app.dedupe_selected_duplicates =
                                        vec![false; result.duplicates.len()];
                                    for (idx, dup) in result.duplicates.iter().enumerate() {
                                        if idx != canonical_idx && dup.confidence > 0.7 {
                                            app.dedupe_selected_duplicates[idx] = true;
                                        }
                                    }
                                    app.dedupe_scroll = 0;
                                    app.push_state(AppState::DedupeReview);
                                }
                            } else {
                                app.status_message =
                                    "No dedupe results found in database".to_string();
                            }
                        } else if is_dedupe && !is_done {
                            app.status_message =
                                "Dedupe task not yet complete. Wait for SUCCEEDED status."
                                    .to_string();
                        } else {
                            app.status_message = "This is not a dedupe task".to_string();
                        }
                    }
                }
            }
            _ => {}
        },
        AppState::DedupeReview => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Esc => {
                app.dedupe_result = None;
                app.dedupe_candidates.clear();
                app.dedupe_task_id = None;
                app.dedupe_task_state = None;
                app.dedupe_session_url = None;
                app.pop_state();
            }
            KeyCode::Up => {
                if app.dedupe_scroll > 0 {
                    app.dedupe_scroll -= 1;
                }
            }
            KeyCode::Down => {
                if let Some(result) = &app.dedupe_result {
                    if app.dedupe_scroll + 1 < result.duplicates.len() {
                        app.dedupe_scroll += 1;
                    }
                }
            }
            KeyCode::Char('c') => {
                app.dedupe_selected_canonical = app.dedupe_scroll;
                if app.dedupe_selected_duplicates.len() > app.dedupe_scroll {
                    app.dedupe_selected_duplicates[app.dedupe_scroll] = false;
                }
            }
            KeyCode::Char('d') => {
                if app.dedupe_selected_duplicates.len() > app.dedupe_scroll
                    && app.dedupe_scroll != app.dedupe_selected_canonical
                {
                    app.dedupe_selected_duplicates[app.dedupe_scroll] =
                        !app.dedupe_selected_duplicates[app.dedupe_scroll];
                }
            }
            KeyCode::Enter => {
                let selected_count = app
                    .dedupe_selected_duplicates
                    .iter()
                    .enumerate()
                    .filter(|(i, &selected)| selected && *i != app.dedupe_selected_canonical)
                    .count();
                if selected_count > 0 {
                    app.push_state(AppState::DedupeConfirm);
                } else {
                    app.brief_error = Some((
                        "No duplicates selected to close".to_string(),
                        std::time::Instant::now(),
                    ));
                }
            }
            KeyCode::Char('o') => {
                if let Some(result) = &app.dedupe_result {
                    if let Some(dup) = result.duplicates.get(app.dedupe_scroll) {
                        let url =
                            format!("https://github.com/{}/issues/{}", app.repo, dup.external_id);
                        let _ = std::process::Command::new("open").arg(&url).spawn();
                    }
                }
            }
            KeyCode::Char('O') => {
                if let Some(result) = &app.dedupe_result {
                    if let Some(canonical) = result.duplicates.get(app.dedupe_selected_canonical) {
                        let url = format!(
                            "https://github.com/{}/issues/{}",
                            app.repo, canonical.external_id
                        );
                        let _ = std::process::Command::new("open").arg(&url).spawn();
                    }
                }
            }
            _ => {}
        },
        AppState::DedupeConfirm => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Esc | KeyCode::Char('n') => {
                app.pop_state();
            }
            KeyCode::Enter | KeyCode::Char('y') => {
                app.pop_state();
                execute_dedupe(app);
            }
            _ => {}
        },
        AppState::SelectSlackChannel => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Esc => {
                app.state = AppState::SelectAction;
            }
            KeyCode::Up => {
                if app.selected_slack_channel > 0 {
                    app.selected_slack_channel -= 1;
                }
            }
            KeyCode::Down => {
                let max = SlackChannel::all().len() - 1;
                if app.selected_slack_channel < max {
                    app.selected_slack_channel += 1;
                }
            }
            KeyCode::PageUp => {
                app.selected_slack_channel = app.selected_slack_channel.saturating_sub(5);
            }
            KeyCode::PageDown => {
                let max = SlackChannel::all().len() - 1;
                app.selected_slack_channel = (app.selected_slack_channel + 5).min(max);
            }
            KeyCode::Home => {
                app.selected_slack_channel = 0;
            }
            KeyCode::End => {
                app.selected_slack_channel = SlackChannel::all().len().saturating_sub(1);
            }
            KeyCode::Enter => {
                let channels = SlackChannel::all();
                if app.selected_slack_channel < channels.len() {
                    app.pending_slack_channel = Some(channels[app.selected_slack_channel]);
                    app.slack_comment_buffer.clear();
                    app.slack_comment_cursor = 0;
                    app.state = AppState::SlackCommentInput;
                }
            }
            _ => {}
        },
        AppState::SlackCommentInput => match key_code {
            KeyCode::Esc => {
                app.slack_comment_buffer.clear();
                app.slack_comment_cursor = 0;
                app.slack_mention_query_start = None;
                app.slack_mention_suggestions.clear();
                app.pending_slack_channel = None;
                app.state = AppState::SelectAction;
            }
            KeyCode::Enter => {
                if !app.slack_mention_suggestions.is_empty() {
                    complete_slack_mention(app);
                    app.slack_comment_cursor = app.slack_comment_buffer.len();
                } else if let (Some(issue), Some(channel)) =
                    (&app.current_issue, app.pending_slack_channel)
                {
                    let issue_url = issue.url.clone();
                    let comment = if app.slack_comment_buffer.is_empty() {
                        None
                    } else {
                        Some(app.slack_comment_buffer.clone())
                    };
                    let agent_metadata =
                        if app.launched_task_id.is_some() || app.last_session_url.is_some() {
                            Some(slack::AgentMetadata {
                                task_id: app.launched_task_id.clone(),
                                session_url: app.last_session_url.clone(),
                            })
                        } else {
                            None
                        };
                    log_action(
                        app,
                        "Slack Post",
                        Some(&format!("{}: {}", channel.display_name(), issue_url)),
                    );
                    let sender_slack_id = app.sender_slack_id.clone();
                    app.slack_comment_buffer.clear();
                    app.pending_slack_channel = None;
                    app.start_loading(LoadingTask::PostToSlack, None);

                    let tx = app.bg_tx.clone();
                    std::thread::spawn(move || {
                        let slack_success = slack::post_to_channel(
                            channel,
                            &issue_url,
                            comment.as_deref(),
                            agent_metadata,
                            sender_slack_id.as_deref(),
                        );
                        let _ = tx.send(BackgroundResult::SlackPosted(slack_success, channel));
                    });
                }
            }
            KeyCode::Tab => {
                if !app.slack_mention_suggestions.is_empty() {
                    complete_slack_mention(app);
                    app.slack_comment_cursor = app.slack_comment_buffer.len();
                }
            }
            KeyCode::Left => {
                if app.slack_mention_suggestions.is_empty() {
                    app.slack_comment_cursor =
                        move_cursor_left(&app.slack_comment_buffer, app.slack_comment_cursor);
                }
            }
            KeyCode::Right => {
                if app.slack_mention_suggestions.is_empty() {
                    app.slack_comment_cursor =
                        move_cursor_right(&app.slack_comment_buffer, app.slack_comment_cursor);
                }
            }
            KeyCode::Up => {
                if !app.slack_mention_suggestions.is_empty() && app.selected_slack_mention > 0 {
                    app.selected_slack_mention -= 1;
                }
            }
            KeyCode::Down => {
                if !app.slack_mention_suggestions.is_empty()
                    && app.selected_slack_mention < app.slack_mention_suggestions.len() - 1
                {
                    app.selected_slack_mention += 1;
                }
            }
            KeyCode::Backspace => {
                app.slack_comment_cursor = delete_char_before_cursor(
                    &mut app.slack_comment_buffer,
                    app.slack_comment_cursor,
                );
                if let Some(start) = app.slack_mention_query_start {
                    if app.slack_comment_cursor < start {
                        app.slack_mention_query_start = None;
                        app.slack_mention_suggestions.clear();
                    } else {
                        update_slack_mention_suggestions(app);
                    }
                }
            }
            KeyCode::Char('@') => {
                app.slack_comment_cursor = insert_char_at_cursor(
                    &mut app.slack_comment_buffer,
                    app.slack_comment_cursor,
                    '@',
                );
                app.slack_mention_query_start = Some(app.slack_comment_cursor);
                ensure_slack_users_loaded(app);
                update_slack_mention_suggestions(app);
            }
            KeyCode::Char(' ') => {
                app.slack_comment_cursor = insert_char_at_cursor(
                    &mut app.slack_comment_buffer,
                    app.slack_comment_cursor,
                    ' ',
                );
                app.slack_mention_query_start = None;
                app.slack_mention_suggestions.clear();
            }
            KeyCode::Char(c) => {
                app.slack_comment_cursor = insert_char_at_cursor(
                    &mut app.slack_comment_buffer,
                    app.slack_comment_cursor,
                    c,
                );
                if app.slack_mention_query_start.is_some() {
                    update_slack_mention_suggestions(app);
                }
            }
            _ => {}
        },
        AppState::ViewLogTail => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Esc => {
                app.log_tail_lines.clear();
                app.log_tail_path = None;
                app.log_tail_issue_number = None;
                app.log_summary = None;
                app.log_summary_loading = false;
                app.pop_state();
            }
            KeyCode::Char('j') | KeyCode::Down => {
                let max = app.log_tail_lines.len().saturating_sub(1);
                app.log_tail_scroll = app.log_tail_scroll.saturating_add(1).min(max);
            }
            KeyCode::Char('k') | KeyCode::Up => {
                app.log_tail_scroll = app.log_tail_scroll.saturating_sub(1);
            }
            KeyCode::PageDown => {
                let max = app.log_tail_lines.len().saturating_sub(1);
                app.log_tail_scroll = app.log_tail_scroll.saturating_add(20).min(max);
            }
            KeyCode::PageUp => {
                app.log_tail_scroll = app.log_tail_scroll.saturating_sub(20);
            }
            KeyCode::Char('G') | KeyCode::End => {
                app.log_tail_scroll = app.log_tail_lines.len().saturating_sub(1);
            }
            KeyCode::Char('g') | KeyCode::Home => {
                app.log_tail_scroll = 0;
            }
            KeyCode::Char('S') => {
                if !app.log_summary_loading && app.log_summary.is_none() {
                    if let Some(client) = &app.agent_client {
                        app.log_summary_loading = true;
                        let logs = app.log_tail_lines.join("\n");
                        let tx = app.bg_tx.clone();
                        let client = client.clone();
                        std::thread::spawn(move || {
                            let result = summarize_logs_via_server(&client, &logs);
                            let _ = tx.send(BackgroundResult::LogSummaryCompleted(result));
                        });
                    } else {
                        app.log_summary = Some("No agent client configured.".to_string());
                    }
                }
            }
            _ => {}
        },
        AppState::Loading => {}
        AppState::PowerTriageConfig => {
            let config_start = 2;

            match key_code {
                KeyCode::Char('H') => {
                    app.go_home();
                }
                KeyCode::Esc => {
                    app.pop_state();
                }
                KeyCode::Up => {
                    if app.triage_selected_item > 0 {
                        app.triage_selected_item -= 1;
                    }
                }
                KeyCode::Down => {
                    let max_item = config_start + 1;
                    if app.triage_selected_item < max_item {
                        app.triage_selected_item += 1;
                    }
                }
                KeyCode::Backspace => {
                    if app.triage_selected_item == config_start {
                        app.triage_issues_per_agent_input.pop();
                    } else if app.triage_selected_item == config_start + 1 {
                        app.triage_num_agents_input.pop();
                    }
                }
                KeyCode::Enter => {
                    if app.triage_selected_item == 0 {
                        let issues_per_agent = app
                            .triage_issues_per_agent_input
                            .parse::<usize>()
                            .unwrap_or(app.triage_issues_per_agent);
                        let num_agents = app
                            .triage_num_agents_input
                            .parse::<usize>()
                            .unwrap_or(app.triage_num_agents);
                        app.triage_issues_per_agent = issues_per_agent.max(1);
                        app.triage_num_agents = num_agents.max(1);
                        let total = app.triage_issues_per_agent * app.triage_num_agents;
                        if total > 100 {
                            app.brief_error = Some((
                                format!(
                                    "Max 100 issues per run ({} × {} = {})",
                                    app.triage_issues_per_agent, app.triage_num_agents, total
                                ),
                                std::time::Instant::now(),
                            ));
                        } else {
                            start_power_triage(app);
                        }
                    } else if app.triage_selected_item == 1 {
                        app.triage_runs_scroll = 0;
                        app.push_state(AppState::TriageRunsList);
                    }
                }
                KeyCode::Char(c) if c.is_ascii_digit() => {
                    let changed = if app.triage_selected_item == config_start {
                        app.triage_issues_per_agent_input.push(c);
                        true
                    } else if app.triage_selected_item == config_start + 1 {
                        app.triage_num_agents_input.push(c);
                        true
                    } else {
                        false
                    };
                    if changed {
                        let issues_per_agent = app
                            .triage_issues_per_agent_input
                            .parse::<usize>()
                            .unwrap_or(app.triage_issues_per_agent);
                        let num_agents = app
                            .triage_num_agents_input
                            .parse::<usize>()
                            .unwrap_or(app.triage_num_agents);
                        app.triage_issues_per_agent = issues_per_agent.max(1);
                        app.triage_num_agents = num_agents.max(1);
                        fetch_triage_config_data(app);
                    }
                }
                _ => {}
            }
        }
        AppState::TriageRunsList => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Up => {
                if app.triage_runs_scroll > 0 {
                    app.triage_runs_scroll -= 1;
                }
            }
            KeyCode::Down => {
                if app.triage_runs_scroll + 1 < app.triage_runs.len() {
                    app.triage_runs_scroll += 1;
                }
            }
            KeyCode::Enter => {
                if app.triage_runs_scroll < app.triage_runs.len() {
                    app.selected_triage_run = Some(app.triage_runs_scroll);
                    app.push_state(AppState::TriageRunDetail);
                }
            }
            KeyCode::Char('d') => {
                if let Some(run) = app.triage_runs.get(app.triage_runs_scroll) {
                    let date = run.date.clone();
                    if let Some(ref client) = app.agent_client {
                        app.status_message = format!("Deleting triage run {}...", date);
                        match client.clear_triage_history_by_date(&date) {
                            Ok(resp) => {
                                app.status_message = resp.message;
                                app.triage_run_filter_agent_id = None;
                                app.triage_run_filter_issues.clear();
                                app.triage_runs.remove(app.triage_runs_scroll);
                                if app.triage_runs_scroll >= app.triage_runs.len()
                                    && app.triage_runs_scroll > 0
                                {
                                    app.triage_runs_scroll -= 1;
                                }
                                fetch_triage_config_data(app);
                            }
                            Err(e) => {
                                app.status_message = format!("Failed to delete: {}", e);
                            }
                        }
                    }
                }
            }
            _ => {}
        },
        AppState::TriageRunDetail => match key_code {
            KeyCode::Esc => {
                app.selected_triage_run = None;
                app.pop_state();
            }
            KeyCode::Char('r') => {
                fetch_triage_results(app);
            }
            KeyCode::Char('d') => {
                if let Some(run_idx) = app.selected_triage_run {
                    if let Some(run) = app.triage_runs.get(run_idx) {
                        let date = run.date.clone();
                        if let Some(ref client) = app.agent_client {
                            app.status_message = format!("Deleting triage run {}...", date);
                            match client.clear_triage_history_by_date(&date) {
                                Ok(resp) => {
                                    app.status_message = resp.message;
                                    app.triage_run_filter_agent_id = None;
                                    app.triage_run_filter_issues.clear();
                                    app.triage_runs.remove(run_idx);
                                    app.selected_triage_run = None;
                                    fetch_triage_config_data(app);
                                    app.pop_state();
                                }
                                Err(e) => {
                                    app.status_message = format!("Failed to delete: {}", e);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        },
        AppState::TriageActiveRuns => {
            let running_jobs: Vec<i32> = app
                .cached_agents
                .iter()
                .filter(|a| {
                    a.is_triage()
                        && matches!(
                            a.task_state.as_str(),
                            "QUEUED" | "INPROGRESS" | "IN_PROGRESS"
                        )
                })
                .map(|a| a.id)
                .collect();

            match key_code {
                KeyCode::Char('q') => return HandleResult::Exit,
                KeyCode::Esc => {
                    app.pop_state();
                }
                KeyCode::Up => {
                    if app.active_runs_scroll > 0 {
                        app.active_runs_scroll -= 1;
                    }
                }
                KeyCode::Down => {
                    if app.active_runs_scroll + 1 < running_jobs.len() {
                        app.active_runs_scroll += 1;
                    }
                }
                KeyCode::Enter => {
                    if let Some(&agent_id) = running_jobs.get(app.active_runs_scroll) {
                        app.build_inbox_items();
                        if let Some(pos) = app.inbox_items.iter().position(
                            |(_, item)| matches!(item, InboxItem::Agent(id) if *id == agent_id),
                        ) {
                            app.inbox_scroll = pos;
                        }
                        app.push_state(AppState::ViewAgentIssues);
                    }
                }
                KeyCode::Char('o') => {
                    if let Some(&agent_id) = running_jobs.get(app.active_runs_scroll) {
                        if let Some(agent) = app.get_agent_by_id(agent_id) {
                            if let Some(session_url) = &agent.session_url {
                                let _ = std::process::Command::new("open").arg(session_url).spawn();
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        AppState::ViewDebugLogs => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Char('H') => {
                app.go_home();
            }
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.debug_log_scroll = app.debug_log_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if app.debug_log_scroll + 1 < app.debug_log_lines.len() {
                    app.debug_log_scroll += 1;
                }
            }
            KeyCode::PageUp => {
                app.debug_log_scroll = app.debug_log_scroll.saturating_sub(20);
            }
            KeyCode::PageDown => {
                let max = app.debug_log_lines.len().saturating_sub(1);
                app.debug_log_scroll = (app.debug_log_scroll + 20).min(max);
            }
            KeyCode::Home => {
                app.debug_log_scroll = 0;
            }
            KeyCode::End => {
                app.debug_log_scroll = app.debug_log_lines.len().saturating_sub(1);
            }
            KeyCode::Char('r') => {
                app.debug_log_lines = read_debug_log_tail(500);
                app.debug_log_scroll = app.debug_log_lines.len().saturating_sub(1);
            }
            KeyCode::Char('o') => {
                let path = get_debug_log_path();
                let _ = std::process::Command::new("open").arg(path).spawn();
            }
            _ => {}
        },
        AppState::AgentDetail => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Char('H') => {
                app.go_home();
            }
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Enter => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        if let Some(issue_num) = agent.issue_number_u32() {
                            if let Some(issue) = github::fetch_issue(&app.repo, issue_num) {
                                app.current_issue = Some(issue);
                                app.selected_action = 0;
                                app.action_scroll = 0;
                                app.issue_scroll = 0;
                                app.push_state(AppState::SelectAction);
                            }
                        }
                    }
                }
            }
            KeyCode::Char('o') => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        if let Some(url) = &agent.session_url {
                            let _ = std::process::Command::new("open").arg(url).spawn();
                        }
                    }
                }
            }
            KeyCode::Char('c') => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        if let Some(url) = &agent.session_url {
                            copy_to_clipboard(url);
                        }
                    }
                }
            }
            KeyCode::Char('t') => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        if let Some(task_id) = &agent.task_id {
                            copy_to_clipboard(task_id);
                        }
                    }
                }
            }
            KeyCode::Char('P') => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        if let Some(pr_url) = &agent.pr_url {
                            let _ = std::process::Command::new("open").arg(pr_url).spawn();
                        }
                    }
                }
            }
            KeyCode::Char('b') => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        if let Some(branch) = &agent.branch_name {
                            copy_to_clipboard(branch);
                        }
                    }
                }
            }
            KeyCode::Char('a') => {
                if let Some(agent_id) = app.selected_agent_id {
                    let is_archived = app.is_agent_archived(agent_id);
                    app.inbox_states.insert(agent_id, !is_archived);
                    app.build_inbox_items();
                    app.pop_state();
                }
            }
            KeyCode::Char('i') => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        if let Some(issue_num) = agent.issue_number_u32() {
                            if let Some(issue) = github::fetch_issue(&app.repo, issue_num) {
                                app.current_issue = Some(issue);
                                app.selected_action = 0;
                                app.action_scroll = 0;
                                app.issue_scroll = 0;
                                app.push_state(AppState::SelectAction);
                            }
                        } else if agent.is_triage() {
                            if let Some(issue_num_str) =
                                agent.triage_external_ids().and_then(|v| v.first().cloned())
                            {
                                if let Ok(issue_num_u32) = issue_num_str.parse::<u32>() {
                                    if let Some(issue) =
                                        github::fetch_issue(&app.repo, issue_num_u32)
                                    {
                                        app.current_issue = Some(issue);
                                        app.selected_action = 0;
                                        app.action_scroll = 0;
                                        app.issue_scroll = 0;
                                        app.push_state(AppState::SelectAction);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            KeyCode::Char('x') => {
                if let Some(agent_id) = app.selected_agent_id {
                    let issue_number = app
                        .get_agent_by_id(agent_id)
                        .and_then(|a| a.issue_number_u32());
                    clear_agent_assignment_bg(app, agent_id, issue_number);
                    app.pop_state();
                }
            }
            KeyCode::Char('r') => {
                if let Some(agent_id) = app.selected_agent_id {
                    if let Some(agent) = app.get_agent_by_id(agent_id) {
                        let is_fix = agent.is_fix();
                        let is_dedupe = agent.is_dedupe();
                        let is_triage = agent.is_triage();
                        if is_fix || is_dedupe {
                            if let Some(issue_num) = agent.issue_number_u32() {
                                if let Some(issue) = github::fetch_issue(&app.repo, issue_num) {
                                    app.inbox_states.insert(agent_id, true);
                                    if let Some(ref client) = &app.agent_client {
                                        let _ = client.update_agent_inbox_state(agent_id, true);
                                    }
                                    app.build_inbox_items();
                                    app.current_issue = Some(issue);
                                    if is_dedupe {
                                        app.dedupe_prompt_buffer.clear();
                                        app.state = AppState::DedupePromptInput;
                                    } else {
                                        if !app.last_agent_prompt.is_empty() {
                                            app.agent_prompt_buffer = app.last_agent_prompt.clone();
                                            app.agent_prompt_cursor = app.agent_prompt_buffer.len();
                                        } else {
                                            app.agent_prompt_buffer.clear();
                                            app.agent_prompt_cursor = 0;
                                        }
                                        app.state = AppState::AgentPromptInput;
                                    }
                                }
                            }
                        } else if is_triage {
                            if let Some(external_ids) = agent.external_ids.clone() {
                                app.inbox_states.insert(agent_id, true);
                                if let Some(ref client) = &app.agent_client {
                                    let _ = client.update_agent_inbox_state(agent_id, true);
                                }
                                app.build_inbox_items();
                                rerun_triage_agent(app, external_ids);
                            }
                        }
                    }
                }
            }
            KeyCode::Char('d') => {
                let Some(agent_id) = app.selected_agent_id else {
                    app.brief_error =
                        Some(("No agent selected".to_string(), std::time::Instant::now()));
                    return HandleResult::Continue;
                };
                let Some(agent) = app.get_agent_by_id(agent_id) else {
                    app.brief_error = Some((
                        "Agent not found in cache".to_string(),
                        std::time::Instant::now(),
                    ));
                    return HandleResult::Continue;
                };

                let is_dedupe = agent.is_dedupe();
                let is_done = matches!(agent.task_state.as_str(), "SUCCEEDED" | "SUCCESS");
                let is_addressed = agent
                    .dedupe_result
                    .as_ref()
                    .map(|dr| dr.is_addressed)
                    .unwrap_or(false);
                let issue_num_str = agent
                    .trigger_issue_number
                    .clone()
                    .unwrap_or_else(|| "?".to_string());
                let issue_num_u32 = agent.issue_number_u32();

                log::debug!(
                    "[DEDUPE] Review check: is_dedupe={} is_done={} is_addressed={}",
                    is_dedupe,
                    is_done,
                    is_addressed
                );

                if !is_dedupe {
                    app.brief_error =
                        Some(("Not a dedupe agent".to_string(), std::time::Instant::now()));
                    return HandleResult::Continue;
                }
                if !is_done {
                    app.brief_error = Some((
                        format!("Agent still running (status: {})", agent.task_state),
                        std::time::Instant::now(),
                    ));
                    return HandleResult::Continue;
                }
                if is_addressed {
                    app.brief_error = Some((
                        "Dedupe already reviewed".to_string(),
                        std::time::Instant::now(),
                    ));
                    return HandleResult::Continue;
                }

                let Some(ref client) = app.agent_client else {
                    app.brief_error = Some((
                        "Not connected to server".to_string(),
                        std::time::Instant::now(),
                    ));
                    return HandleResult::Continue;
                };

                log::debug!("[DEDUPE] Fetching dedupe result for agent_id={}", agent_id);
                let db_result = match client.get_dedupe_result(agent_id) {
                    Ok(dr) => {
                        log::debug!(
                            "[DEDUPE] API response: found={} duplicates={}",
                            dr.found,
                            dr.duplicates.len()
                        );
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
                                reason: "Canonical issue (oldest/most complete)".to_string(),
                            });
                            for d in dr.duplicates {
                                gh_dups.push(github::DuplicateCandidate {
                                    external_id: d.issue_number.to_string(),
                                    confidence: d.confidence,
                                    reason: d.reason,
                                });
                            }
                            Some(github::DedupeResult {
                                canonical_external_id,
                                duplicates: gh_dups,
                                analysis_summary: dr.analysis_summary.unwrap_or_default(),
                            })
                        } else {
                            log::debug!("[DEDUPE] API returned found=false");
                            None
                        }
                    }
                    Err(e) => {
                        log::error!("[DEDUPE] API error: {}", e);
                        app.brief_error =
                            Some((format!("Server error: {}", e), std::time::Instant::now()));
                        return HandleResult::Continue;
                    }
                };

                let Some(result) = db_result else {
                    app.brief_error = Some((
                        format!("No duplicates found for #{}", issue_num_str),
                        std::time::Instant::now(),
                    ));
                    return HandleResult::Continue;
                };

                if !result.has_duplicates() {
                    app.brief_error = Some((
                        format!("No duplicates found for #{}", issue_num_str),
                        std::time::Instant::now(),
                    ));
                    return HandleResult::Continue;
                }

                if let Some(issue_num) = issue_num_u32 {
                    if let Some(issue) = github::fetch_issue(&app.repo, issue_num) {
                        app.current_issue = Some(issue);
                    }
                }
                app.dedupe_reviewing_agent_id = Some(agent_id);
                app.dedupe_result = Some(result.clone());
                let canonical_idx = result
                    .duplicates
                    .iter()
                    .position(|d| d.external_id == result.canonical_external_id)
                    .unwrap_or(0);
                app.dedupe_selected_canonical = canonical_idx;
                app.dedupe_selected_duplicates = vec![false; result.duplicates.len()];
                for (i, dup) in result.duplicates.iter().enumerate() {
                    if i != canonical_idx && dup.confidence > 0.7 {
                        app.dedupe_selected_duplicates[i] = true;
                    }
                }
                app.dedupe_scroll = 0;
                app.push_state(AppState::DedupeReview);
            }
            KeyCode::Char('l') => {
                if let Some(agent_id) = app.selected_agent_id {
                    let agent_data = app.get_agent_by_id(agent_id).and_then(|agent| {
                        agent.log_path.as_ref().map(|log_path_str| {
                            (
                                std::path::PathBuf::from(log_path_str),
                                agent.issue_number_u32(),
                                agent.summary.clone(),
                            )
                        })
                    });
                    if let Some((log_path, issue_number, summary)) = agent_data {
                        app.log_tail_lines.clear();
                        app.log_tail_path = Some(log_path.clone());
                        app.log_tail_scroll = 0;
                        app.log_tail_issue_number = issue_number;
                        app.log_summary = summary;
                        app.log_summary_loading = false;
                        let tx = app.bg_tx.clone();
                        std::thread::spawn(move || {
                            use std::io::{BufRead, BufReader};
                            use std::process::{Command, Stdio};
                            if let Ok(mut child) = Command::new("tail")
                                .arg("-f")
                                .arg("-n")
                                .arg("+1")
                                .arg(&log_path)
                                .stdout(Stdio::piped())
                                .spawn()
                            {
                                if let Some(stdout) = child.stdout.take() {
                                    let reader = BufReader::new(stdout);
                                    for line in reader.lines().map_while(Result::ok) {
                                        if tx.send(BackgroundResult::LogLine(line)).is_err() {
                                            break;
                                        }
                                    }
                                }
                            }
                        });
                        app.push_state(AppState::ViewLogTail);
                    }
                }
            }
            _ => {}
        },
        AppState::IssuesInbox => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Char('H') => {
                app.go_home();
            }
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.issues_inbox_scroll = app.issues_inbox_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let max = app.issues_inbox_items.len().saturating_sub(1);
                if app.issues_inbox_scroll < max {
                    app.issues_inbox_scroll += 1;
                }
            }
            KeyCode::Char('n') => {
                if !app.issues_inbox_loading {
                    app.issues_inbox_page += 1;
                    load_issues_inbox(app);
                }
            }
            KeyCode::Char('p') => {
                if app.issues_inbox_page > 0 && !app.issues_inbox_loading {
                    app.issues_inbox_page -= 1;
                    load_issues_inbox(app);
                }
            }
            KeyCode::Enter => {
                if let Some(issue) = app.issues_inbox_items.get(app.issues_inbox_scroll).cloned() {
                    app.current_issue = Some(issue);
                    app.selected_action = 0;
                    app.action_scroll = 0;
                    app.issue_scroll = 0;
                    app.push_state(AppState::SelectAction);
                }
            }
            KeyCode::Char('f') => {
                app.issue_inbox_filter = app.issue_inbox_filter.next();
                app.issues_inbox_items.clear();
                app.issues_inbox_scroll = 0;
                app.issues_inbox_page = 0;
                app.issues_inbox_has_more = true;
                load_issues_inbox(app);
            }
            KeyCode::Char('F') => {
                app.issue_inbox_filter = app.issue_inbox_filter.prev();
                app.issues_inbox_items.clear();
                app.issues_inbox_scroll = 0;
                app.issues_inbox_page = 0;
                app.issues_inbox_has_more = true;
                load_issues_inbox(app);
            }
            KeyCode::Char('o') => {
                if let Some(issue) = app.issues_inbox_items.get(app.issues_inbox_scroll) {
                    let _ = std::process::Command::new("open").arg(&issue.url).spawn();
                }
            }
            KeyCode::Char('a') => {
                if let Some(issue) = app.issues_inbox_items.get(app.issues_inbox_scroll).cloned() {
                    if let Some(agent) = app.get_agent_for_issue(issue.number) {
                        let agent_id = agent.id;
                        app.current_issue = Some(issue);
                        app.selected_agent_id = Some(agent_id);
                        app.push_state(AppState::AgentDetail);
                    } else {
                        app.current_issue = Some(issue);
                        app.selected_agent_mode = 0;
                        app.push_state(AppState::AgentModeSelect);
                    }
                }
            }
            KeyCode::Char('r') => {
                app.issues_inbox_items.clear();
                app.issues_inbox_scroll = 0;
                load_issues_inbox(app);
            }
            _ => {}
        },
        AppState::ReadyForAgent => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Char('H') => {
                app.go_home();
            }
            KeyCode::Esc => {
                app.pop_state();
            }
            KeyCode::Tab => {
                app.ready_for_agent_show_rejected = !app.ready_for_agent_show_rejected;
                app.ready_for_agent_scroll = 0;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.ready_for_agent_scroll = app.ready_for_agent_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let max = if app.ready_for_agent_show_rejected {
                    app.ready_for_agent_rejected.len().saturating_sub(1)
                } else {
                    app.ready_for_agent_candidates.len().saturating_sub(1)
                };
                if app.ready_for_agent_scroll < max {
                    app.ready_for_agent_scroll += 1;
                }
            }
            KeyCode::Enter => {
                let issue_number = if app.ready_for_agent_show_rejected {
                    app.ready_for_agent_rejected
                        .get(app.ready_for_agent_scroll)
                        .and_then(|r| r.external_id.parse::<u32>().ok())
                } else {
                    app.ready_for_agent_candidates
                        .get(app.ready_for_agent_scroll)
                        .and_then(|c| c.external_id.parse::<u32>().ok())
                };
                if let Some(num) = issue_number {
                    if let Some(issue) = github::fetch_issue(&app.repo, num) {
                        app.current_issue = Some(issue);
                        app.selected_action = 0;
                        app.action_scroll = 0;
                        app.issue_scroll = 0;
                        app.push_state(AppState::SelectAction);
                    }
                }
            }
            KeyCode::Char('a') => {
                if !app.ready_for_agent_show_rejected {
                    if let Some(candidate) = app
                        .ready_for_agent_candidates
                        .get(app.ready_for_agent_scroll)
                    {
                        if let Ok(issue_number) = candidate.external_id.parse::<u32>() {
                            if let Some(issue) = github::fetch_issue(&app.repo, issue_number) {
                                app.current_issue = Some(issue);
                                launch_fix_agent(app, false);
                            }
                        }
                    }
                }
            }
            KeyCode::Char('o') => {
                let issue_number = if app.ready_for_agent_show_rejected {
                    app.ready_for_agent_rejected
                        .get(app.ready_for_agent_scroll)
                        .and_then(|r| r.external_id.parse::<u32>().ok())
                } else {
                    app.ready_for_agent_candidates
                        .get(app.ready_for_agent_scroll)
                        .and_then(|c| c.external_id.parse::<u32>().ok())
                };
                if let Some(num) = issue_number {
                    let url = format!("https://github.com/{}/issues/{}", app.repo, num);
                    let _ = std::process::Command::new("open").arg(&url).spawn();
                }
            }
            KeyCode::Char('r') => {
                fetch_triage_results(app);
            }
            _ => {}
        },
        AppState::PowerTriageRunning => match key_code {
            KeyCode::Char('q') => return HandleResult::Exit,
            KeyCode::Char('H') => {
                app.go_home();
            }
            KeyCode::Esc => {
                app.pop_state();
            }
            _ => {}
        },
    }
    HandleResult::Continue
}

pub fn handle_agent_launched_key(app: &mut App, key_code: KeyCode) -> HandleResult {
    match key_code {
        KeyCode::Char('q') => return HandleResult::Exit,
        KeyCode::Esc => {
            if app.launched_agent_type.as_deref() == Some("dedupe") {
                app.launched_task_id = None;
                app.launched_task_state = None;
                app.launched_agent_type = None;
                app.dedupe_candidates.clear();
                app.state = AppState::SelectAction;
            }
        }
        KeyCode::Up | KeyCode::Char('k') => {
            app.prompt_scroll = app.prompt_scroll.saturating_sub(1);
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.prompt_scroll = app.prompt_scroll.saturating_add(1);
        }
        KeyCode::PageUp => {
            app.prompt_scroll = app.prompt_scroll.saturating_sub(10);
        }
        KeyCode::PageDown => {
            app.prompt_scroll = app.prompt_scroll.saturating_add(10);
        }
        KeyCode::Home | KeyCode::Char('g') => {
            app.prompt_scroll = 0;
        }
        KeyCode::Enter => {
            if app.launched_agent_type.as_deref() == Some("dedupe") {
                if app.dedupe_result.is_some() {
                    app.launched_task_id = None;
                    app.launched_task_state = None;
                    app.launched_agent_type = None;
                    app.state = AppState::DedupeReview;
                } else {
                    app.status_message =
                        "Dedupe results not ready yet. Wait for agent to finish.".to_string();
                }
            } else {
                app.launched_task_id = None;
                app.launched_task_state = None;
                app.launched_agent_type = None;
                app.post_action_default_comment =
                    Some("This issue is being investigated by Warp's Cloud Agent.".to_string());
                app.selected_next_label = 0;
                app.state = AppState::SelectLabelOnNext;
            }
        }
        KeyCode::Char('a') => {
            app.build_inbox_items();
            app.inbox_scroll = 0;
            app.state = AppState::ViewAgentIssues;
        }
        KeyCode::Char('t') => {
            if let Some(task_id) = &app.launched_task_id {
                copy_to_clipboard(task_id);
            }
        }
        KeyCode::Char('c') => {
            if let Some(url) = &app.last_session_url {
                copy_to_clipboard(url);
            }
        }
        _ => {}
    }
    HandleResult::Continue
}

fn summarize_logs_via_server(client: &AgentClient, logs: &str) -> Result<String, String> {
    let prompt = format!(
        "Summarize this agent log output concisely. Focus on:\n\
         1. What the agent was trying to do\n\
         2. Key actions taken\n\
         3. Any errors or issues\n\
         4. Final outcome\n\n\
         Keep the summary under 10 lines.\n\n\
         Logs:\n{}\n",
        logs
    );

    let request = LaunchAgentRequest {
        external_id: String::new(),
        repo: String::new(),
        agent_type: "log_summary".to_string(),
        issue_url: None,
        issue_title: None,
        issue_body: None,
        additional_prompt: None,
        secrets: None,
        custom_prompt: Some(prompt),
    };

    let (task_id, _prompt) = client.launch_agent(request)?;

    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_secs(2));
        match client.get_task(&task_id) {
            Ok(status) => match status.state.as_str() {
                "succeeded" => {
                    return status
                        .result
                        .ok_or_else(|| "No result in response".to_string());
                }
                "failed" | "error" => {
                    return Err(status
                        .error_message
                        .unwrap_or_else(|| "Unknown error".to_string()));
                }
                _ => continue,
            },
            Err(e) => return Err(e),
        }
    }

    Err("Timeout waiting for summary".to_string())
}

/// Navigate to the Agents inbox view.
pub fn go_to_agents_inbox(app: &mut App) {
    log::debug!("[UI] Global shortcut: Viewing agents inbox");
    app.build_inbox_items();
    app.inbox_scroll = 0;
    app.clear_nav_stack();
    app.state = AppState::ViewAgentIssues;
}

/// Navigate to the Issues inbox view.
pub fn go_to_issues_inbox(app: &mut App) {
    log::debug!("[UI] Global shortcut: Viewing issues inbox");
    app.issues_inbox_items.clear();
    app.issues_inbox_scroll = 0;
    app.issues_inbox_page = 0;
    app.issues_inbox_has_more = true;
    load_issues_inbox(app);
    app.clear_nav_stack();
    app.state = AppState::IssuesInbox;
}

/// Navigate to issue-by-issue triage (filter selection then triage view).
pub fn go_to_triage_view(app: &mut App) {
    log::debug!("[UI] Global shortcut: Going to triage view");
    app.selected_filter = IssueFilter::all()
        .iter()
        .position(|f| *f == app.issue_filter)
        .unwrap_or(0);
    app.clear_nav_stack();
    app.state = AppState::SelectFilter;
}

/// Returns true if the current state is a text input state where single-char global shortcuts should not apply.
fn is_text_input_state(state: &AppState) -> bool {
    matches!(
        state,
        AppState::PostActionComment
            | AppState::TriageComment
            | AppState::AgentPromptInput
            | AppState::DedupePromptInput
            | AppState::SlackCommentInput
            | AppState::PowerTriageConfig
    )
}

/// Handle global keyboard shortcuts that work from (almost) any state.
/// Returns Some(HandleResult) if the key was handled, None if it should be passed to state-specific handlers.
pub fn handle_global_shortcut(app: &mut App, key_code: KeyCode) -> Option<HandleResult> {
    if is_text_input_state(&app.state) {
        return None;
    }

    match key_code {
        KeyCode::Char('Q') => Some(HandleResult::Exit),
        KeyCode::Char('A') => {
            go_to_agents_inbox(app);
            Some(HandleResult::Continue)
        }
        KeyCode::Char('I') => {
            go_to_issues_inbox(app);
            Some(HandleResult::Continue)
        }
        KeyCode::Char('T') => {
            go_to_triage_view(app);
            Some(HandleResult::Continue)
        }
        KeyCode::F(5) => {
            refresh_theme(app);
            Some(HandleResult::Continue)
        }
        _ => None,
    }
}

/// Re-detect and apply the terminal theme.
pub fn refresh_theme(app: &mut App) {
    log::debug!("[UI] Refreshing theme");
    app.palette.refresh(app.theme_mode);
}
