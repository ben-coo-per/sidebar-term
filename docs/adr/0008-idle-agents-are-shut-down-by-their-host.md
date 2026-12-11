# 8. Idle agents are shut down by their Host, and their Tabs stay

Status: **accepted**.

## Context

Agents are started and forgotten. A Claude Code left at its prompt after its work is done, or
waiting on a question nobody will answer, holds a few hundred MB and a pty for weeks: on the
Dell, every Tab opened from the Mac or a phone keeps its agent until someone closes the Tab.
Memory Guard (freezing the heaviest Tab when memory is tight) treats the symptom, and only on
the Mac.

Where the rule could live:

1. **The webview**, which already marks a Tab whose agent finished. But it sees only this Mac's
   Hosts while the app runs, and the daemon runs for weeks with no webview at all.
2. **Each Host's core**, which keeps every Session's Agent status over time and sees every byte
   typed into it, on the Mac and on the daemon alike.

What to do with an idle agent:

1. **Close the Tab.** Its shell, cwd and place in the Groups go with it.
2. **Shut the agent down and keep the Tab.** The shell is back at its prompt where the agent
   was; a Claude Code conversation is still there to `--resume`.

What counts as action: the agent working, the user typing into it, a question asked or
answered. A question left unanswered for days is not action.

## Decision

**Each Host shuts down its own idle agents (2), and keeps their Tabs (2).** The policy is the
core's (`idle.rs`): an Agent session whose status has not changed and that has had no input
for the idle limit, two days by default, gets SIGTERM to its Foreground process group, then
SIGKILL a minute later if it stays. The Tab, its shell and its place in the layout are
untouched. The Host notes it in the feed with the Resume line, so the conversation is one
paste away.

**The limit is per Host.** The Mac app sets it from Settings (the `idleShutdown` section,
pushed at startup like Memory Guard's); the daemon from `--idle-days`. On everywhere by
default. A linked Tab's agent is its Host's to shut down, under that Host's limit.

**Action is what the Host already knows**: the status history (`agents/`) and the taps' last
input. No new record is kept, nothing is written to disk.

## Consequences

- An agent on the Dell left after a Friday is gone by Sunday; the Tab reads as finished (Unread)
  on the Mac and the phone, and `claude --resume <id>` is in the feed.
- A permission question waited on for two days is answered "no" by the shutdown; nothing the
  agent did is undone.
- Tabs left at a prompt are not touched: what to do about them (close after another spell,
  fold into a Group, offer a sweep) is the next decision, and can use the same clock.
- A screen-only agent (Codex, Gemini, a Claude Code without the wrapper) is shut down on the
  same rule from its title; its conversation is not in the feed (Resume records none for it).
- Shutting down across Hosts is uniform, but turning it off is per Host: the Mac's Settings do
  not reach the daemon.
