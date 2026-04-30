# Daily Workflow

Gissyphus is conversational. You talk to the agent, and it uses its tools behind the scenes. This chapter walks through the workflows as you'd actually experience them.

## Morning triage

You open a session. The agent automatically syncs your notifications and queue, then presents a summary:

> **Updates on active issues:**
>
> - **RFC #3712** — @calvin responded to your question about BeOS compatibility. Several commenters discussed whether the abstraction could truly be considered zero-cost, but no clear conclusion yet.
> - **rust-lang/rust#15234** — CI is green now. The reviewer left an approval with one nit about a variable name.
>
> **New items:**
>
> - **rust-lang/rust#15890** was opened — reports a borrow checker ICE on nested closures. You were cc'd.
> - **tokio-rs/tokio#6012** — review requested from you on a runtime refactor PR.
> - You have 2 new FCP items pending your checkbox.
>
> What would you like to pursue?

The agent produced this by:
- Reading new events on everything in your queue (threads with activity since `read_up_to`)
- Checking notes on each thread to know what you care about (e.g. "watching for questions about BeOS compatibility")
- Separately identifying genuinely new items (notifications and search results that just appeared)

You say: **"Let's start with the review request."**

The agent drills into the tokio PR, presenting the description and review comments verbatim:

> ---
> ### [PR body by @alice](https://github.com/tokio-rs/tokio/pull/6012)
>
> This refactors the runtime scheduler to reduce contention on the shared queue...
> ---

You read it and say: **"Looks straightforward, I'll review it after lunch."**

The agent sets a follow-up and summary:
> Got it. I've marked tokio-rs/tokio#6012 for follow-up with the note "review after lunch."

You say: **"What about the FCP items?"**

The agent shows them. You check your boxes. The agent marks them read.

By the end of the session, your queue reflects what you've dealt with and what's still pending.

## Drilling into a thread

You ask: **"Show me what's happening on rust#15234."**

The agent shows the thread status, recent comments, and any notes from previous sessions:

> **rust-lang/rust#15234** — "Refactor borrow checker diagnostics" (open, review_requested)
>
> *Your note: "Reviewed first 3 commits, waiting on CI"*
>
> Since you last looked:
> - CI passed ✓
> - @reviewer approved with one nit

You say: **"What was the nit?"**

The agent presents the specific review comment verbatim — you see the exact text, not a summary.

You say: **"That's fine, I'll merge it."**

The agent marks it read and updates the summary to "approved, ready to merge."

## Checking follow-ups

You ask: **"What am I supposed to be doing?"**

The agent shows only items you've flagged for action:

> **Follow-ups:**
>
> - **tokio-rs/tokio#6012** — "review after lunch" (review_requested)
> - **rust-lang/rfcs#3712** — "respond to @calvin about BeOS" (mentioned)

You work through them one by one.

## Setting preferences

You say: **"I don't care about release-plz PRs, they're automated."**

The agent saves a note:
> Saved a global note: "release-plz PRs are low priority — automated, skip unless they fail."

From now on, the morning summary deprioritizes or skips release-plz PRs.

You say: **"Actually, I'd like to track FCP items in rust-lang."**

The agent adds a saved search:
> Added search "fcp_pending": `org:rust-lang label:final-comment-period is:open`
>
> These will show up in your queue after the next sync.

## Contextual monitoring

You say: **"Keep an eye on the BeOS discussion in RFC #3712. Let me know if anyone raises further questions about the zero-cost abstraction claim."**

The agent adds the RFC to your queue and saves a note:
> Added github:rust-lang/rfcs#3712 to your queue (reason: monitoring).
> Saved note: "Watch for questions about the zero-cost abstraction claim in the BeOS compatibility discussion."

In your next morning summary, if there's new activity on that RFC, the agent reads the new comments through the lens of that note:

> **RFC #3712** — 3 new comments. @dave questioned whether the compiler can actually elide the abstraction in the BeOS case, which relates to the zero-cost concern you're tracking. The other comments are about documentation formatting.

If the new comments are unrelated to your concern, the agent might just say:

> **RFC #3712** — 2 new comments about documentation formatting. Nothing related to the zero-cost abstraction discussion you're watching.

## Catching up after time away

You say: **"I was on vacation for a week, what did I miss?"**

The agent gives a high-level summary, grouping by priority:

> **Needs your action:**
>
> - 2 review requests (tokio runtime refactor, rust-analyzer completion fix)
> - 1 FCP pending your checkbox (RFC #3801)
>
> **FYI — resolved while you were away:**
>
> - rust-lang/rust#15234 was merged (your borrow checker diagnostics PR)
> - 3 release-plz PRs merged (skipping per your preference)
>
> **Updates on things you're monitoring:**
>
> - RFC #3712 — the BeOS discussion continued. @eve proposed a compromise approach that seems to have consensus. No further questions about zero-cost.
>
> Want me to start with the review requests?

The agent uses heuristics (merged + no post-merge activity = low priority) and your notes to filter noise and highlight what matters.
