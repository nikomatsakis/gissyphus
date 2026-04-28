# Daily Workflow

## A Typical Session

### Morning Check-in

You start `gissyphus` and see your personalized dashboard. The AI has learned your patterns:

```
┌─────────────────────────────────────────────────────────────┐
│ Good morning, @nikomatsakis! Here's what needs attention:    │
│                                                             │
│ 🔥 High Priority (3)                                        │
│ → rust-lang/rust: Borrow checker PR needs your review      │
│ → tokio-rs/tokio: Breaking change discussion you started   │
│ → async-rs/async-std: Security issue (you're tagged)       │
│                                                             │
│ 📋 Medium Priority (8)                                      │
│ → New RFCs in areas you typically review                   │
│ → Performance discussions in compiler repos                 │
│ → Type system questions from contributors                   │
│                                                             │
│ 💬 Conversations (2)                                        │
│ → Continue: "Should we deprecate this API?" discussion     │
│ → Resume: Code review on async trait bounds                 │
│                                                             │
├─────────────────────────────────────────────────────────────┤
│ Chat: "Show me the security issue first" or ask anything    │
└─────────────────────────────────────────────────────────────┘
```

### How Gissyphus Learns

As you use the system, it observes your behavior:

- **What you prioritize**: You always check security issues first
- **How you organize**: You prefer seeing compiler changes grouped by area
- **Your response patterns**: You typically ask clarifying questions before reviewing code
- **Time preferences**: You do deep reviews in the morning, quick triage in the afternoon

### Adaptive Display

The AI adjusts based on your feedback:

**You**: "Actually, show me all the async-related stuff together"
**Gissyphus**: *Groups tokio, async-std, and async trait discussions*
**You**: "Perfect, remember this for next time"
**Gissyphus**: "I'll group async ecosystem notifications together in future sessions"

### Cross-Repository Learning

The system recognizes patterns across different projects:

- You care about **performance** in rust-lang/rust, tokio-rs/tokio, and serde-rs/serde
- You're interested in **API design** discussions across the ecosystem  
- You want to see **breaking changes** highlighted regardless of repository
- You follow certain **contributors** whose work you always want to see

### Session Continuity

When you return later:

**Gissyphus**: "Welcome back! You were reviewing the borrow checker PR. The author responded to your comments and pushed new commits. Want to continue where you left off?"

The AI remembers not just what you were doing, but *how* you were approaching it and what you cared about most.