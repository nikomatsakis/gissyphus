# Getting Started

## First Launch

When you first run `gissyphus`, the system will:

1. **Check GitHub CLI**: Verify that `gh` is installed and you're logged in
   - If not logged in, you'll be prompted to run `gh auth login`
   - Your GitHub username is automatically detected from your `gh` session

2. **Profile Discovery**: For new users, Gissyphus learns about you by:
   - Searching your GitHub repositories and contributions
   - Analyzing the types of projects you work on
   - Examining your comment patterns and code contributions
   - Building an initial interest profile

3. **Welcome Screen**: You'll see a friendly TUI with the Gissyphus logo and options:

```
┌─────────────────────────────────────────────────────────────┐
│  ⚡ Gissyphus - GitHub Notification Assistant                │
│                                                             │
│  What do you want to do, @nikomatsakis?                     │
│                                                             │
│  → Catch up on the latest notifications                     │
│    Resume: rust-lang/rust PR #12345 (borrow checker)       │
│    Resume: tokio-rs/tokio Issue #5678 (performance)        │
│    Something else?                                          │
│                                                             │
├─────────────────────────────────────────────────────────────┤
│ Chat: Press TAB to start a conversation...                  │
│                                                             │
│                                                             │
└─────────────────────────────────────────────────────────────┘
```

## Navigation Basics

- **Arrow Keys**: Navigate menu options
- **Enter**: Select an option
- **TAB**: Jump to the chat box at any time
- **Escape**: Go back up the navigation stack

## Your First Session

Choose "Catch up on the latest notifications" to see your personalized dashboard, or type in the chat box to ask questions like:
- "What's new in the Rust compiler?"
- "Show me security-related notifications"
- "What needs my review?"