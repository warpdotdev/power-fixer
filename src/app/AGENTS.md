# app/

Core TUI application layer containing state management, input handling, UI rendering, and background task coordination.

## Key Files

- **state.rs** - Application state (`App` struct) with in-memory cache fields, `AppState` enum for the state machine, and `BackgroundResult` enum for async task results
- **handlers.rs** - Keyboard input handlers dispatched by `AppState`; `handle_key_event()` is the main entry point
- **ui.rs** - Ratatui rendering functions; `draw_ui()` dispatches to state-specific renderers
- **background.rs** - Background task spawning and result handling; `initial_agent_sync()` populates cache at startup

## Key Types

- `App` - Main application state with all UI state and in-memory cache
- `AppState` - Enum representing current view/mode (Home, SelectAction, ViewAgentIssues, etc.)
- `BackgroundResult` - Results from async operations (FetchedIssues, LaunchedAgent, etc.)
- `HandleResult` - Continue or Exit from key handlers

## Patterns

### State Machine
Each `AppState` variant has:
1. A key handler function in `handlers.rs`
2. A render function in `ui.rs`
3. Transitions triggered by user input or background task completion

### Cache-First Rendering
All UI rendering reads from `cached_*` fields in `App`. Never make network calls during rendering.

### Background Task Communication
- Tasks spawned via `std::thread::spawn`
- Results sent via `mpsc::channel` (`bg_tx`/`bg_rx`)
- `handle_background_result()` processes results and updates state

### Navigation Stack
`nav_stack` in `App` tracks state history for back navigation via `push_state()` and `pop_state()`.
