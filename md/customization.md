# Customizing Your Display

## How Gissyphus Learns Your Preferences

The AI observes your behavior and builds up knowledge at multiple levels, creating increasingly personalized experiences.

## Global Patterns

Across all repositories, Gissyphus learns your general habits:

### Topics You Care About
- **Security**: Always shown first, regardless of repository
- **Performance**: Highlighted in any codebase you work on
- **API Design**: Breaking changes and design discussions prioritized
- **Documentation**: You prefer seeing doc updates after code reviews

### People You Follow
- **Core maintainers**: Comments from project leads always visible
- **Domain experts**: Performance specialists, security researchers
- **Frequent collaborators**: People you often work with across projects

### Timing Patterns
- **Morning**: Deep technical reviews, architectural discussions
- **Afternoon**: Quick triage, responding to questions
- **Evening**: Reading RFCs and design documents

## Organization-Level Learning

### rust-lang Organization
```
You're a core team member here. Gissyphus has learned:
- Show compiler-related PRs before library changes
- Highlight RFCs in areas you typically review
- Group by compiler component (borrowck, typeck, mir, etc.)
- Surface governance discussions you should know about
```

### tokio-rs Organization  
```
You contribute to async ecosystem projects. Preferences:
- Focus on runtime performance issues
- Show async trait and futures-related discussions
- Highlight compatibility concerns across tokio versions
- Surface ecosystem coordination discussions
```

## Repository-Specific Preferences

### rust-lang/rust
- **Display**: Group by compiler area, then by urgency
- **Focus**: Borrow checker, type system, performance
- **Hide**: Most CI comments unless indicating real failures
- **Expand**: Code review threads automatically

### serde-rs/serde
- **Display**: Performance issues first, then API questions
- **Focus**: Serialization performance, derive macro issues
- **Highlight**: Breaking changes and ecosystem impact
- **Context**: You care about downstream effects on popular crates

## Item-Level Memory

For individual PRs and issues, Gissyphus remembers:

### Your Working Style
- "Niko prefers to understand the problem before reviewing the solution"
- "He typically asks about test coverage for complex changes"
- "He wants to see benchmark results for performance claims"

### Progress Tracking
- Which comments you've responded to
- What aspects you've already reviewed
- Your current focus area within the discussion
- Questions you've asked that are still pending

### Display Preferences
- How you like information organized for this specific item
- Which threads you want expanded vs collapsed
- What level of detail you prefer for different types of changes

## Adaptive Learning Examples

### Learning from Corrections
**You**: "Actually, I want to see the documentation changes first for this PR"
**Gissyphus**: *Reorders the display*
**Later**: "I notice you often review docs before code in UI-related PRs. Should I make this the default?"

### Cross-Repository Insights
**Gissyphus**: "I see you're interested in this async performance discussion. There's a related thread in tokio-rs/tokio about similar optimizations. Want me to show both together?"

### Evolving Preferences
**Gissyphus**: "Your focus seems to have shifted toward memory safety discussions lately. I've started prioritizing those across all repositories. Does this match your current interests?"

## Privacy and Control

- All learning happens locally in your database
- You can view and edit any learned preferences
- Ask "What do you know about my preferences for X?" to see current understanding
- Say "Forget my preferences for Y" to reset specific areas