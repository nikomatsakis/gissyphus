# Navigation & Interface

## Screen Stack

Gissyphus uses a hierarchical navigation system with breadcrumbs showing your current path:

```
Welcome > Search > Org > Repo > Item > Topic
```

### Navigation Levels

- **Welcome**: Main menu with recent activities
- **Search**: Overall filter (latest notifications, specific searches)
- **Org**: GitHub organization view
- **Repo**: Repository-specific notifications  
- **Item**: Individual PR, issue, or discussion
- **Topic**: Filtered view within an item (e.g., "comments on performance")

### Example Navigation Flow

1. Start at Welcome screen
2. Select "Catch up on latest notifications" → **Search** level
3. Navigate to `rust-lang` organization → **Org** level  
4. Select `rust` repository → **Repo** level
5. Choose a specific PR → **Item** level
6. Filter to "comments on type system changes" → **Topic** level

## Persistent Chat Interface

The bottom third of every screen contains a chat interface:

```
┌─────────────────────────────────────────────────────────────┐
│ Current View: rust-lang/rust > PR #12345 > Type System     │
│                                                             │
│ [Navigation content above]                                  │
│                                                             │
├─────────────────────────────────────────────────────────────┤
│ Chat History:                                               │
│ You: Show me comments on the borrow checker changes         │
│ Gissyphus: I found 8 comments about borrow checker...      │
│                                                             │
│ > Type your message here...                                 │
└─────────────────────────────────────────────────────────────┘
```

### Chat Features

- **Context Awareness**: The AI knows what you have selected
- **Persistent History**: Chat continues as you navigate
- **Quick Access**: Press TAB from anywhere to start typing
- **Natural Language**: Ask questions, give commands, provide feedback

### Navigation Commands

- **Arrow Keys**: Move between items in current view
- **Enter**: Drill down into selected item
- **Escape**: Go back up one level in the stack
- **TAB**: Jump to chat input
- **Right Arrow**: Expand selected item for more details