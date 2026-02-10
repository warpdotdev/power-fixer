# features/

Feature-specific logic modules containing implementations for major product features.

## Key Files

- **triage.rs** - Power triage batch orchestration for analyzing multiple issues in parallel

## Power Triage Feature

Power triage is a "hero feature" that launches multiple AI agents in parallel to analyze batches of GitHub issues and identify candidates suitable for automatic agent fixes.

### Key Functions

- `start_power_triage()` - Main entry point; launches N agents each analyzing M issues
- `fetch_triage_preview()` - Fetches preview of issues that would be included
- `fetch_open_issue_count()` - Gets approximate count of open issues

### Flow

1. User configures issues-per-agent and number of agents
2. `start_power_triage()` fetches untriaged issues, excluding recently processed ones
3. Issues split into batches, one batch per agent
4. Each agent launched via `AgentClient.launch_agent()` with `agent_type: "triage"`
5. Results flow back via WebSocket → stored in DB → displayed in TUI

### Exclusion Logic

Issues are excluded from triage if:
- Already processed in the last 7 days (via server's excluded issues API)
- Have `pf:` labels (already triaged)

## Adding New Features

New feature modules should:
1. Create a new file in this directory
2. Export public functions via `mod.rs`
3. Keep feature-specific state in `App` struct fields
4. Use background tasks for long-running operations
