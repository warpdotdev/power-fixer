# server/

Communication layer for the PowerFixer server, providing HTTP client, WebSocket connectivity, and shared type definitions.

## Key Files

- **client.rs** - `AgentClient` struct with HTTP methods for all server API endpoints, plus background polling and WebSocket listener
- **types.rs** - Request/response DTOs for the REST API (LaunchAgentRequest, FullStateResponse, etc.)
- **websocket.rs** - Standalone WebSocket client with `WsEvent` enum and `spawn_ws_client()` function
- **ws_types.rs** - WebSocket message types shared with the server repository (WsMessage, AgentInfo, AgentStatusUpdate, etc.)

## Key Types

- `AgentClient` - Main client for server communication; created at startup with `new()` returning client + event receiver
- `AgentEvent` - Events emitted by the client (Launched, AgentUpdate, WebSocketConnected, etc.)
- `AgentInfo` - Unified agent record from the server covering fix, dedupe, and triage agents
- `WsMessage` - Tagged enum for WebSocket protocol messages

## Patterns

### Blocking HTTP Calls
All HTTP methods use `reqwest::blocking::Client` since they're called from background threads, not the main event loop.

### Event-Driven WebSocket
- `start_background_tasks()` spawns WebSocket listener thread
- Received messages converted to `AgentEvent` and sent via mpsc channel
- Main event loop in `main.rs` processes events to update cache

### Type Sharing with Server
`ws_types.rs` defines types that must match the server's WebSocket protocol. Changes here require corresponding changes in `power-fixer-server`.

## Usage

```rust
// Create client at startup
let (agent_client, event_rx) = AgentClient::new(server_url);
agent_client.start_background_tasks();

// Make API calls from background threads
let result = agent_client.launch_agent(request);

// Process events in main loop
while let Ok(event) = event_rx.try_recv() {
    handle_agent_event(&mut app, event);
}
```
