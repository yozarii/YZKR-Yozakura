# Multi-Agent Handoff Mailbox

Status: **active protocol** · Updated: 2026-12-07

Coordination mailbox for parallel or multi-session YZKR agent waves (`orchestrator`, `decider`, `researcher`, `worker`, and `reviewer`). Keep handoffs structured, scannable, and strictly scoped to repository/engineering facts — **never include personal details, secrets, or credentials** (this repo is public).

## Lifecycle Rule

- **During an active wave:** agents write handoff notes directly in `docs/handoff/` whenever handing off ownership, publishing a researched contract, flagging a blocker, or delivering a review.
- **When a wave merges cleanly to `main`:** record the durable outcome in [../CURRENT.md](../CURRENT.md), update [../PLAN.md](../PLAN.md) (pruning the finished wave), and **delete all completed handoff notes** from `docs/handoff/` so only this `README.md` remains at rest.

## Filename Convention

```text
YYYY-MM-DD-<role>-<topic>.md
```

- `<role>` is one of: `orchestrator`, `decider`, `researcher`, `worker`, `reviewer`.
- `<topic>` is short lowercase kebab-case (e.g. `2026-12-08-worker-fuda-task1.md`, `2026-12-08-reviewer-fuda-v1.md`).

## Required YAML Frontmatter

Every handoff note starts with this compact frontmatter block:

```yaml
---
from: worker
to: reviewer
wave: 4
status: open        # open | in_progress | blocked | done
owned_paths:
  - fuda/Sources/Core/**
  - fuda/Tests/**
updated_at: 2026-12-08T14:30:00Z
---
```

- `owned_paths` makes parallel write boundaries explicit: no agent modifies paths owned by an active sibling note without `orchestrator` coordination.
- `status` transitions strictly through `open` → `in_progress` → `blocked` (if stuck) → `done`.

## Standard 5-Part Template

Use these five sections verbatim so any agent or human can scan a handoff in seconds:

```markdown
---
from: <role>
to: <role>
wave: <number>
status: open
owned_paths:
  - <glob-or-path>
updated_at: YYYY-MM-DDTHH:MM:SSZ
---

# <Short Title>

## 1. Scope & Owned Paths
- What this handoff covers and explicitly does not cover.
- Exact paths created/modified (must stay inside `owned_paths`).

## 2. Decisions / Findings
- Concrete architectural choices, discovered constraints, or open questions that change design.

## 3. Interface Contracts
- Exact schemas, file paths, CLI flags, exit codes, or IPC payloads other agents depend on.

## 4. Verification
- Exact commands run and pass/fail results (tests, linters, manual checks).

## 5. Next Action
- Single concrete pickup step for the `to` agent (or `none — ready to merge & delete`).
```
