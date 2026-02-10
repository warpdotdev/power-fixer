# PowerFixer User Flows & Navigation

This document maps all screens (states) in the PowerFixer TUI and how users navigate between them.

## Navigation Overview

### Stack-Based Navigation

PowerFixer uses a **navigation stack** for intuitive back-navigation:

- **Escape** always returns to the previous screen you came from
- **'H' key** jumps directly to Home from any major view
- **'q' key** exits the application

The navigation stack remembers your path through the app. For example:
- Home → Power Triage Config → Agent Inbox → Escape → Power Triage Config → Escape → Home
- Home → Agent Inbox → Issue Detail → Escape → Agent Inbox → Escape → Home

```
                                    ┌─────────────────────────────────────┐
                                    │              HOME                   │
                                    │   (Entry point after startup)       │
                                    │                                     │
                                    │  • Triage → SelectFilter            │
                                    │  • Issues → IssuesInbox             │
                                    │  • Agents → ViewAgentIssues         │
                                    │  • Power Triage → PowerTriageConfig │
                                    │  • Logs → ViewDebugLogs             │
                                    │  • Dump → ViewDebugLogs             │
                                    │  • Quit → Exit                      │
                                    │                                     │
                                    │  'q' = Exit                         │
                                    └──────────────┬──────────────────────┘
                                                   │
              ┌────────────────────────────────────┼────────────────────────────────────┐
              │                    │               │               │                    │
              ▼                    ▼               ▼               ▼                    ▼
┌───────────────────────┐  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌─────────────────┐
│    SelectFilter       │  │ IssuesInbox │  │ViewAgentIss │  │PowerTriage  │  │  ViewDebugLogs  │
│                       │  │             │  │(Agent Inbox)│  │Config       │  │                 │
│ Choose issue filter   │  │Browse issues│  │             │  │             │  │ Debug log view  │
│ Esc → previous screen │  │w/ filter bar│  │Agent list   │  │Configure    │  │ Esc → Home      │
│ Enter → Loading →     │  │'f' = cycle  │  │'f' = cycle  │  │batch triage │  └─────────────────┘
│         SelectAction  │  │Enter→Select │  │filter       │  │Enter→PowerTriage              
└───────────────────────┘  │Action       │  │Tab = archive│  │Running      │
                           │'a'→AgentDet │  │Enter→Agent  │  └─────────────┘
                           │(if has agt) │  │Detail       │
                           └─────────────┘  └──────┬──────┘
                                                   │
                                                   ▼
                                          ┌─────────────────┐
                                          │   AgentDetail   │
                                          │                 │
                                          │ Agent info view │
                                          │ 'i' → Issue     │
                                          │ 'o' → open sess │
                                          │ 'a' → archive   │
                                          │ Esc → back      │
                                          └─────────────────┘
```

## Main Issue Triage Flow

```
┌───────────────────────────────────────────────────────────────────────────────────────────┐
│                                    SelectAction                                           │
│                              (Primary Issue Triage View)                                  │
│                                                                                           │
│  Current issue displayed with actions: Next, Comment, Agent, DeDupe, Slack                │
│                                                                                           │
│  Navigation:                                                                              │
│  • Esc → previous screen (via nav stack)                                                  │
│  • 'H' → Home (direct jump)                                                               │
│  • 'q' → Exit                                                                             │
│  • '/' → SlashMenu                                                                        │
│  • 'f' → SelectFilter                                                                     │
│  • 'a' → ViewAgentIssues                                                                  │
│  • 'T' → PowerTriageConfig                                                                │
│  • 'l' → ViewLogTail (if local agent exists)                                              │
│                                                                                           │
│  Actions (Enter on selected):                                                             │
│  • Next → SelectLabelOnNext                                                               │
│  • Comment → TriageComment                                                                │
│  • Agent → AgentModeSelect                                                                │
│  • DeDupe → AgentLaunched (dedupe mode)                                                   │
│  • Slack → SelectSlackChannel                                                             │
└───────────────────────────────────────────────────────────────────────────────────────────┘
                    │
    ┌───────────────┼───────────────┬───────────────────────┬─────────────────┐
    │               │               │                       │                 │
    ▼               ▼               ▼                       ▼                 ▼
┌─────────┐   ┌───────────┐   ┌───────────────┐   ┌─────────────────┐   ┌───────────┐
│SlashMenu│   │SelectLabel│   │TriageComment  │   │AgentModeSelect  │   │SelectSlack│
│         │   │OnNext     │   │               │   │                 │   │Channel    │
│Esc→     │   │           │   │Enter comment  │   │Cloud vs Local   │   │           │
│SelectAct│   │Skip/label │   │Esc→SelectAct  │   │Esc→SelectAction │   │Esc→Select │
│         │   │Esc→Select │   │Enter→Triage   │   │Enter→AgentPrompt│   │Action     │
│Commands │   │Action     │   │Label          │   │Input            │   │Enter→Slack│
│available│   │Enter→Offer│   │               │   │                 │   │CommentInp │
└─────────┘   │PostAction │   └───────────────┘   └────────┬────────┘   └───────────┘
              │Comment    │                                │
              └─────┬─────┘                                ▼
                    │                        ┌───────────────────────┐
                    ▼                        │   AgentPromptInput    │
        ┌───────────────────────┐            │                       │
        │OfferPostActionComment │            │  Enter prompt text    │
        │                       │            │  Esc → AgentModeSelect│
        │  Add comment? Y/N     │            │  Enter → Loading →    │
        │  Esc → OfferSlack     │            │          AgentLaunched│
        │  Enter → PostAction   │            └───────────────────────┘
        │          Comment or   │
        │          OfferSlack   │
        └───────────────────────┘
```

## Comment & Label Flows

```
TriageComment                    TriageLabel
┌─────────────────┐             ┌─────────────────┐
│ Type comment    │  Enter      │ Choose label    │
│ with @mentions  │────────────▶│ for issue       │
│                 │             │                 │
│ Esc→SelectAction│             │ Esc→TriageComm  │
└─────────────────┘             │ Enter → Loading │
                                │ → OfferSlack    │
                                └─────────────────┘
```

## Post-Triage Flow

```
SelectLabelOnNext               OfferPostActionComment          PostActionComment
┌─────────────────┐             ┌─────────────────┐             ┌─────────────────┐
│ Apply label     │  Enter      │ Skip or add     │  Enter      │ Type comment    │
│ before next?    │────────────▶│ comment?        │────────────▶│ with @mentions  │
│                 │             │                 │             │                 │
│ Esc→SelectAction│             │ Esc → OfferSlack│             │ Esc → OfferSlack│
│ Enter→Loading→  │             │ Enter→PostAction│             │ Enter → Loading │
│ OfferPostAction │             │ Comment or      │             │ → OfferSlack    │
│ Comment         │             │ OfferSlack      │             │                 │
└─────────────────┘             └─────────────────┘             └─────────────────┘
```

## Slack Flow

```
SelectSlackChannel              SlackCommentInput               OfferSlack
┌─────────────────┐             ┌─────────────────┐             ┌─────────────────┐
│ Choose channel  │  Enter      │ Type message    │  Enter      │ Post to Slack?  │
│ to post to      │────────────▶│ with @mentions  │────────────▶│ (after action)  │
│                 │             │                 │  (Loading)  │                 │
│ Esc→SelectAction│             │ Esc→SelectAction│             │ Esc → next issue│
│                 │             │                 │             │ Enter→SelectSlack│
│                 │             │                 │             │ Channel or next │
└─────────────────┘             └─────────────────┘             └─────────────────┘
```

## Agent Launch & Status Flow

```
AgentLaunched                   DedupeReview                    ViewLogTail
┌─────────────────┐             ┌─────────────────┐             ┌─────────────────┐
│ Agent running   │  Enter      │ Review dedupe   │             │ View local      │
│ status display  │────────────▶│ candidates      │             │ agent logs      │
│                 │ (if dedupe) │                 │             │                 │
│ Esc→(dedupe     │             │ Esc→SelectAction│             │ Esc→SelectAction│
│ only)SelectAct  │             │ Enter → Loading │             │                 │
│ Enter→SelectLab │             │ → next issue    │             │                 │
│ elOnNext        │             │                 │             │                 │
│ 'a'→ViewAgent   │             │ 'q' → Exit      │             │ 'q' → Exit      │
│ Issues          │             │                 │             │                 │
└─────────────────┘             └─────────────────┘             └─────────────────┘
```

## Inbox Views

```
IssuesInbox                     ViewAgentIssues                 AgentDetail
┌─────────────────┐             ┌─────────────────┐             ┌─────────────────┐
│ Browse issues   │             │ Agent Inbox     │  Enter      │ Agent info      │
│ with filters:   │             │ with filters:   │────────────▶│ detail page     │
│ - Untriaged     │             │ - All           │             │                 │
│ - WaitingUser   │             │ - Fix           │             │ 'i' → Issue     │
│ - WaitingWarper │             │ - Dedupe        │             │ 'o' → open sess │
│ - AgentCand     │             │ - Triage        │             │ 'c' → copy URL  │
│ - HasAgent      │             │                 │             │ 't' → copy task │
│ - All           │             │ Tab = archived  │             │ 'a' → archive   │
│                 │             │ 'f' = filter    │             │ Esc → back      │
│ 'f' = cycle     │             │ Esc → back      │             └─────────────────┘
│ Enter → Issue   │             │                 │
│ 'a' → Agent (if │             │                 │
│ issue has one)  │             │                 │
│ Esc → back      │             │                 │
└─────────────────┘             └─────────────────┘
```

## Debug Views

```
ViewDebugLogs
┌─────────────────┐
│ Debug log       │
│ viewer          │
│                 │
│ Esc → Home      │
│ 'q' → Exit      │
│ 'r' → refresh   │
│ 'o' → open file │
└─────────────────┘
```

## State Reference

All states use stack-based navigation. Escape pops back to the previous screen.
Major views (SelectAction, ViewAgentIssues, PowerTriageConfig, ViewDebugLogs, ReadyForAgent) support 'H' to jump directly Home.

| State | Description | Notes |
|-------|-------------|-------|
| **Home** | Main menu with ASCII art | Root of nav stack |
| **SelectAction** | Issue triage view | 'H' for Home, 'a' for AgentDetail |
| **SelectFilter** | Choose issue filter | - |
| **SlashMenu** | Command palette | - |
| **IssuesInbox** | Browse issues with filters | 'H' for Home, infinite scroll |
| **ViewAgentIssues** | Agent inbox | 'H' for Home, filter bar |
| **AgentDetail** | Agent detail page | 'i' for Issue, 'o' open session |
| **PowerTriageConfig** | Configure batch triage | 'H' for Home |
| **PowerTriageRunning** | Batch triage progress | - |
| **ViewDebugLogs** | Debug log viewer | 'H' for Home |
| **TriageComment** | Enter triage comment | - |
| **TriageLabel** | Choose triage label | - |
| **SelectLabelOnNext** | Label before next | - |
| **OfferPostActionComment** | Post-action prompt | - |
| **PostActionComment** | Enter post-action comment | - |
| **AgentModeSelect** | Choose agent mode | - |
| **AgentPromptInput** | Enter agent prompt | - |
| **AgentLaunched** | Agent status display | - |
| **SelectSlackChannel** | Choose Slack channel | - |
| **SlackCommentInput** | Enter Slack message | - |
| **OfferSlack** | Offer Slack posting | - |
| **DedupeReview** | Review duplicates | - |
| **ViewLogTail** | Local agent logs | - |
| **ShowStatus** | Status message | - |
| **Loading** | Loading indicator | - |

## Exit Points

The app can only be exited via:
1. **'q' key** - Available from most main views
2. **"Quit" menu item** - From the Home screen
3. **SlashCommand::Quit** - From the slash menu (in issue view)
