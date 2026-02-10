//! UI rendering functions for each application state.
//!
//! Uses ratatui to draw the terminal interface based on `AppState`.

use crate::app::state::{
    AgentInboxFilter, AgentMode, App, AppState, HomeMenuItem, InboxItem, InboxSection,
    IssueInboxFilter, LoadingTask,
};
use crate::config;
use crate::server::TriageResultType;
use crate::services::github::IssueFilter;
use crate::services::slack::SlackChannel;
use crate::utils::compute_wrapped_cursor_position;
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};

/// Draws a server disconnection banner at the top of the screen if not connected.
/// Returns the remaining area for the main content.
fn draw_connectivity_banner(
    app: &App,
    f: &mut ratatui::Frame,
    area: ratatui::layout::Rect,
) -> ratatui::layout::Rect {
    if app.server_connected {
        return area;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(area);

    let error_msg = app
        .last_connection_error
        .as_deref()
        .unwrap_or("Unable to connect to server");
    let banner_text = format!(
        "⚠ SERVER OFFLINE: {} - Some features unavailable",
        error_msg
    );
    let banner = Paragraph::new(banner_text)
        .style(
            Style::default()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(Modifier::BOLD),
        )
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Red)),
        );
    f.render_widget(banner, chunks[0]);

    chunks[1]
}

/// Animated progress bar frames for loading states.
pub const PROGRESS_FRAMES: [&str; 8] = [
    "[▱▱▱▱▱▱▱▱]",
    "[▰▱▱▱▱▱▱▱]",
    "[▰▰▱▱▱▱▱▱]",
    "[▰▰▰▱▱▱▱▱]",
    "[▰▰▰▰▱▱▱▱]",
    "[▰▰▰▰▰▱▱▱]",
    "[▰▰▰▰▰▰▱▱]",
    "[▰▰▰▰▰▰▰▱]",
];

/// Helpful tips displayed during loading.
pub const TIPS: [&str; 14] = [
    "💡 Use Power Triage to identify candidate issues for agents to fix",
    "💡 Use DeDupe agents to find potential duplicate issues for review",
    "💡 Launch agents locally to help reproduce and debug issues",
    "💡 Post issues to Slack to get help from the team",
    "💡 Use '@' in comments to mention team members with autocomplete",
    "💡 Press 'f' to change issue filters (untriaged, waiting-user, etc.)",
    "💡 Press 'n' to skip to the next issue, 'b' to go back",
    "💡 Use j/k to scroll through issue details",
    "💡 Press 'o' to open the current issue in your browser",
    "💡 Press 'H' to return to the home menu from any screen",
    "💡 Select an action with ↑/↓ and press Enter to execute",
    "💡 Press 'A' from anywhere to jump to the Agents inbox",
    "💡 Press 'I' from anywhere to jump to the Issues inbox",
    "💡 Press 'T' from anywhere to start issue-by-issue triage",
];

/// ASCII art logo for the loading screen.
pub const ASCII_LOGO: &str = r#"
 ██████╗  ██████╗ ██╗    ██╗███████╗██████╗ 
 ██╔══██╗██╔═══██╗██║    ██║██╔════╝██╔══██╗
 ██████╔╝██║   ██║██║ █╗ ██║█████╗  ██████╔╝
 ██╔═══╝ ██║   ██║██║███╗██║██╔══╝  ██╔══██╗
 ██║     ╚██████╔╝╚███╔███╔╝███████╗██║  ██║
 ╚═╝      ╚═════╝  ╚══╝╚══╝ ╚══════╝╚═╝  ╚═╝
 ███████╗██╗██╗  ██╗███████╗██████╗         
 ██╔════╝██║╚██╗██╔╝██╔════╝██╔══██╗        
 █████╗  ██║ ╚███╔╝ █████╗  ██████╔╝        
 ██╔══╝  ██║ ██╔██╗ ██╔══╝  ██╔══██╗        
 ██║     ██║██╔╝ ██╗███████╗██║  ██║        
 ╚═╝     ╚═╝╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝        
"#;

/// ASCII art logo for power triage mode.
pub const POWER_TRIAGE_LOGO: &str = r#"
 ██████╗  ██████╗ ██╗    ██╗███████╗██████╗ 
 ██╔══██╗██╔═══██╗██║    ██║██╔════╝██╔══██╗
 ██████╔╝██║   ██║██║ █╗ ██║█████╗  ██████╔╝
 ██╔═══╝ ██║   ██║██║███╗██║██╔══╝  ██╔══██╗
 ██║     ╚██████╔╝╚███╔███╔╝███████╗██║  ██║
 ╚═╝      ╚═════╝  ╚══╝╚══╝ ╚══════╝╚═╝  ╚═╝
 ████████╗██████╗ ██╗ █████╗  ██████╗ ███████╗
 ╚══██╔══╝██╔══██╗██║██╔══██╗██╔════╝ ██╔════╝
    ██║   ██████╔╝██║███████║██║  ███╗█████╗  
    ██║   ██╔══██╗██║██╔══██║██║   ██║██╔══╝  
    ██║   ██║  ██║██║██║  ██║╚██████╔╝███████╗
    ╚═╝   ╚═╝  ╚═╝╚═╝╚═╝  ╚═╝ ╚═════╝ ╚══════╝
"#;

/// Returns a styled breadcrumb span showing the navigation path.
fn breadcrumb_span(app: &App) -> Span<'_> {
    Span::styled(
        format!("({})", app.nav_breadcrumb()),
        Style::default().fg(app.palette.secondary),
    )
}

fn title_with_breadcrumb(base_text: String, app: &App, style: Style) -> Paragraph<'_> {
    let title_line = Line::from(vec![
        Span::styled(base_text, style),
        Span::raw("  "),
        breadcrumb_span(app),
    ]);
    Paragraph::new(title_line).block(Block::default().borders(Borders::ALL))
}

/// Renders the loading screen with progress animation and tips.
pub fn draw_loading(app: &App, f: &mut ratatui::Frame) {
    let elapsed_ms = app
        .loading_start
        .map(|start| start.elapsed().as_millis() as usize)
        .unwrap_or(0);

    let progress_idx = (elapsed_ms / 150) % PROGRESS_FRAMES.len();

    let task_desc = if let Some(override_desc) = &app.loading_task_override {
        override_desc.clone()
    } else {
        match &app.loading_task {
            Some(LoadingTask::FetchIssue) => format!(
                "Fetching {} issues from {}",
                app.issue_filter.display_name(),
                app.repo
            ),
            Some(LoadingTask::AddComment) => "Adding comment".to_string(),
            Some(LoadingTask::LaunchAgent) => "Launching agent".to_string(),
            Some(LoadingTask::SyncAgentIssues) => "Fetching agent-assigned issues".to_string(),
            Some(LoadingTask::DedupeExecute) => "Closing duplicate issues".to_string(),
            Some(LoadingTask::PostToSlack) => "Posting to Slack".to_string(),
            Some(LoadingTask::PostActionAddComment) => "Adding comment".to_string(),
            Some(LoadingTask::ClearAgentAssignment) => "Clearing agent assignment".to_string(),
            Some(LoadingTask::PowerTriage) => "Power Triage".to_string(),
            Some(LoadingTask::FetchTriageResults) => "Fetching triage results".to_string(),
            None => "Loading".to_string(),
        }
    };

    let context_line = app.loading_context.as_deref().unwrap_or("");

    let logo_lines: Vec<&str> = ASCII_LOGO.lines().filter(|l| !l.is_empty()).collect();
    let logo_height = logo_lines.len() as u16 + 1;
    let has_context = !context_line.is_empty();

    let constraints: Vec<Constraint> = if has_context {
        vec![
            Constraint::Percentage(15),
            Constraint::Length(logo_height),
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Min(0),
        ]
    } else {
        vec![
            Constraint::Percentage(15),
            Constraint::Length(logo_height),
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Min(0),
        ]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(f.area());

    let mut logo_text: Vec<Line> = logo_lines
        .iter()
        .map(|line| Line::from(Span::styled(*line, Style::default().fg(Color::Cyan))))
        .collect();
    logo_text.push(Line::from(Span::styled(
        "by Warp",
        Style::default().fg(Color::Cyan),
    )));
    let logo = Paragraph::new(logo_text)
        .style(Style::default().add_modifier(Modifier::BOLD))
        .alignment(Alignment::Center);
    f.render_widget(logo, chunks[1]);

    let progress = Paragraph::new(PROGRESS_FRAMES[progress_idx])
        .style(Style::default().fg(Color::Yellow))
        .alignment(Alignment::Center);
    f.render_widget(progress, chunks[2]);

    let task = Paragraph::new(task_desc)
        .style(Style::default().fg(app.palette.primary))
        .alignment(Alignment::Center);
    f.render_widget(task, chunks[3]);

    let tip_chunk = if has_context {
        let context = Paragraph::new(context_line)
            .style(Style::default().fg(app.palette.secondary))
            .alignment(Alignment::Center);
        f.render_widget(context, chunks[4]);
        chunks[5]
    } else {
        chunks[4]
    };

    let tip = Paragraph::new(TIPS[app.loading_tip_idx])
        .style(Style::default().fg(app.palette.secondary))
        .alignment(Alignment::Center);
    f.render_widget(tip, tip_chunk);
}

fn draw_home(app: &App, f: &mut ratatui::Frame) {
    let main_area = draw_connectivity_banner(app, f, f.area());

    let has_update = app.update_available.is_some();
    let logo_lines: Vec<&str> = ASCII_LOGO.lines().filter(|l| !l.is_empty()).collect();
    let logo_height = logo_lines.len() as u16 + 1;

    let constraints = if has_update {
        vec![
            Constraint::Length(2),
            Constraint::Length(logo_height),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(14),
            Constraint::Length(3),
        ]
    } else {
        vec![
            Constraint::Length(2),
            Constraint::Length(logo_height),
            Constraint::Length(1),
            Constraint::Min(14),
            Constraint::Length(3),
        ]
    };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(main_area);

    let mut logo_text: Vec<Line> = logo_lines
        .iter()
        .map(|line| Line::from(Span::styled(*line, Style::default().fg(Color::Cyan))))
        .collect();
    logo_text.push(Line::from(Span::styled(
        "by Warp",
        Style::default().fg(Color::Cyan),
    )));
    let logo = Paragraph::new(logo_text)
        .style(Style::default().add_modifier(Modifier::BOLD))
        .alignment(Alignment::Center);
    f.render_widget(logo, chunks[1]);

    let (menu_chunk, help_chunk) = if has_update {
        let install_hint = config::install_hint();
        let update_text = vec![
            Line::from(Span::styled(
                "⚠ Update available! Run:",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                install_hint,
                Style::default().fg(Color::Yellow),
            )),
        ];
        let update_banner = Paragraph::new(update_text)
            .alignment(Alignment::Center)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Yellow)),
            );
        f.render_widget(update_banner, chunks[2]);
        (chunks[4], chunks[5])
    } else {
        (chunks[3], chunks[4])
    };

    let menu_items = HomeMenuItem::all();
    let mut list_items: Vec<ListItem> = Vec::new();

    for (selectable_idx, item) in menu_items.iter().enumerate() {
        if item.is_debug() && selectable_idx == 3 {
            list_items.push(ListItem::new(Line::from(Span::raw(""))));
            list_items.push(ListItem::new(Line::from(Span::styled(
                "  DEBUG",
                Style::default()
                    .fg(app.palette.secondary)
                    .add_modifier(Modifier::BOLD),
            ))));
        }

        if matches!(item, HomeMenuItem::Quit) {
            list_items.push(ListItem::new(Line::from(Span::raw(""))));
        }

        let is_selected = selectable_idx == app.selected_home_item;
        let marker = if is_selected { "> " } else { "  " };

        let label_style = if is_selected {
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD)
        } else if item.is_debug() {
            Style::default().fg(app.palette.secondary)
        } else {
            Style::default()
        };

        let desc_style = Style::default().fg(app.palette.secondary);

        list_items.push(ListItem::new(Line::from(vec![
            Span::raw(marker),
            Span::styled(format!("{:<16}", item.label()), label_style),
            Span::styled(item.description(), desc_style),
        ])));
    }

    let menu_list = List::new(list_items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(app.palette.secondary)),
    );
    f.render_widget(menu_list, menu_chunk);

    let help = Paragraph::new(
        "↑/↓: navigate | Enter: select | T: triage | A: agents | I: issues | Q/Ctrl-C: quit",
    )
    .block(Block::default().borders(Borders::ALL))
    .style(Style::default().fg(app.palette.secondary))
    .alignment(Alignment::Center);
    f.render_widget(help, help_chunk);
}

fn draw_power_triage_config(app: &App, f: &mut ratatui::Frame) {
    let area = draw_connectivity_banner(app, f, f.area());
    let left_margin = 2u16;
    let content_width = area.width.saturating_sub(left_margin * 2);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(14),
            Constraint::Length(4),
            Constraint::Length(4),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .split(area);

    let mut logo_lines: Vec<Line> = POWER_TRIAGE_LOGO
        .lines()
        .map(|l| Line::from(Span::styled(l, Style::default().fg(Color::LightMagenta))))
        .collect();
    logo_lines.push(Line::from(Span::styled(
        "by Warp",
        Style::default().fg(Color::LightMagenta),
    )));
    let logo = Paragraph::new(logo_lines);
    let logo_area = ratatui::layout::Rect::new(
        chunks[0].x + left_margin,
        chunks[0].y,
        content_width,
        chunks[0].height,
    );
    f.render_widget(logo, logo_area);

    let selected = app.triage_selected_item;
    let item_style = |idx: usize| {
        if selected == idx {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.palette.primary)
        }
    };
    let marker = |idx: usize| if selected == idx { "▸ " } else { "  " };

    let config_start = 2;

    let actions_area = ratatui::layout::Rect::new(
        chunks[1].x + left_margin,
        chunks[1].y,
        content_width,
        chunks[1].height,
    );
    let issues_per_agent = app
        .triage_issues_per_agent_input
        .parse::<usize>()
        .unwrap_or(app.triage_issues_per_agent);
    let num_agents = app
        .triage_num_agents_input
        .parse::<usize>()
        .unwrap_or(app.triage_num_agents);
    let total_issues = issues_per_agent * num_agents;
    let past_runs_count = app.triage_runs.len();
    let actions_lines: Vec<Line> = vec![
        Line::from(Span::styled(
            "─── ACTIONS ───",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(
                "{}Launch Triage ({} issues × {} agents)",
                marker(0),
                issues_per_agent,
                num_agents
            ),
            item_style(0),
        )),
        Line::from(Span::styled(
            format!("{}View Past Runs ({})", marker(1), past_runs_count),
            item_style(1),
        )),
    ];
    let actions = Paragraph::new(actions_lines);
    f.render_widget(actions, actions_area);

    let config_area = ratatui::layout::Rect::new(
        chunks[2].x + left_margin,
        chunks[2].y,
        content_width,
        chunks[2].height,
    );
    let config_lines: Vec<Line> = vec![
        Line::from(Span::styled(
            "─── CONFIGURATION ───",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!(
                "{}Issues per agent: {}",
                marker(config_start),
                app.triage_issues_per_agent_input
            ),
            item_style(config_start),
        )),
        Line::from(Span::styled(
            format!(
                "{}Number of agents: {}",
                marker(config_start + 1),
                app.triage_num_agents_input
            ),
            item_style(config_start + 1),
        )),
    ];
    let config = Paragraph::new(config_lines);
    f.render_widget(config, config_area);

    let batch_area = ratatui::layout::Rect::new(
        chunks[3].x + left_margin,
        chunks[3].y,
        content_width,
        chunks[3].height,
    );
    let batch_text = if app.triage_preview_loading {
        "  Loading...".to_string()
    } else if app.triage_preview_issues.is_empty() {
        "  No untriaged issues available".to_string()
    } else {
        let min_issue = app.triage_preview_issues.iter().min().copied().unwrap_or(0);
        let max_issue = app.triage_preview_issues.iter().max().copied().unwrap_or(0);
        let count = app.triage_preview_issues.len().min(total_issues);
        format!(
            "  Will triage: #{} - #{} ({} issues)",
            min_issue, max_issue, count
        )
    };
    let batch_lines: Vec<Line> = vec![
        Line::from(Span::styled(
            "─── NEXT BATCH ───",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(batch_text, Style::default().fg(Color::Green))),
    ];
    let batch = Paragraph::new(batch_lines);
    f.render_widget(batch, batch_area);

    let coverage_area = ratatui::layout::Rect::new(
        chunks[4].x + left_margin,
        chunks[4].y,
        content_width,
        chunks[4].height,
    );
    let coverage_text = if app.triage_preview_loading {
        "  Loading...".to_string()
    } else {
        let cov = &app.triage_coverage;
        let total = cov.total_open_issues.unwrap_or(0);
        let examined = cov.examined_count;
        let remaining = total.saturating_sub(examined);
        let pct = if total > 0 {
            (examined as f64 / total as f64 * 100.0) as u32
        } else {
            0
        };
        format!(
            "  {} open │ {} examined ({}%) │ {} remaining",
            total, examined, pct, remaining
        )
    };
    let coverage_lines: Vec<Line> = vec![
        Line::from(Span::styled(
            "─── COVERAGE ───",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            coverage_text,
            Style::default().fg(app.palette.secondary),
        )),
    ];
    let coverage = Paragraph::new(coverage_lines);
    f.render_widget(coverage, coverage_area);

    let error_expired = app
        .brief_error
        .as_ref()
        .is_none_or(|(_, t)| t.elapsed() > std::time::Duration::from_secs(3));

    let hint_area = ratatui::layout::Rect::new(
        chunks[6].x + left_margin,
        chunks[6].y,
        content_width,
        chunks[6].height,
    );

    let over_limit = total_issues > 100;
    let hint_text: Line = if let Some((err, _)) = &app.brief_error {
        if !error_expired {
            Line::from(Span::styled(
                format!("❌ {}", err),
                Style::default().fg(Color::Red),
            ))
        } else {
            Line::from(Span::styled(
                if selected < config_start {
                    "↑↓: select │ Enter: run │ Esc: back"
                } else {
                    "↑↓: select │ 0-9: set value │ Backspace: clear │ Esc: back"
                },
                Style::default().fg(app.palette.secondary),
            ))
        }
    } else if over_limit {
        Line::from(Span::styled(
            format!("⚠ Total {} issues exceeds max of 100", total_issues),
            Style::default().fg(Color::Yellow),
        ))
    } else if selected < config_start {
        Line::from(Span::styled(
            "↑↓: select │ Enter: run │ Esc: back",
            Style::default().fg(app.palette.secondary),
        ))
    } else {
        Line::from(Span::styled(
            "↑↓: select │ 0-9: set value │ Backspace: clear │ Esc: back",
            Style::default().fg(app.palette.secondary),
        ))
    };
    let hint = Paragraph::new(hint_text);
    f.render_widget(hint, hint_area);
}

pub fn draw_ui(app: &mut App, f: &mut ratatui::Frame) {
    match app.state {
        AppState::Home => {
            draw_home(app, f);
        }
        AppState::SelectAction => {
            let main_area = f.area();

            if let Some(issue) = &app.current_issue {
                let agent = app.get_agent_for_issue(issue.number);

                let show_agent_box = agent.is_some();

                let agent_box_height = if agent.as_ref().is_some_and(|a| a.is_dedupe()) {
                    10
                } else {
                    8
                };

                let chunks = if show_agent_box {
                    Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([
                            Constraint::Length(3),
                            Constraint::Length(agent_box_height),
                            Constraint::Min(8),
                            Constraint::Length(8),
                        ])
                        .split(main_area)
                } else {
                    Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([
                            Constraint::Length(3),
                            Constraint::Min(10),
                            Constraint::Length(8),
                        ])
                        .split(main_area)
                };

                let has_pending_launch = app
                    .pending_launches
                    .iter()
                    .any(|p| p.issue_number == issue.number);
                let task_state = if has_pending_launch {
                    Some("LAUNCHING")
                } else {
                    agent
                        .as_ref()
                        .map(|a| a.task_state.as_str())
                        .or(app.current_issue_task_state.as_deref())
                };
                let derived_state = issue.derived_state_name(task_state);
                let title = Paragraph::new(Line::from(vec![
                    Span::styled(
                        format!(
                            "[{}] Issue #{} - {}",
                            derived_state, issue.number, issue.title
                        ),
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw("  "),
                    breadcrumb_span(app),
                ]))
                .block(Block::default().borders(Borders::ALL));
                f.render_widget(title, chunks[0]);

                let (details_chunk, actions_chunk) = if let Some(agent) = agent {
                    let task_state_str = agent.task_state.as_str();
                    let status_color = match task_state_str {
                        "QUEUED" => Color::Yellow,
                        "INPROGRESS" | "IN_PROGRESS" => Color::Blue,
                        "SUCCEEDED" | "SUCCESS" | "COMPLETED" => Color::Green,
                        "FAILED" | "FAILURE" => Color::Red,
                        _ => Color::Cyan,
                    };

                    let extract_issue_number = |url: &str| -> Option<u32> {
                        url.rsplit('/').next().and_then(|s| s.parse().ok())
                    };

                    match (agent.agent_type.as_str(), agent.is_local()) {
                        ("dedupe", _) => {
                            let mut lines: Vec<String> =
                                vec![format!("Status: {}", task_state_str)];
                            if let Some(ref url) = agent.session_url {
                                lines.push(format!("Session: {}", url));
                            }
                            let result_line = if let Some(ref dr) = agent.dedupe_result {
                                let canonical_num = extract_issue_number(&dr.canonical_issue_url);
                                let is_current_canonical = canonical_num == Some(issue.number);
                                let is_duplicate = dr.duplicates.iter().any(|d| {
                                    extract_issue_number(&d.issue_url) == Some(issue.number)
                                });
                                if is_current_canonical {
                                    "Result: This issue is the canonical".to_string()
                                } else if is_duplicate {
                                    format!("Result: Duplicate of #{}", canonical_num.unwrap_or(0))
                                } else {
                                    "Result: No duplicates found".to_string()
                                }
                            } else if task_state_str == "SUCCEEDED"
                                || task_state_str == "SUCCESS"
                                || task_state_str == "COMPLETED"
                            {
                                "Result: No duplicates found".to_string()
                            } else {
                                "Result: Pending...".to_string()
                            };
                            lines.push(result_line);
                            if let Some(ref dr) = agent.dedupe_result {
                                if let Some(ref summary) = dr.analysis_summary {
                                    if !summary.is_empty() {
                                        let summary_truncated: String =
                                            summary.chars().take(80).collect();
                                        lines.push(format!("Summary: {}", summary_truncated));
                                    }
                                }
                            }
                            if let Some(ref branch) = agent.branch_name {
                                lines.push(format!("Branch: {}", branch));
                            }
                            if let Some(ref pr) = agent.pr_url {
                                lines.push(format!("PR: {}", pr));
                            }
                            let agent_info = lines.join("\n");
                            let agent_widget = Paragraph::new(agent_info)
                                .block(
                                    Block::default()
                                        .title("Dedupe Agent ('o' session, 'a' details)")
                                        .borders(Borders::ALL),
                                )
                                .style(Style::default().fg(status_color));
                            f.render_widget(agent_widget, chunks[1]);
                        }
                        ("fix", true) => {
                            let mut lines: Vec<String> =
                                vec![format!("Status: {}", task_state_str)];
                            if let Some(ref url) = agent.session_url {
                                lines.push(format!("Session: {}", url));
                            }
                            if let Some(ref log_path) = agent.log_path {
                                lines.push(format!("Logs: {}", log_path));
                            }
                            if let Some(ref summary) = agent.summary {
                                lines.push(format!("Summary: {}", summary));
                            }
                            if let Some(ref branch) = agent.branch_name {
                                lines.push(format!("Branch: {}", branch));
                            }
                            if let Some(ref pr) = agent.pr_url {
                                lines.push(format!("PR: {}", pr));
                            }
                            let agent_info = lines.join("\n");
                            let agent_widget = Paragraph::new(agent_info)
                                .block(
                                    Block::default()
                                        .title("Local Agent ('l' logs, 'o' session, 'a' details)")
                                        .borders(Borders::ALL),
                                )
                                .style(Style::default().fg(status_color));
                            f.render_widget(agent_widget, chunks[1]);
                        }
                        _ => {
                            let session_url = agent
                                .session_url
                                .as_deref()
                                .or(app.current_issue_session_url.as_deref());
                            let mut lines = vec![format!("Status: {}", task_state_str)];
                            if let Some(ref branch) = agent.branch_name {
                                lines.push(format!("Branch: {}", branch));
                            }
                            if let Some(ref pr) = agent.pr_url {
                                lines.push(format!("PR: {}", pr));
                            }
                            lines.push(format!(
                                "Session: {}",
                                session_url.unwrap_or("(polling...)")
                            ));
                            let agent_info = lines.join("\n");
                            let agent_widget = Paragraph::new(agent_info)
                                .block(
                                    Block::default()
                                        .title("Fix Agent ('o' session, 'a' details)")
                                        .borders(Borders::ALL),
                                )
                                .style(Style::default().fg(status_color));
                            f.render_widget(agent_widget, chunks[1]);
                        }
                    }
                    (chunks[2], chunks[3])
                } else {
                    (chunks[1], chunks[2])
                };

                let labels: Vec<String> = issue.labels.iter().map(|l| l.name.clone()).collect();
                let body = issue.body.as_deref().unwrap_or("No description");
                let created = issue.created_at.as_deref().unwrap_or("Unknown");

                let is_agent_candidate = app
                    .ready_for_agent_candidates
                    .iter()
                    .any(|c| c.external_id.parse::<u32>().ok() == Some(issue.number));

                let dedupe_agent = app.get_dedupe_agent_for_issue(issue.number);
                let dedupe_checked_no_dupes = dedupe_agent.is_some_and(|a| {
                    let is_complete =
                        matches!(a.task_state.as_str(), "SUCCEEDED" | "SUCCESS" | "COMPLETED");
                    let has_no_dupes = a
                        .dedupe_result
                        .as_ref()
                        .map(|dr| dr.duplicates.is_empty())
                        .unwrap_or(true);
                    is_complete && has_no_dupes
                });

                let mut badge_lines = String::new();
                if is_agent_candidate {
                    badge_lines.push_str("\n✅ Agent Candidate: Yes (identified by power triage)");
                }
                if dedupe_checked_no_dupes {
                    badge_lines.push_str("\n🔍 Dedupe Checked: No duplicates found");
                }
                if !badge_lines.is_empty() {
                    badge_lines.push('\n');
                }

                let mut details_text = format!(
                    "Author: {}\nCreated: {}\nState: {}\nLabels: {}\nURL: {}{}\n\n{}\n",
                    issue.author.login,
                    created,
                    issue.state,
                    labels.join(", "),
                    issue.url,
                    badge_lines,
                    body
                );

                if let Some(comments) = &issue.comments {
                    if !comments.is_empty() {
                        details_text.push_str("\n--- Comments ---\n");
                        for comment in comments {
                            details_text.push_str(&format!(
                                "\n[{}] {}:\n{}\n",
                                comment.created_at, comment.author.login, comment.body
                            ));
                        }
                    }
                }

                let details = Paragraph::new(details_text)
                    .block(
                        Block::default()
                            .title("Details (j/k to scroll)")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false })
                    .scroll((app.issue_scroll, 0));
                f.render_widget(details, details_chunk);

                let actions: [(&str, &str, &str); 5] = [
                    ("Skip", "Move to next issue without changes", "n"),
                    ("Triage", "Add comment and/or label, then next", "t"),
                    ("Agent", "Launch AI agent to investigate/fix", "a"),
                    ("DeDupe", "Check for duplicate issues", "d"),
                    ("Slack", "Post issue to Slack channel", "s"),
                ];
                let total_actions = actions.len();
                let list_height = actions_chunk.height.saturating_sub(2);
                let list_height_usize = list_height as usize;

                if app.selected_action < app.action_scroll {
                    app.action_scroll = app.selected_action;
                } else if app.selected_action >= app.action_scroll + list_height_usize {
                    app.action_scroll = app.selected_action.saturating_sub(list_height_usize - 1);
                }

                let visible_start = app.action_scroll;
                let visible_end = (visible_start + list_height_usize).min(total_actions);

                let action_items: Vec<ListItem> = actions
                    .iter()
                    .enumerate()
                    .skip(visible_start)
                    .take(visible_end - visible_start)
                    .map(|(i, (name, desc, hotkey))| {
                        let name_style = if i == app.selected_action {
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        let desc_style = Style::default().fg(app.palette.secondary);
                        let hotkey_style = Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD);
                        ListItem::new(Line::from(vec![
                            Span::raw(if i == app.selected_action { "> " } else { "  " }),
                            Span::styled(format!("[{}] ", hotkey), hotkey_style),
                            Span::styled(*name, name_style),
                            Span::styled(format!(" - {}", desc), desc_style),
                        ]))
                    })
                    .collect();

                let has_more_above = visible_start > 0;
                let has_more_below = visible_end < total_actions;
                let scroll_indicator = if has_more_above && has_more_below {
                    format!(" (↑{}↓{})", visible_start, total_actions - visible_end)
                } else if has_more_above {
                    format!(" (↑{})", visible_start)
                } else if has_more_below {
                    format!(" (↓{})", total_actions - visible_end)
                } else {
                    String::new()
                };
                let history_info = if !app.issue_history.is_empty() {
                    format!(" | 'b' back ({})", app.issue_history.len())
                } else {
                    String::new()
                };
                let title_text = format!("Actions{} ({}'q' quit)", scroll_indicator, history_info);

                let actions_list = List::new(action_items)
                    .block(Block::default().title(title_text).borders(Borders::ALL));
                f.render_widget(actions_list, actions_chunk);
            } else {
                let loading = Paragraph::new("Loading issue...")
                    .block(Block::default().borders(Borders::ALL));
                f.render_widget(loading, main_area);
            }
        }
        AppState::PowerTriageConfig => {
            draw_power_triage_config(app, f);
        }
        AppState::SelectLabelOnNext => {
            if let Some(issue) = &app.current_issue {
                let current_labels: Vec<&str> =
                    issue.labels.iter().map(|l| l.name.as_str()).collect();
                let labels_display = if current_labels.is_empty() {
                    "(none)".to_string()
                } else {
                    current_labels.join(", ")
                };

                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(3),
                        Constraint::Length(7),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Apply label to Issue #{} before moving on?", issue.number),
                    app,
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let current_labels_widget = Paragraph::new(labels_display)
                    .block(
                        Block::default()
                            .title("Current Labels")
                            .borders(Borders::ALL),
                    )
                    .style(Style::default().fg(Color::Cyan));
                f.render_widget(current_labels_widget, chunks[1]);

                let label_options = [
                    "Skip (no label)",
                    "Waiting for User (pf:waiting-user)",
                    "Waiting for Warper (pf:waiting-warper)",
                    "Triaged (pf:triaged)",
                ];
                let label_items: Vec<ListItem> = label_options
                    .iter()
                    .enumerate()
                    .map(|(i, opt)| {
                        let style = if i == app.selected_next_label {
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        ListItem::new(Line::from(vec![
                            Span::raw(if i == app.selected_next_label {
                                "> "
                            } else {
                                "  "
                            }),
                            Span::styled(*opt, style),
                        ]))
                    })
                    .collect();
                let label_list = List::new(label_items)
                    .block(Block::default().title("Select Label").borders(Borders::ALL));
                f.render_widget(label_list, chunks[2]);

                let help = Paragraph::new("↑/↓ navigate | Enter = apply & continue | Esc = cancel")
                    .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[3]);
            }
        }
        AppState::TriageComment => {
            if let Some(issue) = &app.current_issue {
                let has_suggestions = !app.triage_mention_suggestions.is_empty();
                let suggestion_height = if has_suggestions {
                    (app.triage_mention_suggestions.len() + 2) as u16
                } else {
                    0
                };

                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Min(5),
                        Constraint::Length(suggestion_height),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Triage Issue #{} - Add Comment (optional)", issue.number),
                    app,
                    Style::default().fg(Color::Cyan),
                );
                f.render_widget(title, chunks[0]);

                let input = Paragraph::new(app.triage_comment_buffer.as_str())
                    .block(
                        Block::default()
                            .title("Comment (Enter to continue, leave empty to skip)")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false });
                f.render_widget(input, chunks[1]);

                let inner = chunks[1].inner(ratatui::layout::Margin {
                    horizontal: 1,
                    vertical: 1,
                });
                let (cx, cy) = compute_wrapped_cursor_position(
                    &app.triage_comment_buffer,
                    app.triage_comment_cursor,
                    inner.width,
                );
                f.set_cursor_position((inner.x + cx, inner.y + cy));

                if has_suggestions {
                    let suggestion_items: Vec<ListItem> = app
                        .triage_mention_suggestions
                        .iter()
                        .enumerate()
                        .map(|(i, (username, name))| {
                            let style = if i == app.selected_triage_mention {
                                Style::default()
                                    .fg(Color::Green)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default()
                            };
                            let marker = if i == app.selected_triage_mention {
                                "> "
                            } else {
                                "  "
                            };
                            ListItem::new(Line::from(vec![
                                Span::raw(marker),
                                Span::styled(format!("@{}", username), style),
                                Span::styled(
                                    format!(" ({})", name),
                                    Style::default().fg(app.palette.secondary),
                                ),
                            ]))
                        })
                        .collect();

                    let suggestions_list = List::new(suggestion_items).block(
                        Block::default()
                            .title("↑/↓ select | Tab complete")
                            .borders(Borders::ALL),
                    );
                    f.render_widget(suggestions_list, chunks[2]);
                }

                let help_idx = if has_suggestions { 3 } else { 2 };
                let help =
                    Paragraph::new("Type @ to mention | Enter = choose label | Esc = cancel")
                        .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[help_idx]);
            }
        }
        AppState::TriageLabel => {
            if let Some(issue) = &app.current_issue {
                let comment_preview = if app.triage_comment_buffer.trim().is_empty() {
                    "(no comment)".to_string()
                } else {
                    app.triage_comment_buffer.clone()
                };

                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(4),
                        Constraint::Length(8),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Triage Issue #{} - Choose Label", issue.number),
                    app,
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let info = Paragraph::new(format!("Comment: {}", comment_preview))
                    .block(Block::default().title("Your Comment").borders(Borders::ALL))
                    .wrap(Wrap { trim: false });
                f.render_widget(info, chunks[1]);

                let label_options = [
                    "Waiting for User (pf:waiting-user)",
                    "Waiting for Warper (pf:waiting-warper)",
                    "Triaged (pf:triaged)",
                    "Skip (no label, move to next)",
                ];
                let label_items: Vec<ListItem> = label_options
                    .iter()
                    .enumerate()
                    .map(|(i, opt)| {
                        let style = if i == app.selected_triage_label {
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        ListItem::new(Line::from(vec![
                            Span::raw(if i == app.selected_triage_label {
                                "> "
                            } else {
                                "  "
                            }),
                            Span::styled(*opt, style),
                        ]))
                    })
                    .collect();
                let label_list = List::new(label_items)
                    .block(Block::default().title("Select Label").borders(Borders::ALL));
                f.render_widget(label_list, chunks[2]);

                let help = Paragraph::new("↑/↓ navigate | Enter = apply | Esc = back to comment")
                    .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[3]);
            }
        }
        AppState::OfferPostActionComment => {
            if let Some(issue) = &app.current_issue {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(5),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Add comment to Issue #{}?", issue.number),
                    app,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let options = ["No comment (continue)", "Add comment"];
                let option_items: Vec<ListItem> = options
                    .iter()
                    .enumerate()
                    .map(|(i, opt)| {
                        let style = if i == app.selected_post_action_option {
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        ListItem::new(Line::from(vec![
                            Span::raw(if i == app.selected_post_action_option {
                                "> "
                            } else {
                                "  "
                            }),
                            Span::styled(*opt, style),
                        ]))
                    })
                    .collect();
                let options_list = List::new(option_items).block(
                    Block::default()
                        .title("Select Option")
                        .borders(Borders::ALL),
                );
                f.render_widget(options_list, chunks[1]);

                let help = Paragraph::new("↑/↓ navigate | Enter = select | Esc = cancel")
                    .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[2]);
            }
        }
        AppState::PostActionComment => {
            if let Some(issue) = &app.current_issue {
                let has_suggestions = !app.post_action_mention_suggestions.is_empty();
                let suggestion_height = if has_suggestions {
                    (app.post_action_mention_suggestions.len() + 2) as u16
                } else {
                    0
                };

                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Min(5),
                        Constraint::Length(suggestion_height),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Add Comment to Issue #{} (optional)", issue.number),
                    app,
                    Style::default().fg(Color::Cyan),
                );
                f.render_widget(title, chunks[0]);

                let input = Paragraph::new(app.post_action_comment_buffer.as_str())
                    .block(
                        Block::default()
                            .title("Comment (Enter to continue, Esc to skip)")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false });
                f.render_widget(input, chunks[1]);

                let inner = chunks[1].inner(ratatui::layout::Margin {
                    horizontal: 1,
                    vertical: 1,
                });
                let (cx, cy) = compute_wrapped_cursor_position(
                    &app.post_action_comment_buffer,
                    app.post_action_comment_cursor,
                    inner.width,
                );
                f.set_cursor_position((inner.x + cx, inner.y + cy));

                if has_suggestions {
                    let suggestion_items: Vec<ListItem> = app
                        .post_action_mention_suggestions
                        .iter()
                        .enumerate()
                        .map(|(i, (username, name))| {
                            let style = if i == app.selected_post_action_mention {
                                Style::default()
                                    .fg(Color::Green)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default()
                            };
                            let marker = if i == app.selected_post_action_mention {
                                "> "
                            } else {
                                "  "
                            };
                            ListItem::new(Line::from(vec![
                                Span::raw(marker),
                                Span::styled(format!("@{}", username), style),
                                Span::styled(
                                    format!(" ({})", name),
                                    Style::default().fg(app.palette.secondary),
                                ),
                            ]))
                        })
                        .collect();

                    let suggestions_list = List::new(suggestion_items).block(
                        Block::default()
                            .title("↑/↓ select | Tab complete")
                            .borders(Borders::ALL),
                    );
                    f.render_widget(suggestions_list, chunks[2]);
                }

                let help_idx = if has_suggestions { 3 } else { 2 };
                let help = Paragraph::new(
                    "Type @ to mention team members | Enter = add comment & continue | Esc = skip",
                )
                .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[help_idx]);
            }
        }
        AppState::AgentModeSelect => {
            if let Some(issue) = &app.current_issue {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(6),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Select Agent Type for Issue #{}", issue.number),
                    app,
                    Style::default()
                        .fg(Color::Blue)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let mode_options = [
                    "Remote Fix - Run via Warp API (cloud agent, tracked)",
                    "Local Fix - Run via oz CLI (local machine)",
                    "Dedupe - Search for duplicate issues",
                ];
                let mode_items: Vec<ListItem> = mode_options
                    .iter()
                    .enumerate()
                    .map(|(i, opt)| {
                        let style = if i == app.selected_agent_mode {
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        ListItem::new(Line::from(vec![
                            Span::raw(if i == app.selected_agent_mode {
                                "> "
                            } else {
                                "  "
                            }),
                            Span::styled(*opt, style),
                        ]))
                    })
                    .collect();
                let mode_list = List::new(mode_items)
                    .block(Block::default().title("Select Mode").borders(Borders::ALL));
                f.render_widget(mode_list, chunks[1]);

                let help = Paragraph::new("↑/↓ navigate | Enter select | Esc cancel")
                    .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[2]);
            }
        }
        AppState::AgentPromptInput => {
            if let Some(issue) = &app.current_issue {
                let show_toggle = app.agent_mode == AgentMode::Remote;
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints(if show_toggle {
                        vec![
                            Constraint::Length(3),
                            Constraint::Length(5),
                            Constraint::Length(3),
                            Constraint::Min(5),
                            Constraint::Length(3),
                        ]
                    } else {
                        vec![
                            Constraint::Length(3),
                            Constraint::Length(5),
                            Constraint::Min(5),
                            Constraint::Length(3),
                        ]
                    })
                    .split(f.area());

                let mode_str = match app.agent_mode {
                    AgentMode::Remote => "Remote",
                    AgentMode::Local => "Local",
                };
                let title = title_with_breadcrumb(
                    format!("Launch {} Agent to Fix Issue #{}", mode_str, issue.number),
                    app,
                    Style::default()
                        .fg(Color::Blue)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let api_info = match app.agent_mode {
                    AgentMode::Remote => {
                        if app.agent_client.is_some() {
                            "API: PowerFixer Server".to_string()
                        } else {
                            "⚠ No agent client! Server may not be configured.".to_string()
                        }
                    }
                    AgentMode::Local => {
                        format!("CLI: {} agent run", config::local_agent_bin())
                    }
                };
                let info = Paragraph::new(format!("Issue: {}\n{}", issue.url, api_info))
                    .block(Block::default().title("Info").borders(Borders::ALL));
                f.render_widget(info, chunks[1]);

                let (input_chunk, help_chunk) = if show_toggle {
                    let toggle_icon = if app.agent_post_comment {
                        "[✓]"
                    } else {
                        "[ ]"
                    };
                    let toggle_style = if app.agent_post_comment {
                        Style::default().fg(Color::Green)
                    } else {
                        Style::default().fg(app.palette.secondary)
                    };
                    let toggle_text = Line::from(vec![
                        Span::styled(toggle_icon, toggle_style),
                        Span::raw(" Post 'starting work' comment to GitHub  "),
                        Span::styled(
                            "(Tab to toggle)",
                            Style::default().fg(app.palette.secondary),
                        ),
                    ]);
                    let toggle =
                        Paragraph::new(toggle_text).block(Block::default().borders(Borders::ALL));
                    f.render_widget(toggle, chunks[2]);
                    (chunks[3], chunks[4])
                } else {
                    (chunks[2], chunks[3])
                };

                let input = Paragraph::new(app.agent_prompt_buffer.as_str())
                    .block(
                        Block::default()
                            .title("Additional Instructions (optional)")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false });
                f.render_widget(input, input_chunk);

                let inner = input_chunk.inner(ratatui::layout::Margin {
                    horizontal: 1,
                    vertical: 1,
                });
                let (cx, cy) = compute_wrapped_cursor_position(
                    &app.agent_prompt_buffer,
                    app.agent_prompt_cursor,
                    inner.width,
                );
                f.set_cursor_position((inner.x + cx, inner.y + cy));

                let help_text = if show_toggle {
                    "Enter launch | Tab toggle comment | Esc back"
                } else {
                    "Enter launch | Esc back"
                };
                let help = Paragraph::new(help_text).block(Block::default().borders(Borders::ALL));
                f.render_widget(help, help_chunk);
            }
        }
        AppState::DedupePromptInput => {
            if let Some(issue) = &app.current_issue {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(5),
                        Constraint::Min(5),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Re-run Dedupe Agent for Issue #{}", issue.number),
                    app,
                    Style::default()
                        .fg(Color::Blue)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let info = Paragraph::new(format!("Issue: {}\nTitle: {}", issue.url, issue.title))
                    .block(Block::default().title("Info").borders(Borders::ALL));
                f.render_widget(info, chunks[1]);

                let input = Paragraph::new(app.dedupe_prompt_buffer.as_str())
                    .block(
                        Block::default()
                            .title("Additional Instructions (optional)")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false });
                f.render_widget(input, chunks[2]);

                let inner = chunks[2].inner(ratatui::layout::Margin {
                    horizontal: 1,
                    vertical: 1,
                });
                let (cx, cy) = compute_wrapped_cursor_position(
                    &app.dedupe_prompt_buffer,
                    app.dedupe_prompt_cursor,
                    inner.width,
                );
                f.set_cursor_position((inner.x + cx, inner.y + cy));

                let help = Paragraph::new("Enter launch | Esc back")
                    .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[3]);
            }
        }
        AppState::AgentLaunched => {
            let is_dedupe = app.launched_agent_type.as_deref() == Some("dedupe");
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(6),
                    Constraint::Min(5),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let state_str = app.launched_task_state.as_deref().unwrap_or("UNKNOWN");
            let state_color = match state_str {
                "QUEUED" => Color::Yellow,
                "INPROGRESS" | "IN_PROGRESS" => Color::Blue,
                "SUCCEEDED" | "SUCCESS" => Color::Green,
                "FAILED" | "FAILURE" => Color::Red,
                _ => app.palette.secondary,
            };
            let agent_type = if is_dedupe { "DeDupe" } else { "Fix" };
            let title = title_with_breadcrumb(
                format!("🔍 {} Agent [{}]", agent_type, state_str),
                app,
                Style::default()
                    .fg(state_color)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let task_id_str = app.launched_task_id.as_deref().unwrap_or("unknown");
            let issue_str = if let Some(issue) = &app.current_issue {
                format!("Issue: #{} - {}\n", issue.number, issue.url)
            } else {
                String::new()
            };

            let session_info = match &app.last_session_url {
                Some(url) => format!("{}Task ID: {}\nSession: {}", issue_str, task_id_str, url),
                None => format!(
                    "{}Task ID: {}\nSession: (polling...)",
                    issue_str, task_id_str
                ),
            };
            let session = Paragraph::new(session_info)
                .block(
                    Block::default()
                        .title("Status ('t' copy task ID | 'c' copy session link)")
                        .borders(Borders::ALL),
                )
                .style(Style::default().fg(Color::Cyan));
            f.render_widget(session, chunks[1]);

            if is_dedupe {
                let issue_title = app
                    .current_issue
                    .as_ref()
                    .map(|i| format!("Analyzing issue #{}: {}", i.number, i.title))
                    .unwrap_or_default();
                let task_info = format!(
                    "{}\n\nThe agent is searching for duplicates using gh CLI...\n\nResults will appear automatically when ready.",
                    issue_title
                );
                let task = Paragraph::new(task_info)
                    .block(Block::default().title("DeDupe Task").borders(Borders::ALL))
                    .wrap(Wrap { trim: false });
                f.render_widget(task, chunks[2]);
            } else {
                let prompt = Paragraph::new(app.last_agent_prompt.as_str())
                    .block(
                        Block::default()
                            .title("Prompt Sent to Agent (↑/↓ to scroll)")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false })
                    .scroll((app.prompt_scroll, 0));
                f.render_widget(prompt, chunks[2]);
            }

            let help_text = if is_dedupe {
                "'a' agents | 'r' refresh | Esc cancel"
            } else {
                "↑/↓ scroll | Enter continue | 'a' agents | 'r' refresh"
            };
            let help = Paragraph::new(help_text).block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[3]);
        }
        AppState::PowerTriageRunning => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(5),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let title = title_with_breadcrumb(
                "Power Triage Running".to_string(),
                app,
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let info = Paragraph::new(format!(
                "Agents: {} launched, {} completed\nCandidates found: {}",
                app.triage_agents_launched,
                app.triage_agents_completed,
                app.triage_candidates_found
            ))
            .block(Block::default().title("Progress").borders(Borders::ALL));
            f.render_widget(info, chunks[1]);

            let help = Paragraph::new("Esc to return; triage continues in background")
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[2]);
        }
        AppState::TriageRunsList => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let title = title_with_breadcrumb(
                "📋 Past Triage Runs".to_string(),
                app,
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            if app.triage_runs.is_empty() {
                let empty = Paragraph::new("No past triage runs")
                    .block(Block::default().title("Runs").borders(Borders::ALL))
                    .style(Style::default().fg(app.palette.secondary));
                f.render_widget(empty, chunks[1]);
            } else {
                let run_items: Vec<ListItem> = app
                    .triage_runs
                    .iter()
                    .enumerate()
                    .map(|(i, run)| {
                        let style = if i == app.triage_runs_scroll {
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(app.palette.primary)
                        };
                        let marker = if i == app.triage_runs_scroll {
                            "▸ "
                        } else {
                            "  "
                        };
                        ListItem::new(Line::from(vec![
                            Span::raw(marker),
                            Span::styled(
                                format!(
                                    "{}  #{}-#{}  ({} issues, {} agents)",
                                    run.date,
                                    run.min_external_id,
                                    run.max_external_id,
                                    run.count,
                                    run.agent_count
                                ),
                                style,
                            ),
                        ]))
                    })
                    .collect();

                let runs_list = List::new(run_items)
                    .block(Block::default().title("Runs").borders(Borders::ALL));
                f.render_widget(runs_list, chunks[1]);
            }

            let help_lines = vec![
                Line::from("↑↓ navigate"),
                Line::from("Enter: view details"),
                Line::from("d: delete run"),
                Line::from("Esc: back"),
            ];
            let help = Paragraph::new(help_lines).block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[2]);
        }
        AppState::TriageRunDetail => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(f.area());

            if let Some(run_idx) = app.selected_triage_run {
                if let Some(run) = app.triage_runs.get(run_idx) {
                    let title = title_with_breadcrumb(
                        format!("📋 Triage Run: {}", run.date),
                        app,
                        Style::default()
                            .fg(Color::Magenta)
                            .add_modifier(Modifier::BOLD),
                    );
                    f.render_widget(title, chunks[0]);

                    let issues_per_agent = if run.agent_count > 0 {
                        run.count / run.agent_count
                    } else {
                        run.count
                    };

                    let details = format!(
                        "Date:              {}\n\n\
                         Issues Triaged:    {}\n\
                         Agents Used:       {}\n\
                         Issues per Agent:  {}\n\n\
                         Issue Range:       #{} - #{}\n\n\
                         ✓ Candidates:      {}\n\
                         ✗ Rejected:        {}",
                        run.date,
                        run.count,
                        run.agent_count,
                        issues_per_agent,
                        run.min_external_id,
                        run.max_external_id,
                        run.candidates_count,
                        run.rejected_count
                    );

                    let info = Paragraph::new(details)
                        .block(Block::default().title("Run Details").borders(Borders::ALL))
                        .style(Style::default().fg(app.palette.primary));
                    f.render_widget(info, chunks[1]);
                } else {
                    let info = Paragraph::new("Run not found")
                        .block(Block::default().borders(Borders::ALL));
                    f.render_widget(info, chunks[1]);
                }
            } else {
                let info =
                    Paragraph::new("No run selected").block(Block::default().borders(Borders::ALL));
                f.render_widget(info, chunks[1]);
            }

            let help = Paragraph::new("'r' view candidates | 'd' delete run | Esc back")
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[2]);
        }
        AppState::TriageActiveRuns => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(5),
                ])
                .split(f.area());

            let title = title_with_breadcrumb(
                "⏳ Active Triage Runs".to_string(),
                app,
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let running_jobs: Vec<_> = app
                .cached_agents
                .iter()
                .filter(|a| {
                    a.is_triage()
                        && matches!(
                            a.task_state.as_str(),
                            "QUEUED" | "INPROGRESS" | "IN_PROGRESS"
                        )
                })
                .collect();

            if running_jobs.is_empty() {
                let empty = Paragraph::new("No active triage runs")
                    .block(Block::default().title("Running").borders(Borders::ALL))
                    .style(Style::default().fg(app.palette.secondary));
                f.render_widget(empty, chunks[1]);
            } else {
                let run_items: Vec<ListItem> = running_jobs
                    .iter()
                    .enumerate()
                    .map(|(i, job)| {
                        let issue_nums = job.external_ids.as_ref();
                        let issue_range = if let Some(nums) = issue_nums {
                            if let (Some(first), Some(last)) = (nums.first(), nums.last()) {
                                format!("#{}-#{}", first, last)
                            } else {
                                "(no issues)".to_string()
                            }
                        } else {
                            "(no issues)".to_string()
                        };
                        let status = match job.task_state.as_str() {
                            "QUEUED" => "QUEUED",
                            "INPROGRESS" | "IN_PROGRESS" => "RUNNING",
                            _ => "UNKNOWN",
                        };
                        let status_color = match job.task_state.as_str() {
                            "QUEUED" => Color::Yellow,
                            "INPROGRESS" | "IN_PROGRESS" => Color::Blue,
                            _ => app.palette.secondary,
                        };
                        let style = if i == app.active_runs_scroll {
                            Style::default()
                                .fg(status_color)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(status_color)
                        };
                        let marker = if i == app.active_runs_scroll {
                            "▸ "
                        } else {
                            "  "
                        };
                        let issue_count = issue_nums.map(|n| n.len()).unwrap_or(0);
                        ListItem::new(Line::from(vec![
                            Span::raw(marker),
                            Span::styled(
                                format!(
                                    "[triage] {} [{}] {} issues",
                                    issue_range, status, issue_count
                                ),
                                style,
                            ),
                        ]))
                    })
                    .collect();

                let runs_list = List::new(run_items)
                    .block(Block::default().title("Running").borders(Borders::ALL));
                f.render_widget(runs_list, chunks[1]);
            }

            let help_lines = vec![
                Line::from("↑↓ navigate | Enter: view in inbox"),
                Line::from("o: open session | Esc: back"),
            ];
            let help = Paragraph::new(help_lines).block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[2]);
        }
        AppState::ShowStatus => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(5), Constraint::Min(0)])
                .split(f.area());

            let status = Paragraph::new(app.status_message.as_str())
                .block(Block::default().title("Status").borders(Borders::ALL))
                .style(Style::default().fg(Color::Green));
            f.render_widget(status, chunks[0]);

            let help = Paragraph::new("Press any key to continue...")
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[1]);
        }
        AppState::OfferSlack => {
            if let Some(issue) = &app.current_issue {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Min(10),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Send Issue #{} to Slack?", issue.number),
                    app,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let channels = SlackChannel::all();
                let total_options = channels.len() + 1;
                let list_height = chunks[1].height.saturating_sub(2);
                let list_height_usize = list_height as usize;

                if app.selected_slack_channel < app.slack_channel_scroll {
                    app.slack_channel_scroll = app.selected_slack_channel;
                } else if app.selected_slack_channel >= app.slack_channel_scroll + list_height_usize
                {
                    app.slack_channel_scroll = app
                        .selected_slack_channel
                        .saturating_sub(list_height_usize - 1);
                }

                let visible_start = app.slack_channel_scroll;
                let visible_end = (visible_start + list_height_usize).min(total_options);

                let mut options: Vec<(&str, Style)> = vec![("Don't send (skip)", Style::default())];
                for channel in channels {
                    options.push((channel.display_name(), Style::default()));
                }

                let option_items: Vec<ListItem> = options
                    .iter()
                    .enumerate()
                    .skip(visible_start)
                    .take(visible_end - visible_start)
                    .map(|(i, (name, _))| {
                        let style = if i == app.selected_slack_channel {
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD)
                        } else if i == 0 {
                            Style::default().fg(app.palette.secondary)
                        } else {
                            Style::default()
                        };
                        let marker = if i == app.selected_slack_channel {
                            "> "
                        } else {
                            "  "
                        };
                        ListItem::new(Line::from(vec![
                            Span::raw(marker),
                            Span::styled(*name, style),
                        ]))
                    })
                    .collect();

                let has_more_above = visible_start > 0;
                let has_more_below = visible_end < total_options;
                let title_text = if has_more_above && has_more_below {
                    format!(
                        "Select Option (↑{}↓{})",
                        visible_start,
                        total_options - visible_end
                    )
                } else if has_more_above {
                    format!("Select Option (↑{})", visible_start)
                } else if has_more_below {
                    format!("Select Option (↓{})", total_options - visible_end)
                } else {
                    "Select Option".to_string()
                };

                let options_list = List::new(option_items)
                    .block(Block::default().title(title_text).borders(Borders::ALL));
                f.render_widget(options_list, chunks[1]);

                let help = Paragraph::new("↑/↓ navigate | Enter select | Esc skip")
                    .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[2]);
            }
        }
        AppState::Loading => {
            draw_loading(app, f);
        }
        AppState::SelectFilter => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(8),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let title = title_with_breadcrumb(
                "Select Issue Filter".to_string(),
                app,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let filters = IssueFilter::all();
            let filter_items: Vec<ListItem> = filters
                .iter()
                .enumerate()
                .map(|(i, filter)| {
                    let is_current = *filter == app.issue_filter;
                    let marker = if is_current { " (current)" } else { "" };
                    let style = if i == app.selected_filter {
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD)
                    } else if is_current {
                        Style::default().fg(Color::Yellow)
                    } else {
                        Style::default()
                    };
                    ListItem::new(Line::from(vec![
                        Span::raw(if i == app.selected_filter { "> " } else { "  " }),
                        Span::styled(format!("{}{}", filter.display_name(), marker), style),
                    ]))
                })
                .collect();

            let filter_list = List::new(filter_items)
                .block(Block::default().title("Filters").borders(Borders::ALL));
            f.render_widget(filter_list, chunks[1]);

            let help = Paragraph::new("↑/↓ navigate | Enter select | Esc cancel")
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[2]);
        }
        AppState::ViewAgentIssues => {
            app.build_inbox_items();

            let main_area = draw_connectivity_banner(app, f, f.area());

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(6),
                ])
                .split(main_area);

            let archived_indicator = if app.inbox_show_archived {
                "▼"
            } else {
                "▶"
            };
            let archived_count = app.inbox_states.values().filter(|&&v| v).count();
            let title = title_with_breadcrumb(
                format!(
                    "Agent Inbox | Tab: Archived ({}) {}",
                    archived_count, archived_indicator
                ),
                app,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let filter_items: Vec<Span> = AgentInboxFilter::all()
                .iter()
                .map(|filter| {
                    let style = if *filter == app.agent_inbox_filter {
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                    } else {
                        Style::default().fg(app.palette.secondary)
                    };
                    Span::styled(format!(" {} ", filter.label()), style)
                })
                .collect();
            let filter_line = Line::from(filter_items);
            let filter_bar = Paragraph::new(filter_line).block(
                Block::default()
                    .title("f to cycle filter")
                    .borders(Borders::ALL),
            );
            f.render_widget(filter_bar, chunks[1]);

            let list_height = chunks[2].height.saturating_sub(2) as usize;

            let item_heights: Vec<usize> = app
                .inbox_items
                .iter()
                .map(|(_, item)| match item {
                    InboxItem::Agent(agent_id) => {
                        if let Some(agent) = app.get_agent_by_id(*agent_id) {
                            let mut height = 1;
                            if agent.session_url.is_some()
                                && (agent.is_fix() || agent.is_dedupe() || agent.is_triage())
                            {
                                height += 1;
                            }
                            if agent.pr_url.is_some() {
                                height += 1;
                            }
                            if agent.branch_name.is_some() {
                                height += 1;
                            }
                            height
                        } else {
                            1
                        }
                    }
                    InboxItem::SectionHeader(_) => 1,
                })
                .collect();

            let cumulative_heights: Vec<usize> = item_heights
                .iter()
                .scan(0, |acc, &h| {
                    *acc += h;
                    Some(*acc)
                })
                .collect();

            let selected_start = if app.inbox_scroll == 0 {
                0
            } else {
                cumulative_heights
                    .get(app.inbox_scroll - 1)
                    .copied()
                    .unwrap_or(0)
            };
            let selected_end = cumulative_heights
                .get(app.inbox_scroll)
                .copied()
                .unwrap_or(selected_start + 1);

            if selected_start < app.inbox_view_offset {
                app.inbox_view_offset = selected_start;
            } else if selected_end > app.inbox_view_offset + list_height {
                app.inbox_view_offset = selected_end.saturating_sub(list_height);
            }

            let mut current_line = 0;
            let mut visible_start_idx = 0;
            for (i, &h) in item_heights.iter().enumerate() {
                if current_line + h > app.inbox_view_offset {
                    visible_start_idx = i;
                    break;
                }
                current_line += h;
            }

            let mut list_items: Vec<ListItem> = Vec::new();
            let mut rendered_lines = 0usize;

            for (idx, (_section, item)) in
                app.inbox_items.iter().enumerate().skip(visible_start_idx)
            {
                if rendered_lines >= list_height {
                    break;
                }
                let is_selected = idx == app.inbox_scroll;
                match item {
                    InboxItem::SectionHeader(sec) => {
                        let header_style = match sec {
                            InboxSection::Running => Style::default()
                                .fg(Color::Blue)
                                .add_modifier(Modifier::BOLD),
                            InboxSection::Done => Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD),
                            InboxSection::Archived => Style::default()
                                .fg(app.palette.secondary)
                                .add_modifier(Modifier::BOLD),
                        };
                        list_items.push(ListItem::new(Line::from(Span::styled(
                            sec.header(),
                            header_style,
                        ))));
                        rendered_lines += 1;
                    }
                    InboxItem::Agent(agent_id) => {
                        if let Some(agent) = app.get_agent_by_id(*agent_id) {
                            let task_state = agent.task_state.as_str();
                            let status_color = match task_state {
                                "QUEUED" => Color::Yellow,
                                "INPROGRESS" | "IN_PROGRESS" => Color::Blue,
                                "SUCCEEDED" | "SUCCESS" => Color::Green,
                                "FAILED" | "FAILURE" => Color::Red,
                                _ => app.palette.secondary,
                            };
                            let marker = if is_selected { "> " } else { "  " };

                            if agent.is_triage() {
                                let issue_nums = agent.external_ids.as_ref();
                                let is_done = matches!(
                                    task_state,
                                    "SUCCEEDED" | "SUCCESS" | "FAILED" | "FAILURE"
                                );
                                let candidates_count = agent
                                    .triage_results
                                    .as_ref()
                                    .map(|r| {
                                        r.iter()
                                            .filter(|t| t.result == TriageResultType::Candidate)
                                            .count()
                                    })
                                    .unwrap_or(0);
                                let has_candidates = candidates_count > 0;
                                let display_color = if is_done && has_candidates {
                                    Color::Green
                                } else if is_done {
                                    app.palette.secondary
                                } else {
                                    status_color
                                };
                                let status_str = match task_state {
                                    "QUEUED" => "QUEUED",
                                    "INPROGRESS" | "IN_PROGRESS" => "INPROGRESS",
                                    "SUCCEEDED" | "SUCCESS" => "DONE",
                                    "FAILED" | "FAILURE" => "FAILED",
                                    _ => "UNKNOWN",
                                };
                                let issue_range = if let Some(nums) = issue_nums {
                                    if let (Some(first), Some(last)) = (nums.first(), nums.last()) {
                                        format!("#{}-#{}", first, last)
                                    } else {
                                        "(no issues)".to_string()
                                    }
                                } else {
                                    "(no issues)".to_string()
                                };
                                let candidate_text = if is_done {
                                    if has_candidates {
                                        format!(
                                            "Found {} agent candidate{}",
                                            candidates_count,
                                            if candidates_count == 1 { "" } else { "s" }
                                        )
                                    } else {
                                        "No candidates found".to_string()
                                    }
                                } else {
                                    format!("{} issues", issue_nums.map(|n| n.len()).unwrap_or(0))
                                };
                                let main_line = format!(
                                    "{}[power-triage] {} [{}] {}",
                                    marker, issue_range, status_str, candidate_text
                                );
                                let main_style = if is_selected {
                                    Style::default()
                                        .fg(display_color)
                                        .add_modifier(Modifier::BOLD)
                                } else {
                                    Style::default().fg(display_color)
                                };
                                let mut lines =
                                    vec![Line::from(Span::styled(main_line, main_style))];
                                if let Some(url) = agent.session_url.as_deref() {
                                    let sub_line = format!("       🔗 {}", url);
                                    let sub_style = if is_selected {
                                        Style::default()
                                            .fg(Color::Cyan)
                                            .add_modifier(Modifier::BOLD)
                                    } else {
                                        Style::default().fg(Color::Cyan)
                                    };
                                    lines.push(Line::from(Span::styled(sub_line, sub_style)));
                                }
                                if let Some(pr) = agent.pr_url.as_deref() {
                                    let pr_line = format!("       📝 PR: {}", pr);
                                    let pr_style = if is_selected {
                                        Style::default()
                                            .fg(Color::Green)
                                            .add_modifier(Modifier::BOLD)
                                    } else {
                                        Style::default().fg(Color::Green)
                                    };
                                    lines.push(Line::from(Span::styled(pr_line, pr_style)));
                                }
                                if let Some(branch) = agent.branch_name.as_deref() {
                                    let branch_line = format!("       🌿 Branch: {}", branch);
                                    let branch_style = if is_selected {
                                        Style::default()
                                            .fg(Color::Yellow)
                                            .add_modifier(Modifier::BOLD)
                                    } else {
                                        Style::default().fg(Color::Yellow)
                                    };
                                    lines.push(Line::from(Span::styled(branch_line, branch_style)));
                                }
                                let line_count = lines.len();
                                list_items.push(ListItem::new(lines));
                                rendered_lines += line_count;
                            } else {
                                let type_label = if agent.is_dedupe() {
                                    if agent.is_from_github_webhook() {
                                        "dedupe (via github)"
                                    } else {
                                        "dedupe"
                                    }
                                } else if agent.is_local() {
                                    "local-fix"
                                } else {
                                    "remote-fix"
                                };
                                let issue_num = agent.issue_number_u32().unwrap_or(0);
                                let issue_title =
                                    agent.trigger_issue_title.as_deref().unwrap_or("");
                                let status_str = task_state;
                                let reviewed_indicator = if agent.is_dedupe()
                                    && agent
                                        .dedupe_result
                                        .as_ref()
                                        .map(|dr| dr.is_addressed)
                                        .unwrap_or(false)
                                {
                                    " ✓"
                                } else {
                                    ""
                                };
                                let main_line = format!(
                                    "{}[{}] #{} [{}]{} {}",
                                    marker,
                                    type_label,
                                    issue_num,
                                    status_str,
                                    reviewed_indicator,
                                    issue_title
                                );
                                let main_style = if is_selected {
                                    Style::default()
                                        .fg(status_color)
                                        .add_modifier(Modifier::BOLD)
                                } else {
                                    Style::default().fg(status_color)
                                };
                                let mut lines =
                                    vec![Line::from(Span::styled(main_line, main_style))];
                                if let Some(url) = agent.session_url.as_deref() {
                                    let sub_line = format!("       🔗 {}", url);
                                    let sub_style = if is_selected {
                                        Style::default()
                                            .fg(Color::Cyan)
                                            .add_modifier(Modifier::BOLD)
                                    } else {
                                        Style::default().fg(Color::Cyan)
                                    };
                                    lines.push(Line::from(Span::styled(sub_line, sub_style)));
                                }
                                if let Some(pr) = agent.pr_url.as_deref() {
                                    let pr_line = format!("       📝 PR: {}", pr);
                                    let pr_style = if is_selected {
                                        Style::default()
                                            .fg(Color::Green)
                                            .add_modifier(Modifier::BOLD)
                                    } else {
                                        Style::default().fg(Color::Green)
                                    };
                                    lines.push(Line::from(Span::styled(pr_line, pr_style)));
                                }
                                if let Some(branch) = agent.branch_name.as_deref() {
                                    let branch_line = format!("       🌿 Branch: {}", branch);
                                    let branch_style = if is_selected {
                                        Style::default()
                                            .fg(Color::Yellow)
                                            .add_modifier(Modifier::BOLD)
                                    } else {
                                        Style::default().fg(Color::Yellow)
                                    };
                                    lines.push(Line::from(Span::styled(branch_line, branch_style)));
                                }
                                let line_count = lines.len();
                                list_items.push(ListItem::new(lines));
                                rendered_lines += line_count;
                            }
                        }
                    }
                }
            }

            if !app.initial_agent_sync_complete && !app.server_connected {
                let error_msg = app
                    .last_connection_error
                    .as_deref()
                    .unwrap_or("Unable to connect");
                let error = Paragraph::new(format!("Failed to load agents: {}", error_msg))
                    .block(Block::default().title("Inbox").borders(Borders::ALL))
                    .style(Style::default().fg(Color::Red));
                f.render_widget(error, chunks[2]);
            } else if !app.initial_agent_sync_complete {
                let loading = Paragraph::new("Loading agents from database...")
                    .block(Block::default().title("Inbox").borders(Borders::ALL))
                    .style(Style::default().fg(Color::Yellow));
                f.render_widget(loading, chunks[2]);
            } else if app.inbox_items.is_empty() {
                let empty = Paragraph::new("No agents found.")
                    .block(Block::default().title("Inbox").borders(Borders::ALL))
                    .style(Style::default().fg(app.palette.secondary));
                f.render_widget(empty, chunks[2]);
            } else {
                let list = List::new(list_items)
                    .block(Block::default().title("Inbox").borders(Borders::ALL));
                f.render_widget(list, chunks[2]);
            }

            let selected_item = app.inbox_items.get(app.inbox_scroll);
            let base_help_lines: Vec<Line> = match selected_item {
                Some((_, InboxItem::SectionHeader(_))) => {
                    vec![Line::from("↑↓ navigate | Tab: toggle Archived | Esc: back")]
                }
                Some((_, InboxItem::Agent(agent_id))) => {
                    if let Some(agent) = app.get_agent_by_id(*agent_id) {
                        if agent.is_triage() {
                            vec![
                                Line::from("↑↓ navigate | Enter: details | o: open session"),
                                Line::from("a: archive | x: clear | r: re-run | Esc: back"),
                            ]
                        } else if agent.is_dedupe() {
                            vec![
                                Line::from("↑↓ navigate | Enter: view | o: open session"),
                                Line::from(
                                    "a: archive | x: clear | r: re-run | d: review | Esc: back",
                                ),
                            ]
                        } else if agent.is_local() {
                            vec![
                                Line::from("↑↓ navigate | Enter: view | l: log"),
                                Line::from("a: archive | x: clear | r: re-run | Esc: back"),
                            ]
                        } else {
                            vec![
                                Line::from("↑↓ navigate | Enter: view | o: open session"),
                                Line::from("a: archive | x: clear | r: re-run | Esc: back"),
                            ]
                        }
                    } else {
                        vec![Line::from("↑↓ navigate | Esc: back")]
                    }
                }
                None => {
                    vec![Line::from("↑↓ navigate | Esc: back")]
                }
            };

            let error_expired = app
                .brief_error
                .as_ref()
                .is_none_or(|(_, t)| t.elapsed() > std::time::Duration::from_secs(3));
            if error_expired {
                app.brief_error = None;
            }

            let help_lines: Vec<Line> = if let Some(task) = &app.micro_task {
                let mut lines = vec![Line::from(Span::styled(
                    format!("⏳ {}", task),
                    Style::default().fg(Color::Yellow),
                ))];
                lines.extend(base_help_lines);
                lines
            } else if let Some((err, _)) = &app.brief_error {
                let mut lines = vec![Line::from(Span::styled(
                    format!("❌ {}", err),
                    Style::default().fg(Color::Red),
                ))];
                lines.extend(base_help_lines);
                lines
            } else {
                base_help_lines
            };

            let help = Paragraph::new(help_lines).block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[3]);
        }
        AppState::DedupeReview => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(4),
                    Constraint::Length(5),
                    Constraint::Min(8),
                    Constraint::Length(6),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let issue_num = app.current_issue.as_ref().map(|i| i.number).unwrap_or(0);
            let title = title_with_breadcrumb(
                format!("DeDupe Review - Issue #{}", issue_num),
                app,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let summary = app
                .dedupe_result
                .as_ref()
                .map(|r| r.analysis_summary.clone())
                .unwrap_or_else(|| "No analysis available".to_string());
            let summary_widget = Paragraph::new(summary)
                .block(
                    Block::default()
                        .title("Analysis Summary")
                        .borders(Borders::ALL),
                )
                .wrap(Wrap { trim: false });
            f.render_widget(summary_widget, chunks[1]);

            let canonical_issue = app
                .dedupe_result
                .as_ref()
                .and_then(|r| r.duplicates.get(app.dedupe_selected_canonical))
                .map(|d| format!("#{} - {}", d.external_id, d.reason))
                .unwrap_or_else(|| "None selected".to_string());
            let canonical_widget = Paragraph::new(canonical_issue)
                .block(
                    Block::default()
                        .title("✓ CANONICAL (will remain open)")
                        .borders(Borders::ALL),
                )
                .style(Style::default().fg(Color::Green));
            f.render_widget(canonical_widget, chunks[2]);

            let mut candidate_items: Vec<ListItem> = Vec::new();
            let available_width = chunks[3].width.saturating_sub(4) as usize;
            if let Some(result) = &app.dedupe_result {
                for (i, dup) in result.duplicates.iter().enumerate() {
                    if i == app.dedupe_selected_canonical {
                        continue;
                    }
                    let is_selected = i == app.dedupe_scroll;
                    let is_duplicate = app
                        .dedupe_selected_duplicates
                        .get(i)
                        .copied()
                        .unwrap_or(false);
                    let marker = if is_selected { "> " } else { "  " };
                    let checkbox = if is_duplicate { "[×] " } else { "[ ] " };
                    let conf_pct = (dup.confidence * 100.0) as u32;
                    let prefix = format!(
                        "{}{}#{} ({}% conf): ",
                        marker, checkbox, dup.external_id, conf_pct
                    );
                    let reason_max_len = available_width.saturating_sub(prefix.len());
                    let reason = if dup.reason.len() > reason_max_len && reason_max_len > 3 {
                        format!("{}...", &dup.reason[..reason_max_len - 3])
                    } else {
                        dup.reason.clone()
                    };
                    let line = format!("{}{}", prefix, reason);
                    let style = if is_selected {
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD)
                    } else if is_duplicate {
                        Style::default().fg(Color::Red)
                    } else {
                        Style::default().fg(app.palette.secondary)
                    };
                    candidate_items.push(ListItem::new(Span::styled(line, style)));
                }
            }

            let candidates_list = List::new(candidate_items).block(
                Block::default()
                    .title("Duplicates to Close (↑/↓ navigate, 'd' toggle, 'c' make canonical)")
                    .borders(Borders::ALL),
            );
            f.render_widget(candidates_list, chunks[3]);

            let selected_dups: Vec<String> = app
                .dedupe_result
                .as_ref()
                .map(|r| {
                    r.duplicates
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| {
                            *i != app.dedupe_selected_canonical
                                && app
                                    .dedupe_selected_duplicates
                                    .get(*i)
                                    .copied()
                                    .unwrap_or(false)
                        })
                        .map(|(_, d)| format!("#{}", d.external_id))
                        .collect()
                })
                .unwrap_or_default();
            let canonical_id = app
                .dedupe_result
                .as_ref()
                .and_then(|r| r.duplicates.get(app.dedupe_selected_canonical))
                .map(|d| d.external_id.clone())
                .unwrap_or_default();
            let action_text = if selected_dups.is_empty() {
                "No duplicates selected. Use 'd' to mark issues as duplicates.".to_string()
            } else {
                format!(
                    "Will CLOSE {} as duplicates of #{}:\n{}",
                    selected_dups.len(),
                    canonical_id,
                    selected_dups.join(", ")
                )
            };
            let action_style = if selected_dups.is_empty() {
                Style::default().fg(app.palette.secondary)
            } else {
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
            };
            let action_widget = Paragraph::new(action_text)
                .block(
                    Block::default()
                        .title("⚠ Action on Enter")
                        .borders(Borders::ALL),
                )
                .style(action_style)
                .wrap(Wrap { trim: false });
            f.render_widget(action_widget, chunks[4]);

            let help = Paragraph::new(
                "o: open selected | O: open canonical | Enter: execute | Esc: cancel",
            )
            .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[5]);
        }
        AppState::DedupeConfirm => {
            let selected_dups: Vec<String> = app
                .dedupe_result
                .as_ref()
                .map(|r| {
                    r.duplicates
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| {
                            *i != app.dedupe_selected_canonical
                                && app
                                    .dedupe_selected_duplicates
                                    .get(*i)
                                    .copied()
                                    .unwrap_or(false)
                        })
                        .map(|(_, d)| format!("#{}", d.external_id))
                        .collect()
                })
                .unwrap_or_default();
            let canonical_id = app
                .dedupe_result
                .as_ref()
                .and_then(|r| r.duplicates.get(app.dedupe_selected_canonical))
                .map(|d| d.external_id.clone())
                .unwrap_or_default();

            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(6),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let title = title_with_breadcrumb(
                "⚠ Confirm Close Duplicates".to_string(),
                app,
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let confirm_text = format!(
                "You are about to CLOSE {} issue(s) as duplicates of #{}:\n\n{}\n\nThis action cannot be undone.",
                selected_dups.len(),
                canonical_id,
                selected_dups.join(", ")
            );
            let confirm_widget = Paragraph::new(confirm_text)
                .block(Block::default().borders(Borders::ALL))
                .wrap(Wrap { trim: false });
            f.render_widget(confirm_widget, chunks[1]);

            let help = Paragraph::new("y/Enter = confirm | n/Esc = cancel")
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[2]);
        }
        AppState::SelectSlackChannel => {
            if let Some(issue) = &app.current_issue {
                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(5),
                        Constraint::Min(10),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let title = title_with_breadcrumb(
                    format!("Send Issue #{} to Slack", issue.number),
                    app,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let issue_info = format!(
                    "Issue: #{} - {}\nURL: {}",
                    issue.number, issue.title, issue.url
                );
                let info_widget = Paragraph::new(issue_info)
                    .block(
                        Block::default()
                            .title("Issue to Share")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false });
                f.render_widget(info_widget, chunks[1]);

                let channels = SlackChannel::all();
                let list_height = chunks[2].height.saturating_sub(2);
                let total_channels = channels.len();
                let list_height_usize = list_height as usize;

                if app.selected_slack_channel < app.slack_channel_scroll {
                    app.slack_channel_scroll = app.selected_slack_channel;
                } else if app.selected_slack_channel >= app.slack_channel_scroll + list_height_usize
                {
                    app.slack_channel_scroll = app
                        .selected_slack_channel
                        .saturating_sub(list_height_usize - 1);
                }

                let visible_start = app.slack_channel_scroll;
                let visible_end = (visible_start + list_height_usize).min(total_channels);

                let channel_items: Vec<ListItem> = channels
                    .iter()
                    .enumerate()
                    .skip(visible_start)
                    .take(visible_end - visible_start)
                    .map(|(i, channel)| {
                        let style = if i == app.selected_slack_channel {
                            Style::default()
                                .fg(Color::Green)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default()
                        };
                        let marker = if i == app.selected_slack_channel {
                            "> "
                        } else {
                            "  "
                        };
                        ListItem::new(Line::from(vec![
                            Span::raw(marker),
                            Span::styled(channel.display_name(), style),
                        ]))
                    })
                    .collect();

                let has_more_above = visible_start > 0;
                let has_more_below = visible_end < total_channels;
                let title_text = if has_more_above && has_more_below {
                    format!(
                        "Select Channel (↑{}↓{})",
                        visible_start,
                        total_channels - visible_end
                    )
                } else if has_more_above {
                    format!("Select Channel (↑{})", visible_start)
                } else if has_more_below {
                    format!("Select Channel (↓{})", total_channels - visible_end)
                } else {
                    "Select Channel".to_string()
                };

                let channel_list = List::new(channel_items)
                    .block(Block::default().title(title_text).borders(Borders::ALL));
                f.render_widget(channel_list, chunks[2]);

                let help = Paragraph::new(
                    "↑/↓ navigate | PgUp/PgDn scroll | Home/End jump | Enter select | Esc cancel",
                )
                .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[3]);
            }
        }
        AppState::SlackCommentInput => {
            if let Some(issue) = &app.current_issue {
                let has_suggestions = !app.slack_mention_suggestions.is_empty();
                let suggestion_height = if has_suggestions {
                    (app.slack_mention_suggestions.len() + 2) as u16
                } else {
                    0
                };

                let chunks = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(4),
                        Constraint::Min(5),
                        Constraint::Length(suggestion_height),
                        Constraint::Length(3),
                    ])
                    .split(f.area());

                let channel_name = app
                    .pending_slack_channel
                    .map(|c| c.display_name())
                    .unwrap_or("Unknown");
                let title = title_with_breadcrumb(
                    format!(
                        "📣 Post to Slack: {} - Issue #{}",
                        channel_name, issue.number
                    ),
                    app,
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD),
                );
                f.render_widget(title, chunks[0]);

                let preview = format!(
                    "Slack channel: {}\nGitHub issue: {}",
                    channel_name, issue.url
                );
                let preview_widget = Paragraph::new(preview)
                    .block(
                        Block::default()
                            .title("Will Post To Slack")
                            .borders(Borders::ALL),
                    )
                    .style(Style::default().fg(Color::Yellow));
                f.render_widget(preview_widget, chunks[1]);

                let input = Paragraph::new(app.slack_comment_buffer.as_str())
                    .block(
                        Block::default()
                            .title("Slack Message (optional - Enter to send, Esc to cancel)")
                            .borders(Borders::ALL),
                    )
                    .wrap(Wrap { trim: false });
                f.render_widget(input, chunks[2]);

                let inner = chunks[2].inner(ratatui::layout::Margin {
                    horizontal: 1,
                    vertical: 1,
                });
                let (cx, cy) = compute_wrapped_cursor_position(
                    &app.slack_comment_buffer,
                    app.slack_comment_cursor,
                    inner.width,
                );
                f.set_cursor_position((inner.x + cx, inner.y + cy));

                if has_suggestions {
                    let suggestion_items: Vec<ListItem> = app
                        .slack_mention_suggestions
                        .iter()
                        .enumerate()
                        .map(|(i, user)| {
                            let style = if i == app.selected_slack_mention {
                                Style::default()
                                    .fg(Color::Green)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default()
                            };
                            let marker = if i == app.selected_slack_mention {
                                "> "
                            } else {
                                "  "
                            };
                            ListItem::new(Line::from(vec![
                                Span::raw(marker),
                                Span::styled(format!("@{}", user.name), style),
                                Span::styled(
                                    format!(" ({})", user.real_name),
                                    Style::default().fg(app.palette.secondary),
                                ),
                            ]))
                        })
                        .collect();

                    let suggestions_list = List::new(suggestion_items).block(
                        Block::default()
                            .title("↑/↓ select | Tab complete")
                            .borders(Borders::ALL),
                    );
                    f.render_widget(suggestions_list, chunks[3]);
                }

                let help_idx = if has_suggestions { 4 } else { 3 };
                let users_status = if app.cached_slack_users.is_empty() {
                    " (@ requires users:read scope)"
                } else {
                    ""
                };
                let help = Paragraph::new(format!(
                    "Type @ to mention Slack users{} | Enter = send to Slack | Esc = cancel",
                    users_status
                ))
                .block(Block::default().borders(Borders::ALL));
                f.render_widget(help, chunks[help_idx]);
            }
        }
        AppState::ViewLogTail => {
            let has_summary = app.log_summary.is_some() || app.log_summary_loading;
            let chunks = if has_summary {
                Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Length(8),
                        Constraint::Min(10),
                        Constraint::Length(3),
                    ])
                    .split(f.area())
            } else {
                Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3),
                        Constraint::Min(10),
                        Constraint::Length(3),
                    ])
                    .split(f.area())
            };

            let issue_num = app.log_tail_issue_number.unwrap_or(0);
            let path_str = app
                .log_tail_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "Unknown".to_string());
            let summary_hint = if app.log_summary.is_none() && !app.log_summary_loading {
                " | 'S' summarize"
            } else {
                ""
            };
            let title = title_with_breadcrumb(
                format!(
                    "Log Tail - Issue #{} - {}{}",
                    issue_num, path_str, summary_hint
                ),
                app,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let log_chunk = if has_summary {
                let summary_text = if app.log_summary_loading {
                    "Generating summary...".to_string()
                } else {
                    app.log_summary.clone().unwrap_or_default()
                };
                let summary_color = if app.log_summary_loading {
                    Color::Yellow
                } else {
                    Color::Green
                };
                let summary = Paragraph::new(summary_text)
                    .block(Block::default().title("Summary").borders(Borders::ALL))
                    .style(Style::default().fg(summary_color))
                    .wrap(Wrap { trim: true });
                f.render_widget(summary, chunks[1]);
                chunks[2]
            } else {
                chunks[1]
            };

            let total_lines = app.log_tail_lines.len();
            let all_lines: Vec<Line> = app
                .log_tail_lines
                .iter()
                .map(|line| Line::from(Span::raw(line.as_str())))
                .collect();

            let scroll_info = format!(" ({} lines, row {})", total_lines, app.log_tail_scroll);

            let log_content = Paragraph::new(all_lines)
                .block(
                    Block::default()
                        .title(format!("Log Output{}", scroll_info))
                        .borders(Borders::ALL),
                )
                .style(Style::default().fg(app.palette.primary))
                .wrap(Wrap { trim: false })
                .scroll((app.log_tail_scroll as u16, 0));
            f.render_widget(log_content, log_chunk);

            let help_chunk = if has_summary { chunks[3] } else { chunks[2] };
            let help = Paragraph::new("↑/↓/j/k scroll | PgUp/PgDn | g/G top/bottom | Esc back")
                .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, help_chunk);
        }
        AppState::ViewDebugLogs => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let title = title_with_breadcrumb(
                "PowerFixer Debug Log".to_string(),
                app,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let total_lines = app.debug_log_lines.len();
            let visible_height = chunks[1].height.saturating_sub(2) as usize;
            let start_line = if app.debug_log_scroll >= visible_height {
                app.debug_log_scroll.saturating_sub(visible_height) + 1
            } else {
                0
            };

            let log_lines: Vec<Line> = app
                .debug_log_lines
                .iter()
                .skip(start_line)
                .take(visible_height)
                .map(|line| {
                    let style = if line.contains("[WS]") {
                        Style::default().fg(Color::Magenta)
                    } else if line.contains("[API]") {
                        Style::default().fg(Color::Green)
                    } else if line.contains("[DB]") {
                        Style::default().fg(Color::Blue)
                    } else if line.contains("[AGENT]") {
                        Style::default().fg(Color::Yellow)
                    } else if line.contains("[ERROR]") {
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
                    } else if line.contains("[UI]") {
                        Style::default().fg(Color::Cyan)
                    } else {
                        Style::default().fg(app.palette.primary)
                    };
                    Line::from(Span::styled(line.as_str(), style))
                })
                .collect();

            let scroll_info = format!(
                " (line {}/{}, showing {})",
                app.debug_log_scroll + 1,
                total_lines,
                visible_height.min(total_lines)
            );

            let log_content = Paragraph::new(log_lines).block(
                Block::default()
                    .title(format!("Log Output{}", scroll_info))
                    .borders(Borders::ALL),
            );
            f.render_widget(log_content, chunks[1]);

            let help = Paragraph::new(
                "↑/↓/j/k scroll | PgUp/PgDn | Home/End | 'r' refresh | 'o' open in editor | Esc back",
            )
            .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[2]);
        }
        AppState::AgentDetail => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(10),
                    Constraint::Min(8),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let title = title_with_breadcrumb(
                "Agent Detail".to_string(),
                app,
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let mut info_lines: Vec<Line> = Vec::new();
            if let Some(agent_id) = app.selected_agent_id {
                if let Some(agent) = app.get_agent_by_id(agent_id) {
                    let task_state = agent.task_state.as_str();
                    let issue_str = agent
                        .trigger_issue_number
                        .as_ref()
                        .map(|n| {
                            let title = agent.trigger_issue_title.as_deref().unwrap_or("");
                            if title.is_empty() {
                                format!("#{}", n)
                            } else {
                                format!("#{} - {}", n, title)
                            }
                        })
                        .unwrap_or_else(|| "N/A".to_string());

                    info_lines.push(Line::from(vec![
                        Span::styled("Issue: ", Style::default().fg(app.palette.secondary)),
                        Span::styled(issue_str, Style::default().fg(Color::Yellow)),
                    ]));
                    info_lines.push(Line::from(vec![
                        Span::styled("Type: ", Style::default().fg(app.palette.secondary)),
                        Span::styled(
                            agent.agent_type.to_uppercase(),
                            if agent.is_triage() {
                                Style::default().fg(Color::Magenta)
                            } else {
                                Style::default().fg(Color::Cyan)
                            },
                        ),
                    ]));
                    info_lines.push(Line::from(vec![
                        Span::styled("Status: ", Style::default().fg(app.palette.secondary)),
                        Span::styled(
                            task_state,
                            match task_state.to_uppercase().as_str() {
                                "SUCCEEDED" | "SUCCESS" | "COMPLETED" => {
                                    Style::default().fg(Color::Green)
                                }
                                "INPROGRESS" | "IN_PROGRESS" | "QUEUED" => {
                                    Style::default().fg(Color::Blue)
                                }
                                "FAILED" | "FAILURE" | "ERRORED" | "CANCELLED" => {
                                    Style::default().fg(Color::Red)
                                }
                                _ => Style::default().fg(Color::Yellow),
                            },
                        ),
                    ]));
                    if let Some(url) = &agent.session_url {
                        info_lines.push(Line::from(vec![
                            Span::styled("Session: ", Style::default().fg(app.palette.secondary)),
                            Span::styled(url.as_str(), Style::default().fg(Color::Blue)),
                        ]));
                    }
                    if let Some(branch) = &agent.branch_name {
                        info_lines.push(Line::from(vec![
                            Span::styled("Branch: ", Style::default().fg(app.palette.secondary)),
                            Span::styled(branch.as_str(), Style::default().fg(Color::Green)),
                        ]));
                    }
                    if let Some(pr) = &agent.pr_url {
                        info_lines.push(Line::from(vec![
                            Span::styled("PR: ", Style::default().fg(app.palette.secondary)),
                            Span::styled(pr.as_str(), Style::default().fg(Color::Green)),
                        ]));
                    }
                    if agent.is_triage() {
                        if let Some(nums) = &agent.external_ids {
                            info_lines.push(Line::from(vec![
                                Span::styled(
                                    "Issues Examined: ",
                                    Style::default().fg(app.palette.secondary),
                                ),
                                Span::styled(
                                    format!("{}", nums.len()),
                                    Style::default().fg(Color::Yellow),
                                ),
                            ]));
                        }
                    }
                    if agent.is_dedupe() {
                        if let Some(ref dr) = agent.dedupe_result {
                            if dr.is_addressed {
                                info_lines.push(Line::from(Span::styled(
                                    "Dedupe Status: COMPLETED",
                                    Style::default()
                                        .fg(Color::Green)
                                        .add_modifier(Modifier::BOLD),
                                )));
                                if !dr.closures.is_empty() {
                                    let closed_nums: Vec<String> = dr
                                        .closures
                                        .iter()
                                        .map(|c| format!("#{}", c.closed_issue_number))
                                        .collect();
                                    info_lines.push(Line::from(vec![
                                        Span::styled(
                                            "Closed: ",
                                            Style::default().fg(app.palette.secondary),
                                        ),
                                        Span::styled(
                                            closed_nums.join(", "),
                                            Style::default().fg(Color::Red),
                                        ),
                                    ]));
                                }
                            }
                        }
                    }
                }
            }

            let info_widget = Paragraph::new(info_lines)
                .block(Block::default().title("Agent Info").borders(Borders::ALL));
            f.render_widget(info_widget, chunks[1]);

            let (is_reviewable_dedupe, has_logs, has_pr, has_branch) = app
                .selected_agent_id
                .and_then(|agent_id| {
                    app.get_agent_by_id(agent_id).map(|agent| {
                        let is_dedupe = agent.is_dedupe();
                        let is_done = matches!(agent.task_state.as_str(), "SUCCEEDED" | "SUCCESS");
                        let not_addressed = agent
                            .dedupe_result
                            .as_ref()
                            .map(|dr| !dr.is_addressed)
                            .unwrap_or(true);
                        let has_logs = agent.is_local() && agent.log_path.is_some();
                        let has_pr = agent.pr_url.is_some();
                        let has_branch = agent.branch_name.is_some();
                        (
                            is_dedupe && is_done && not_addressed,
                            has_logs,
                            has_pr,
                            has_branch,
                        )
                    })
                })
                .unwrap_or((false, false, false, false));

            let mut actions_lines: Vec<Line> = vec![Line::from(Span::styled(
                "Actions:",
                Style::default()
                    .fg(app.palette.primary)
                    .add_modifier(Modifier::BOLD),
            ))];
            if is_reviewable_dedupe {
                actions_lines.push(Line::from(Span::styled(
                    "  d - Review duplicates",
                    Style::default().fg(Color::Green),
                )));
            }
            actions_lines.extend([
                Line::from(Span::styled(
                    "  i - Go to issue",
                    Style::default().fg(app.palette.secondary),
                )),
                Line::from(Span::styled(
                    "  o - Open session in browser",
                    Style::default().fg(app.palette.secondary),
                )),
                Line::from(Span::styled(
                    "  c - Copy session URL",
                    Style::default().fg(app.palette.secondary),
                )),
                Line::from(Span::styled(
                    "  t - Copy task ID",
                    Style::default().fg(app.palette.secondary),
                )),
                Line::from(Span::styled(
                    "  a - Archive",
                    Style::default().fg(app.palette.secondary),
                )),
                Line::from(Span::styled(
                    "  r - Re-run",
                    Style::default().fg(Color::Yellow),
                )),
                Line::from(Span::styled(
                    "  x - Clear (delete)",
                    Style::default().fg(Color::Red),
                )),
            ]);
            if has_logs {
                actions_lines.push(Line::from(Span::styled(
                    "  l - View logs",
                    Style::default().fg(app.palette.secondary),
                )));
            }
            if has_pr {
                actions_lines.push(Line::from(Span::styled(
                    "  P - Open PR in browser",
                    Style::default().fg(Color::Green),
                )));
            }
            if has_branch {
                actions_lines.push(Line::from(Span::styled(
                    "  b - Copy branch name",
                    Style::default().fg(Color::Yellow),
                )));
            }
            let actions_widget = Paragraph::new(actions_lines).block(
                Block::default()
                    .title("Available Actions")
                    .borders(Borders::ALL),
            );
            f.render_widget(actions_widget, chunks[2]);

            let error_expired = app
                .brief_error
                .as_ref()
                .is_none_or(|(_, t)| t.elapsed() > std::time::Duration::from_secs(3));
            if error_expired {
                app.brief_error = None;
            }

            let help_text: Line = if let Some((err, _)) = &app.brief_error {
                Line::from(Span::styled(
                    format!("❌ {}", err),
                    Style::default().fg(Color::Red),
                ))
            } else {
                Line::from(Span::styled(
                    "Esc: back | H: home",
                    Style::default().fg(app.palette.secondary),
                ))
            };
            let help = Paragraph::new(help_text).block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[3]);
        }
        AppState::IssuesInbox => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let title_text = if app.issue_inbox_filter == IssueInboxFilter::TriageRun {
                let min_issue = app.triage_run_filter_issues.iter().min().unwrap_or(&0);
                let max_issue = app.triage_run_filter_issues.iter().max().unwrap_or(&0);
                format!("Issues Inbox - Triage Run (#{}-#{})", min_issue, max_issue)
            } else {
                format!("Issues Inbox - {}", app.issue_inbox_filter.label())
            };
            let title = title_with_breadcrumb(
                title_text,
                app,
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let filter_items: Vec<Span> = IssueInboxFilter::all()
                .iter()
                .map(|filter| {
                    let style = if *filter == app.issue_inbox_filter {
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                    } else {
                        Style::default().fg(app.palette.secondary)
                    };
                    Span::styled(format!(" {} ", filter.label()), style)
                })
                .collect();
            let filter_line = if app.issue_inbox_filter == IssueInboxFilter::TriageRun {
                let min_issue = app.triage_run_filter_issues.iter().min().unwrap_or(&0);
                let max_issue = app.triage_run_filter_issues.iter().max().unwrap_or(&0);
                Line::from(vec![Span::styled(
                    format!(" Triage Run (#{}-#{}) ", min_issue, max_issue),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                )])
            } else {
                Line::from(filter_items)
            };
            let filter_bar = Paragraph::new(filter_line).block(
                Block::default()
                    .title("f to cycle filter")
                    .borders(Borders::ALL),
            );
            f.render_widget(filter_bar, chunks[1]);

            let list_height = chunks[2].height.saturating_sub(2) as usize;
            let scroll_offset = if app.issues_inbox_scroll >= list_height {
                app.issues_inbox_scroll.saturating_sub(list_height / 2)
            } else {
                0
            };

            let candidate_issues: std::collections::HashSet<u32> =
                if app.issue_inbox_filter == IssueInboxFilter::TriageRun {
                    if let Some(agent_id) = app.triage_run_filter_agent_id {
                        if let Some(agent) = app.get_agent_by_id(agent_id) {
                            agent
                                .triage_results
                                .as_ref()
                                .map(|results| {
                                    results
                                        .iter()
                                        .filter(|r| r.result == TriageResultType::Candidate)
                                        .filter_map(|r| r.external_id.parse::<u32>().ok())
                                        .collect()
                                })
                                .unwrap_or_default()
                        } else {
                            std::collections::HashSet::new()
                        }
                    } else {
                        std::collections::HashSet::new()
                    }
                } else {
                    app.ready_for_agent_candidates
                        .iter()
                        .filter_map(|c| c.external_id.parse::<u32>().ok())
                        .collect()
                };
            let list_width = chunks[2].width.saturating_sub(2) as usize;
            let issue_items: Vec<ListItem> = app
                .issues_inbox_items
                .iter()
                .enumerate()
                .skip(scroll_offset)
                .take(list_height)
                .map(|(i, issue)| {
                    let is_selected = i == app.issues_inbox_scroll;
                    let marker = if is_selected { "> " } else { "  " };
                    let is_candidate = candidate_issues.contains(&issue.number);
                    let style = if is_selected {
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD)
                    } else if is_candidate {
                        Style::default().fg(Color::Green)
                    } else {
                        Style::default().fg(app.palette.primary)
                    };
                    let candidate_tag = if is_candidate {
                        "[agent-candidate] "
                    } else {
                        ""
                    };
                    let agent = app.get_agent_for_issue(issue.number);
                    let agent_icon = agent
                        .map(|a| {
                            if a.is_fix() {
                                "🤖 "
                            } else if a.is_dedupe() {
                                "👯 "
                            } else if a.is_triage() {
                                "🇨🇭 "
                            } else {
                                "🤖 "
                            }
                        })
                        .unwrap_or("");
                    let prefix = format!(
                        "{}{}#{}: {}",
                        marker, candidate_tag, issue.number, agent_icon
                    );
                    let prefix_len = prefix.chars().count();
                    let available = list_width.saturating_sub(prefix_len);
                    let title = if issue.title.chars().count() > available && available > 3 {
                        format!(
                            "{}...",
                            issue
                                .title
                                .chars()
                                .take(available.saturating_sub(3))
                                .collect::<String>()
                        )
                    } else {
                        issue.title.clone()
                    };
                    let mut lines = vec![Line::from(Span::styled(
                        format!("{}{}", prefix, title),
                        style,
                    ))];
                    if let Some(agent) = agent {
                        if let Some(pr) = agent.pr_url.as_deref() {
                            let pr_style = if is_selected {
                                Style::default()
                                    .fg(Color::Green)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(Color::Green)
                            };
                            lines.push(Line::from(Span::styled(
                                format!("       📝 PR: {}", pr),
                                pr_style,
                            )));
                        }
                    }
                    ListItem::new(lines)
                })
                .collect();

            let page_num = app.issues_inbox_page + 1;
            let list_title = if app.issues_inbox_loading {
                format!("Page {} (loading...)", page_num)
            } else {
                let has_prev = app.issues_inbox_page > 0;
                let has_next = app.issues_inbox_has_more;
                let nav_hint = match (has_prev, has_next) {
                    (true, true) => " [p← →n]",
                    (true, false) => " [p←]",
                    (false, true) => " [→n]",
                    (false, false) => "",
                };
                format!(
                    "Page {} | {} issues{}",
                    page_num,
                    app.issues_inbox_items.len(),
                    nav_hint
                )
            };
            let issues_list = List::new(issue_items)
                .block(Block::default().title(list_title).borders(Borders::ALL));
            f.render_widget(issues_list, chunks[2]);

            let help = Paragraph::new(
                "↑/↓ scroll | n/p page | Enter view | f filter | a launch agent | o open | r refresh | Esc back",
            )
            .block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[3]);
        }
        AppState::ReadyForAgent => {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(3),
                ])
                .split(f.area());

            let candidate_count = app.ready_for_agent_candidates.len();
            let rejected_count = app.ready_for_agent_rejected.len();
            let title_text = format!(
                "Ready For Agent - {} candidates, {} rejected",
                candidate_count, rejected_count
            );
            let title = title_with_breadcrumb(
                title_text,
                app,
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            );
            f.render_widget(title, chunks[0]);

            let candidates_style = if !app.ready_for_agent_show_rejected {
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                Style::default().fg(app.palette.secondary)
            };
            let rejected_style = if app.ready_for_agent_show_rejected {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                Style::default().fg(app.palette.secondary)
            };
            let tab_line = Line::from(vec![
                Span::styled(
                    format!(" Candidates ({}) ", candidate_count),
                    candidates_style,
                ),
                Span::raw(" | "),
                Span::styled(format!(" Rejected ({}) ", rejected_count), rejected_style),
            ]);
            let tabs = Paragraph::new(tab_line).block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Tab to switch"),
            );
            f.render_widget(tabs, chunks[1]);

            let list_width = chunks[2].width.saturating_sub(2) as usize;
            let mut issue_items: Vec<ListItem> = Vec::new();
            if app.ready_for_agent_show_rejected {
                for (i, rejected) in app.ready_for_agent_rejected.iter().enumerate() {
                    let is_selected = i == app.ready_for_agent_scroll;
                    let marker = if is_selected { "> " } else { "  " };
                    let style = if is_selected {
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(app.palette.secondary)
                    };
                    let title = rejected.title.as_deref().unwrap_or("(no title)");
                    let reason = rejected.reason.as_deref().unwrap_or("(no reason)");
                    let prefix = format!("{}✗ #{}: ", marker, rejected.external_id);
                    let prefix_len = prefix.chars().count();
                    let suffix = format!(" - {}", reason);
                    let available = list_width
                        .saturating_sub(prefix_len)
                        .saturating_sub(suffix.chars().count());
                    let truncated_title = if title.chars().count() > available && available > 3 {
                        format!(
                            "{}...",
                            title
                                .chars()
                                .take(available.saturating_sub(3))
                                .collect::<String>()
                        )
                    } else {
                        title.to_string()
                    };
                    issue_items.push(ListItem::new(Line::from(Span::styled(
                        format!("{}{}{}", prefix, truncated_title, suffix),
                        style,
                    ))));
                }
            } else {
                for (i, candidate) in app.ready_for_agent_candidates.iter().enumerate() {
                    let is_selected = i == app.ready_for_agent_scroll;
                    let marker = if is_selected { "> " } else { "  " };
                    let style = if is_selected {
                        Style::default()
                            .fg(Color::Green)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Green)
                    };
                    let title = candidate.title.as_deref().unwrap_or("(no title)");
                    let prefix = format!("{}✓ #{}: ", marker, candidate.external_id);
                    let prefix_len = prefix.chars().count();
                    let available = list_width.saturating_sub(prefix_len);
                    let truncated_title = if title.chars().count() > available && available > 3 {
                        format!(
                            "{}...",
                            title
                                .chars()
                                .take(available.saturating_sub(3))
                                .collect::<String>()
                        )
                    } else {
                        title.to_string()
                    };
                    issue_items.push(ListItem::new(Line::from(Span::styled(
                        format!("{}{}", prefix, truncated_title),
                        style,
                    ))));
                }
            }

            let list_height = chunks[2].height.saturating_sub(2) as usize;
            let scroll_offset = if app.ready_for_agent_scroll >= list_height {
                app.ready_for_agent_scroll.saturating_sub(list_height / 2)
            } else {
                0
            };

            let visible_items: Vec<ListItem> = issue_items
                .into_iter()
                .skip(scroll_offset)
                .take(list_height)
                .collect();

            let list_title = if app.ready_for_agent_show_rejected {
                "Rejected Issues"
            } else {
                "Agent Candidates"
            };
            let issues_list = List::new(visible_items)
                .block(Block::default().title(list_title).borders(Borders::ALL));
            f.render_widget(issues_list, chunks[2]);

            let help_text = if app.ready_for_agent_show_rejected {
                "↑/↓ scroll | Tab switch | Enter view | 'o' open | 'r' refresh | Esc back"
            } else {
                "↑/↓ scroll | Tab switch | Enter view | 'a' launch agent | 'o' open | 'r' refresh | Esc back"
            };
            let help = Paragraph::new(help_text).block(Block::default().borders(Borders::ALL));
            f.render_widget(help, chunks[3]);
        }
    }
}
