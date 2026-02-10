# services/

External service integrations for GitHub and Slack, providing wrappers around CLI tools and APIs.

## Key Files

- **github.rs** - GitHub CLI (`gh`) wrapper for issue operations: fetch, comment, label, close
- **slack.rs** - Slack API integration for posting messages to feedback channels

## Key Types

### GitHub
- `Issue` - GitHub issue with metadata and comments
- `IssueFilter` - Filter enum (Untriaged, WaitingUser, WaitingWarper, All)
- `DedupeResult` - Results from duplicate detection analysis
- `PowerFixerMetadata` - Metadata embedded in GitHub comments to track state

### Slack
- `SlackChannel` - Predefined feedback channels (FeedbackAgentsUx, FeedbackCodeUx, etc.)
- `SlackUser` - Workspace member info for @mentions

## Patterns

### GitHub CLI Shell-Out
All GitHub operations shell out to the `gh` CLI tool:
```rust
Command::new("gh")
    .args(["issue", "list", "--repo", repo, ...])
    .output()
```
The `gh` CLI must be installed and authenticated.

### Synchronous Blocking Calls
All functions are synchronous and block. Call from background threads, not the main event loop.

### Label-Based State Tracking
Issues use `pf:` prefixed labels for visibility:
- `pf:waiting-user` - Waiting for user response
- `pf:waiting-warper` - Waiting for Warp team action

## Environment Variables

- `SLACK_BOT_TOKEN` - Required for Slack integration
- `POWERFIXER_SLACK_USER_ID` - Optional sender attribution for Slack messages
