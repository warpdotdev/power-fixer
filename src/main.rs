//! PowerFixer TUI entry point.
//!
//! Initializes the terminal, connects to the server, and runs the main event loop.

use power_fixer::app::handlers::{handle_agent_launched_key, handle_global_shortcut};
use power_fixer::app::ui::draw_ui;
use power_fixer::app::{
    background, handle_background_result, handle_key_event, App, AppState, HandleResult, ThemeMode,
    TriageNotificationInfo,
};
use power_fixer::auth;
use power_fixer::commands;
use power_fixer::config;
use power_fixer::server::{AgentClient, AgentEvent, AgentInfo, TriageResultType};
use power_fixer::utils::get_debug_log_path;

use chrono::Local;
use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use simplelog::{CombinedLogger, Config, LevelFilter, WriteLogger};
use std::io;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

enum Command {
    Tui,
    CloseDupes {
        canonical: u32,
        dupes: Vec<u32>,
        repo: Option<String>,
    },
}

#[derive(Default)]
struct Args {
    command: Option<Command>,
    server_url: Option<String>,
    auth_token: Option<String>,
    github_token: Option<String>,
    theme: ThemeMode,
    local: bool,
    help: bool,
}

fn print_help() {
    let default_repo = config::default_repo();
    let default_server = auth::default_server_url();
    eprintln!("PowerFixer - GitHub issue triage with AI agents");
    eprintln!();
    eprintln!("Usage: power-fixer [COMMAND] [OPTIONS]");
    eprintln!();
    eprintln!("Commands:");
    eprintln!("  close-dupes        Close duplicate GitHub issues");
    eprintln!("  (no command)       Start the TUI (default)");
    eprintln!();
    eprintln!("Close-Dupes Options:");
    eprintln!("  --canonical NUM    Canonical issue number");
    eprintln!("  --dupes NUMS       Comma-separated list of duplicate issue numbers");
    eprintln!(
        "  --repo REPO        Repository (default: {})",
        default_repo
    );
    eprintln!();
    eprintln!("Global Options:");
    eprintln!("  --local            Connect to localhost:3001 (for local development)");
    eprintln!("  --server URL       Connect to a custom server URL");
    eprintln!("  --github-token TOK GitHub personal access token (required)");
    eprintln!("  --theme MODE       Color theme: light, dark, or auto (default: auto)");
    eprintln!("  --help             Show this help message");
    eprintln!();
    eprintln!(
        "By default, connects to POWERFIXER_SERVER_URL (current default: {}). If the URL is IAP-protected, PowerFixer uses gcloud to mint an auth token.",
        default_server
    );
    eprintln!();
    eprintln!("PowerFixer requires a GitHub token to function. You can provide it via:");
    eprintln!("  - GITHUB_TOKEN environment variable (recommended)");
    eprintln!("  - --github-token flag");
    eprintln!();
    eprintln!("To create a GitHub token:");
    eprintln!("  1. Go to https://github.com/settings/tokens");
    eprintln!("  2. Generate a new token (classic) with 'repo' scope");
    eprintln!("  3. Set GITHUB_TOKEN=<your_token> in your environment");
    eprintln!();
    eprintln!("Examples:");
    eprintln!("  power-fixer");
    eprintln!("  power-fixer close-dupes --canonical 1234 --dupes 5678,9012");
    eprintln!("  power-fixer --local close-dupes --canonical 100 --dupes 101,102");
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut iter = std::env::args().skip(1).peekable();

    // Check for command first (before flags)
    let first_arg = iter.peek().map(|s| s.as_str());
    if let Some("close-dupes") = first_arg {
        iter.next(); // consume "close-dupes"

        let mut canonical: Option<u32> = None;
        let mut dupes: Option<Vec<u32>> = None;
        let mut repo: Option<String> = None;

        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--canonical" => {
                    if let Some(num_str) = iter.next() {
                        canonical = num_str.parse().ok();
                    }
                }
                "--dupes" => {
                    if let Some(nums_str) = iter.next() {
                        dupes = Some(
                            nums_str
                                .split(',')
                                .filter_map(|s| s.trim().parse().ok())
                                .collect(),
                        );
                    }
                }
                "--repo" => {
                    repo = iter.next();
                }
                "--local" => args.local = true,
                "--server" => args.server_url = iter.next(),
                "--auth-token" => args.auth_token = iter.next(),
                "--github-token" => args.github_token = iter.next(),
                "--help" | "-h" => args.help = true,
                other => {
                    eprintln!("Unknown option: {}", other);
                    eprintln!("Run 'power-fixer --help' for usage.");
                    std::process::exit(1);
                }
            }
        }

        if let (Some(can), Some(dups)) = (canonical, dupes) {
            args.command = Some(Command::CloseDupes {
                canonical: can,
                dupes: dups,
                repo,
            });
        } else {
            eprintln!("Error: close-dupes requires --canonical and --dupes");
            eprintln!("Run 'power-fixer --help' for usage.");
            std::process::exit(1);
        }
    } else {
        // TUI mode (default)
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--local" => args.local = true,
                "--server" => args.server_url = iter.next(),
                "--auth-token" => args.auth_token = iter.next(),
                "--github-token" => args.github_token = iter.next(),
                "--theme" => {
                    if let Some(theme_str) = iter.next() {
                        if let Ok(mode) = theme_str.parse::<ThemeMode>() {
                            args.theme = mode;
                        } else {
                            eprintln!(
                                "Warning: Invalid theme '{}'. Use 'light', 'dark', or 'auto'.",
                                theme_str
                            );
                        }
                    }
                }
                "--help" | "-h" => args.help = true,
                other => {
                    eprintln!("Unknown option: {}", other);
                    eprintln!("Run 'power-fixer --help' for usage.");
                    std::process::exit(1);
                }
            }
        }
        args.command = Some(Command::Tui);
    }

    args
}

fn init_logging() {
    let log_path = get_debug_log_path();
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(file) = std::fs::File::create(&log_path) {
        let _ = CombinedLogger::init(vec![WriteLogger::new(
            LevelFilter::Debug,
            Config::default(),
            file,
        )]);
    }
}

#[tokio::main]
async fn main() -> Result<(), io::Error> {
    dotenvy::dotenv().ok();
    init_logging();

    log::info!("[STARTUP] PowerFixer TUI starting up");

    if std::env::var("SLACK_BOT_TOKEN").is_ok()
        && std::env::var("POWERFIXER_SLACK_USER_ID").is_err()
    {
        eprintln!(
            "Warning: SLACK_BOT_TOKEN is set but POWERFIXER_SLACK_USER_ID is missing. \
             Slack messages will not include sender attribution."
        );
    }

    let args = parse_args();

    if args.help {
        print_help();
        return Ok(());
    }

    // Require GitHub token - fail immediately if not provided
    let github_token = if let Some(token) = args.github_token {
        token
    } else if let Ok(token) = std::env::var("GITHUB_TOKEN") {
        token
    } else {
        eprintln!("\n❌ Error: GitHub token is required to run PowerFixer\n");
        eprintln!("PowerFixer needs a GitHub personal access token to close issues and");
        eprintln!("perform other GitHub operations on your behalf.\n");
        eprintln!("Please provide a token using one of these methods:\n");
        eprintln!("  1. Set the GITHUB_TOKEN environment variable (recommended):");
        eprintln!("     export GITHUB_TOKEN=your_token_here\n");
        eprintln!("  2. Use the --github-token flag:");
        eprintln!("     power-fixer --github-token your_token_here\n");
        eprintln!("To create a GitHub personal access token:");
        eprintln!("  1. Go to https://github.com/settings/tokens");
        eprintln!("  2. Click 'Generate new token' -> 'Generate new token (classic)'");
        eprintln!("  3. Give it a name and select the 'repo' scope");
        eprintln!("  4. Click 'Generate token' and copy the token\n");
        std::process::exit(1);
    };

    if github_token.trim().is_empty() {
        eprintln!("\n❌ Error: GitHub token cannot be empty\n");
        std::process::exit(1);
    }

    // Handle close-dupes command (bypass TUI)
    if let Some(Command::CloseDupes {
        canonical,
        dupes,
        repo,
    }) = args.command
    {
        let server_url = if args.local {
            "http://localhost:3001".to_string()
        } else if let Some(url) = args.server_url {
            url
        } else {
            auth::default_server_url()
        };

        let auth_token = if let Some(token) = args.auth_token {
            Some(token)
        } else if let Ok(token) = std::env::var("POWERFIXER_AUTH_TOKEN") {
            Some(token)
        } else {
            match auth::check_prerequisites_and_get_token(&server_url) {
                Ok(token) => token,
                Err(e) => {
                    eprintln!("{}", e);
                    std::process::exit(1);
                }
            }
        };

        return commands::close_dupes::run_close_dupes(
            canonical,
            dupes,
            repo,
            server_url,
            auth_token,
            github_token,
        )
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e));
    }

    let server_url = if args.local {
        "http://localhost:3001".to_string()
    } else if let Some(url) = args.server_url {
        url
    } else {
        auth::default_server_url()
    };

    let auth_token = if let Some(token) = args.auth_token {
        Some(token)
    } else if let Ok(token) = std::env::var("POWERFIXER_AUTH_TOKEN") {
        Some(token)
    } else {
        match auth::check_prerequisites_and_get_token(&server_url) {
            Ok(token) => token,
            Err(e) => {
                eprintln!("{}", e);
                std::process::exit(1);
            }
        }
    };

    log::debug!("[AGENT_CLIENT] Connecting to server: {}", server_url);
    if auth_token.is_some() {
        log::debug!("[AGENT_CLIENT] Using auth token");
    }
    let (agent_client, agent_event_rx) = AgentClient::new(server_url, auth_token);
    let agent_client = Some(agent_client);

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_app(&mut terminal, agent_client, agent_event_rx, args.theme).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Err(err) = result {
        println!("Error: {:?}", err);
    }

    Ok(())
}

async fn run_app<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    agent_client: Option<AgentClient>,
    agent_event_rx: Receiver<AgentEvent>,
    theme_mode: ThemeMode,
) -> Result<(), io::Error> {
    if let Some(ref client) = agent_client {
        client.start_background_tasks();
    }
    let mut app = App::new(agent_client).with_theme(theme_mode);

    // Start at Home screen (no initial issue fetch - user selects Issues from home)
    app.state = AppState::Home;
    app.loading_task = None;
    app.loading_start = None;

    // Initial sync of agent state from server (so WebSocket updates work immediately)
    if app.agent_client.is_some() {
        background::initial_agent_sync(&mut app);
    } else {
        app.initial_agent_sync_complete = true;
    }

    // Check for updates in background
    background::check_for_updates(&mut app);

    let mut last_refresh = Instant::now();

    loop {
        if let Ok(result) = app.bg_rx.try_recv() {
            handle_background_result(&mut app, result);
        }

        while let Ok(event) = agent_event_rx.try_recv() {
            handle_agent_event(&mut app, event);
        }

        terminal.draw(|f| {
            draw_ui(&mut app, f);
        })?;

        match &app.state {
            AppState::Loading => {
                if event::poll(Duration::from_millis(50))? {
                    if let Event::Key(key) = event::read()? {
                        if key.modifiers.contains(KeyModifiers::CONTROL)
                            && key.code == KeyCode::Char('c')
                        {
                            return Ok(());
                        }
                        if key.code == KeyCode::Char('q') || key.code == KeyCode::Char('Q') {
                            return Ok(());
                        }
                    }
                }
                continue;
            }
            AppState::SelectAction => {
                if last_refresh.elapsed() > Duration::from_secs(30) {
                    last_refresh = Instant::now();
                }
            }
            AppState::ViewAgentIssues => {
                terminal.draw(|f| {
                    draw_ui(&mut app, f);
                })?;

                if event::poll(Duration::from_millis(100))? {
                    if let Event::Key(key) = event::read()? {
                        if key.modifiers.contains(KeyModifiers::CONTROL)
                            && key.code == KeyCode::Char('c')
                        {
                            return Ok(());
                        }
                        if let Some(result) = handle_global_shortcut(&mut app, key.code) {
                            if let HandleResult::Exit = result {
                                return Ok(());
                            }
                            continue;
                        }
                        if let HandleResult::Exit =
                            handle_key_event(&mut app, key.code, key.modifiers)
                        {
                            return Ok(());
                        }
                    }
                }
                continue;
            }
            AppState::AgentLaunched => {
                if let Ok(result) = app.bg_rx.try_recv() {
                    handle_background_result(&mut app, result);
                }

                terminal.draw(|f| {
                    draw_ui(&mut app, f);
                })?;

                if event::poll(Duration::from_millis(100))? {
                    if let Event::Key(key) = event::read()? {
                        if key.modifiers.contains(KeyModifiers::CONTROL)
                            && key.code == KeyCode::Char('c')
                        {
                            return Ok(());
                        }
                        if let Some(result) = handle_global_shortcut(&mut app, key.code) {
                            if let HandleResult::Exit = result {
                                return Ok(());
                            }
                            continue;
                        }
                        if let HandleResult::Exit = handle_agent_launched_key(&mut app, key.code) {
                            return Ok(());
                        }
                    }
                }
                continue;
            }
            AppState::ViewLogTail => {
                if event::poll(Duration::from_millis(50))? {
                    if let Event::Key(key) = event::read()? {
                        if key.modifiers.contains(KeyModifiers::CONTROL)
                            && key.code == KeyCode::Char('c')
                        {
                            return Ok(());
                        }
                        if let Some(result) = handle_global_shortcut(&mut app, key.code) {
                            if let HandleResult::Exit = result {
                                return Ok(());
                            }
                            continue;
                        }
                        if let HandleResult::Exit =
                            handle_key_event(&mut app, key.code, key.modifiers)
                        {
                            return Ok(());
                        }
                    }
                }
                continue;
            }
            _ => {}
        }

        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    return Ok(());
                }
                if let Some(result) = handle_global_shortcut(&mut app, key.code) {
                    if let HandleResult::Exit = result {
                        return Ok(());
                    }
                    continue;
                }
                if let HandleResult::Exit = handle_key_event(&mut app, key.code, key.modifiers) {
                    return Ok(());
                }
            }
        }
    }
}

fn handle_agent_event(app: &mut App, event: AgentEvent) {
    match event {
        AgentEvent::Launched {
            task_id,
            issue_number,
        } => {
            log::debug!(
                "[AGENT] Agent launched: task_id={}, issue_number={}",
                task_id,
                issue_number
            );
        }
        AgentEvent::AgentUpdate(agent) => {
            app.last_cache_update = Some(Local::now().format("%H:%M:%S").to_string());
            log::debug!(
                "[WS] Agent update: id={} type={} state={}",
                agent.id,
                agent.agent_type,
                agent.task_state
            );
            handle_agent_update(app, *agent);
        }
        AgentEvent::AgentDeleted { agent_id } => {
            app.last_cache_update = Some(Local::now().format("%H:%M:%S").to_string());
            log::debug!("[WS] Agent deleted: id={}", agent_id);
            app.cached_agents.retain(|a| a.id != agent_id);
            app.inbox_states.remove(&agent_id);
            if app.initial_agent_sync_complete {
                app.build_inbox_items();
            }
        }
        AgentEvent::TriageRunUpdate(triage_run) => {
            app.last_cache_update = Some(Local::now().format("%H:%M:%S").to_string());
            log::debug!("[WS] Triage run update: id={}", triage_run.id);
            if let Some(existing) = app
                .cached_triage_runs
                .iter_mut()
                .find(|r| r.id == triage_run.id)
            {
                *existing = triage_run;
            } else {
                app.cached_triage_runs.push(triage_run);
            }
        }
        AgentEvent::InboxStateUpdate(inbox_state) => {
            app.last_cache_update = Some(Local::now().format("%H:%M:%S").to_string());
            log::debug!(
                "[WS] Inbox state update: agent_id={} archived={}",
                inbox_state.agent_id,
                inbox_state.is_archived
            );
            app.inbox_states
                .insert(inbox_state.agent_id, inbox_state.is_archived);
            if app.initial_agent_sync_complete {
                app.build_inbox_items();
            }
        }
        AgentEvent::WebSocketConnected => {
            log::debug!("[WS] WebSocket connected");
            app.set_server_connected();
            app.status_message = "WebSocket connected".to_string();
            if !app.initial_agent_sync_complete {
                log::debug!("[WS] Triggering initial sync after reconnection");
                background::initial_agent_sync(app);
            }
        }
        AgentEvent::WebSocketDisconnected => {
            log::debug!("[WS] WebSocket disconnected");
            app.status_message = "WebSocket disconnected, reconnecting...".to_string();
        }
        AgentEvent::ConnectionStateChanged { connected, error } => {
            log::debug!(
                "[WS] Connection state changed: connected={}, error={:?}",
                connected,
                error
            );
            if connected {
                app.set_server_connected();
                if !app.initial_agent_sync_complete {
                    log::debug!("[WS] Triggering initial sync after connection state change");
                    background::initial_agent_sync(app);
                }
            } else {
                app.set_server_disconnected(error.unwrap_or_else(|| "Connection lost".to_string()));
            }
        }
        AgentEvent::Error(e) => {
            log::error!("[ERROR] Agent client error: {}", e);
            app.status_message = format!("Agent client error: {}", e);
        }
        AgentEvent::PolledStatuses(statuses) => {
            app.last_cache_update = Some(Local::now().format("%H:%M:%S").to_string());
            for status in statuses {
                if let Some(agent) = app
                    .cached_agents
                    .iter_mut()
                    .find(|a| a.task_id.as_deref() == Some(status.task_id.as_str()))
                {
                    agent.task_state = status.state.clone();
                    if status.session_link.is_some() {
                        agent.session_url = status.session_link.clone();
                    }
                }

                if app.launched_task_id.as_deref() == Some(status.task_id.as_str()) {
                    app.launched_task_state = Some(status.state.clone());
                    if status.session_link.is_some() {
                        app.last_session_url = status.session_link.clone();
                    }
                }

                if let Some(issue) = &app.current_issue {
                    if let Some(info) = app.get_agent_for_issue(issue.number) {
                        if info.task_id.as_deref() == Some(status.task_id.as_str()) {
                            app.current_issue_task_state = Some(status.state.clone());
                            if status.session_link.is_some() {
                                app.current_issue_session_url = status.session_link.clone();
                            }
                        }
                    }
                }
            }
        }
    }
}

fn handle_agent_update(app: &mut App, agent: AgentInfo) {
    use power_fixer::app::state::{AgentNotification, AgentNotificationType};
    use std::time::Instant;

    if let Some(existing) = app.cached_agents.iter_mut().find(|a| a.id == agent.id) {
        *existing = agent.clone();
    } else {
        app.cached_agents.push(agent.clone());
    }

    let is_terminal = agent.is_terminal();
    let agent_type = agent.agent_type.as_str();
    let execution_mode = agent.execution_mode.as_str();

    if is_terminal {
        let notification_type = match (agent_type, execution_mode) {
            ("fix", "local") => AgentNotificationType::Local,
            ("fix", "remote") => AgentNotificationType::Cloud,
            ("dedupe", _) => AgentNotificationType::Dedupe,
            ("triage", _) => AgentNotificationType::Triage,
            _ => AgentNotificationType::Cloud,
        };

        let triage_info = if agent_type == "triage" {
            let candidates_count = agent
                .triage_results
                .as_ref()
                .map(|r| {
                    r.iter()
                        .filter(|t| t.result == TriageResultType::Candidate)
                        .count()
                })
                .unwrap_or(0);
            let issue_range = if let Some(ids) = &agent.external_ids {
                if let (Some(first), Some(last)) = (ids.first(), ids.last()) {
                    format!("#{}-#{}", first, last)
                } else {
                    "unknown".to_string()
                }
            } else {
                "unknown".to_string()
            };
            app.triage_agents_completed += 1;
            app.triage_candidates_found += candidates_count;
            Some(TriageNotificationInfo {
                issue_range,
                candidates_found: candidates_count,
            })
        } else {
            None
        };

        app.notifications.insert(
            0,
            AgentNotification {
                agent_type: notification_type,
                issue_number: agent.issue_number_u32().unwrap_or(0),
                status: agent.task_state.clone(),
                created_at: Instant::now(),
                session_url: agent.session_url.clone(),
                log_path: agent.log_path.as_ref().map(std::path::PathBuf::from),
                triage_info,
            },
        );

        if agent_type == "triage" {
            let all_triage_done = app
                .cached_agents
                .iter()
                .filter(|a| a.agent_type == "triage")
                .all(|a| a.is_terminal());
            if all_triage_done && app.cached_agents.iter().any(|a| a.agent_type == "triage") {
                app.status_message = format!(
                    "Power Triage complete! Found {} agent candidates.",
                    app.triage_candidates_found
                );
            }
        }
    }

    if let Some(ref task_id) = agent.task_id {
        if app.launched_task_id.as_deref() == Some(task_id.as_str()) {
            app.launched_task_state = Some(agent.task_state.clone());
            if agent.session_url.is_some() {
                app.last_session_url = agent.session_url.clone();
            }
        }
    }

    if app.initial_agent_sync_complete {
        app.build_inbox_items();
    }
}
