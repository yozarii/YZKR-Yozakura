# Kura: Librarian v1 design

Status: **design (no code yet)** · Updated: 2026-12-07

Tracked in issue #5. This copy is the canonical design (copied into the repo 2026-11-29 from the original Nov 22 draft and updated here). Follows [../CONVENTIONS.md](../CONVENTIONS.md); model privacy tiers and fallbacks live in [ai-os-models.md](ai-os-models.md); AI OS integration lives in [ai-os.md](ai-os.md).

## Intent and why

Kura is a private, agent-readable home for everything you find interesting, so you can finally answer "do I have this written down?" Today your ideas live in your head, in chats across several AI providers and in scattered files, with no structure and no way to search them.

Kura has three rooms, built one at a time:

- **Zuihitsu (随筆)**, the knowledge base: research, watch and anime lists, project ideas and workstation plans. Subcommand of `kura`: `hitsu`.
- **Kagami (鏡)**, the journal: day-to-day life, memories and personal context.
- **Kioku (記憶)**, provider-independent AI memory, so no single provider holds yours.

This document designs version 1 of Kura itself: the `kura` command with its shell and one-shot modes, and the Librarian. Only one room ships in v1, Zuihitsu. The vault holds knowledge, not truth: it stores what you found interesting, not verified fact.

**Standalone tool, AI OS cornerstone.** Kura is designed as a clean standalone CLI usable by others (nothing personal hard-coded; paths, model and snapshot target live in config; prompts and rules are plain data). Within the owner's [AI OS](ai-os.md), Kura *is* the Librarian and the sole vault/memory source of truth that the Context Backend reads directly.

## Goals, non-goals, anti-goals

Version 1 succeeds if you can hand over a finished chat and later find it again without effort.

**Goals**

- One searchable place for research, lists and ideas, readable by you and by AI agents.
- Near-zero friction to add things: you give a package, and the Librarian files it.
- Duplicates caught, related notes linked one-way, nothing lost, secrets never leaked.

**Non-goals for v1**

- The journal (Kagami) and AI memory (Kioku), including the pattern recognizer. Each gets its own design later.
- Phone access decisions and any always-on cloud service. (Drive is the master store from v1.)
- A database or embedding index. Plain files and text search come first.

**Anti-goals (a failure even if it technically works)**

- The Librarian rewrites, summarizes or "improves" your content.
- Existing notes get modified behind your back.
- Capturing something feels like paperwork, so you stop doing it.
- The vault is treated as a source of truth rather than a record of what you found.
- Secrets or credentials accidentally enter the vault or get sent to a cloud model.

## Constraints

Keep it simple: plain files in a Google Drive folder (the master), `restic` snapshots for history, an append-only audit log for reviewability, one workstation to run it, and one swappable judgment model.

- **Privacy and secret boundaries:** privacy means private from people in your life, not from your own agents — agents may read Kura. Keys, passwords and admin documents stay out entirely, in the `np` vault. All cloud judgment calls run strictly under the **Personal vault** Zero Data Retention (ZDR) privacy tier in [ai-os-models.md](ai-os-models.md); deterministic secret scanning blocks egress if any secret pattern appears (**Secrets** tier = local-only).
- **Storage and sync:** `Library/` is a folder in Google Drive, so it is not tied to any computer. Drive is the master. Obsidian opens that folder as a vault through Drive for desktop. No paid Obsidian Sync. Kura reads and writes it as a normal directory, so iCloud, Dropbox or a local disk work the same.
- **No `.git` inside the Drive-synced vault:** Drive syncs file-by-file and corrupts live `.git` internals. The vault uses **no live `.git` repository**. History and auditability come from `_meta/audit.jsonl` (append-only) plus `restic` snapshots.
- **Models:** Perplexity Decider V1.3 / Flash (or `liquid/d1.3-ultra`) through OpenRouter with ZDR enabled for judgment calls. It returns structured decisions and cannot write prose, making "never invents" structural. Because single-provider deciders can go offline, Kura uses the schema-constrained Tier 2 fallback defined in [ai-os-models.md](ai-os-models.md), behind one swappable interface (with an optional local fallback).
- **Provenance:** every package records which model and surface made it. Search-backed chat content is stored as found, not as verified.

## Storage, versioning and growth

**Layout.** `Library/` is the Drive folder and the Obsidian vault. Everything lands in `Inbox/` first (including AI OS session logs in `Inbox/sessions/`, see [ai-os.md](ai-os.md)) and the Librarian files it. Pictures sit in an `_img/` subfolder beside their note. Rename or move notes only inside Obsidian (automatic link updates on) or through the Librarian.

**What belongs in it.** Markdown notes, PDFs, images, small code snippets and AI packages. Not videos, project source code, large code files or build outputs: those stay in their own repos or storage, and a note links to them. This keeps the library to a few GB at most.

**Audit log + Versioning (no `.git`, no Drive-synced restic repo).**
- **Audit log:** every Librarian filing, move, or undo appends one JSON line to `Library/_meta/audit.jsonl` (timestamp, entry ID, `content_sha256`, destination path, outgoing links added, package model/surface, judgment model + confidence). This gives instant `kura log` reviewability without a `.git` folder.
- **Snapshots (`restic`):** `restic` snapshots `Library/` daily and after each Librarian run (encrypted, deduplicated, covers every file type). The CLI wraps it as `kura snap`, `kura log` and `kura restore <path> [date]`.
- **Backup target (avoiding Drive sync corruption):** **never point `restic` at a local Drive-for-desktop synced folder**, because background file-by-file sync races restic's lock, index and pack files and can corrupt the repository. Use one of two safe topologies:
  1. **Direct remote backend (recommended):** `restic -r rclone:gdrive:Library-Backup` so `restic` writes directly to Google Drive via `rclone` with proper repository locking and atomic uploads.
  2. **Local repo + post-backup mirror:** run `restic` against a local directory outside Drive (e.g. `~/.kura/backup/` or an external drive) and mirror it cleanly to `gdrive:Library-Backup` via `rclone sync` only after `restic backup` completes.

Expect the backup to be roughly the size of the library plus 10–30% for history. An extra external-disk copy can be added later with one command.

**Index and database (later).** Files stay the truth; any index is a disposable cache that can be deleted and rebuilt from the vault (planned: SQLite FTS5 behind `kura search`). Every note carries the locked YAML frontmatter below so both a future index and the [AI OS Context Backend](ai-os.md) can read the vault immediately without migrations.

**First steps (no code).**

1. In Drive, create `Library/` (with `Inbox/`, `Inbox/sessions/` and `_meta/`). Drive for desktop is set up on the Mac.
2. Open `Library/` in Obsidian. Set attachments to "in subfolder under current folder" (`_img`) and turn on automatic link updates and the core Backlinks plugin.
3. Configure `rclone` remote `gdrive:` and run one test snapshot with `restic -r rclone:gdrive:Library-Backup backup <Library>`, then restore one file to prove it works.
4. Run the knowledge-package prompt in one real AI chat and save the package into `Inbox/`.
5. Only then build the Librarian (`kura hitsu add`).

## Vault YAML frontmatter schema (locked for v1)

Locked early because the [AI OS Context Backend](ai-os.md) and future SQLite FTS index read these fields directly. Additive fields may be added later; existing keys stay stable within `schema_version: 1`.

```yaml
---
schema_version: 1
id: 2026-12-07-103000-kura-librarian
room: hitsu                         # hitsu | kagami | kioku | session
title: "Kura Librarian design notes"
created_at: 2026-12-07T10:30:00Z    # original chat/capture timestamp (UTC)
filed_at: 2026-12-07T10:34:12Z      # when Kura filed it (UTC)
source_model: gemini-3.8-pro        # model that produced the chat/package
source_surface: gemini-web          # claude-code | claude-web | gemini-web | antigravity | manual
content_sha256: "e3b0c442..."       # canonical hash of raw summary+transcript+assets before link rewriting
status: filed                       # filed | inbox-review | archived
tags: [kura, architecture]
see_also:
  - "[[2026-12-01-ai-os-foundation]]"
supersedes: []
missing_assets: []                  # populated if manifest flagged any missing media
---
```

## Approaches considered

B was picked: a deterministic pipeline where code does all I/O, validation, security checks and writing, and a model makes only closed-set judgment calls.

| | A. Agent with instructions | B. Pipeline + model for judgment | C. Always-on cloud service |
|---|---|---|---|
| How it works | `kura hitsu add` starts an agent session that follows a rulebook and writes notes | Code unzips, validates, scans secrets, deduplicates, writes, audits and snapshots; a model only picks locations and related notes | A hosted service watches an intake folder and keeps a database or embedding index |
| Strength | Fastest to build; rules live in markdown | Predictable, cheap, testable; cannot invent text | Most convenient |
| Weakness | Less predictable; high token cost; requires a chat model | More code up front; rules and schema must settle first | Most infrastructure; runs unseen; hard to debug; overkill for now |
| Verdict | Rejected: needs a prose-capable model | **Chosen** | Deferred |

## Decisions made

**Names**

| Room | Name | Meaning | Command |
|---|---|---|---|
| Umbrella | Kura (蔵) | storehouse | `kura`, the single entry point |
| Knowledge base | Zuihitsu (随筆) | loose personal writing, "following the brush" | `kura hitsu` |
| Journal | Kagami (鏡) | mirror | `kura kagami` |
| AI memory | Kioku (記憶) | memory | `kura kioku` |

**The Librarian** only sorts, organizes and retrieves. It never writes, rewrites or improves content.

**One-way linking only.** When the Librarian links a new note to related existing notes (`see_also` / `supersedes`), it writes outgoing `[[wikilinks]]` strictly inside the **new note** (frontmatter + footer). Existing notes are **never edited** to add backlinks — Obsidian's built-in Backlinks pane resolves incoming links automatically with zero risk to existing content.

**The package.** At the end of a chat you have the chat model produce a package of three parts and hand it to the Librarian:

```text
entry-YYYY-MM-DD-topic/
  summary.md      structured end result, written by the chat model
  transcript.md   full chat; media shown as placeholders
  assets/         files worth keeping (screenshots, saved media)
  manifest.json   every media item with a status; model, surface, date
```

- Manifest status is one of **included**, **link-only** or **missing**. The Librarian flags anything missing in `missing_assets`, so a gap never looks like a complete entry.
- Default to `link-only` for search results. Keep a file only when you would miss it.
- The summary describes each screenshot in words, so retrieval works even if the file is lost.

**Prompts.** One core prompt per entry type (knowledge, journal, memory). Each says: if you can create files, produce the package folder; otherwise output one text block in the same format. Prompts live in Kura as plain data files. Only the knowledge prompt is in scope for v1.

**Librarian v1 pipeline**

1. **Safe unpack:** `kura hitsu add package.zip` inspects the archive *before* extracting a single byte into a scratch directory. Rejects zip-slip (`..` or absolute paths), symlinks/hardlinks/special files, unexpected file counts (> 500), uncompressed size > 200 MB, or zip-bomb expansion ratio (> 100×).
2. **Structure validation:** verify required parts (`summary.md`, `transcript.md`, `manifest.json`), manifest consistency, and that every `included` asset matches its placeholder.
3. **Deterministic secret scan:** scan all text files in the package with deterministic secret patterns + high-entropy token checks (API keys, private keys, JWTs, OAuth tokens, passwords). On match, **halt immediately** before any cloud model call or vault write, report redacted locations, and exit `3` (verification failed).
4. **Canonical content hash & deduplication:** compute `content_sha256` over the canonical raw `summary.md` + `transcript.md` + sorted asset hashes (before any asset path rewriting). If an entry with the same `content_sha256` already exists in the vault, reject as an exact duplicate without writing. Near-duplicates are never merged; they are linked in step 6.
5. **Prompt-injection quarantine & judgment:** strip/quarantine instruction-like patterns from untrusted transcript/summary excerpts, pass bounded metadata and folder/note candidate lists inside strict data delimiters to the ZDR judgment model (with schema-constrained Tier 2 fallback per [ai-os-models.md](ai-os-models.md)). Model selects target folder and related note IDs strictly from the supplied closed lists. Low confidence falls back to `Inbox/` (one-shot) or prompts the user (shell).
6. **Write with exact verbatim semantics:** copy included assets into `<target-folder>/_img/<entry-id>-<filename>`. Write the new note with locked YAML frontmatter, the raw `summary.md` and `transcript.md` bodies, and an outgoing `## Links` footer (one-way links only; existing notes are never touched). The **only** permitted edit inside the body text is rewriting relative package asset paths (`assets/<file>`) to the filed `_img/<entry-id>-<file>` paths.
7. **Verbatim verification:** strip frontmatter and footer, normalize rewritten `_img/<entry-id>-` paths back to `assets/`, and verify byte-for-byte equality of every input text block against the original package. If anything differs, abort, clean up the temp file, and exit `3`.
8. **Audit & snapshot:** atomically place the final file (`rename(2)`), append one record to `Library/_meta/audit.jsonl`, and trigger an incremental `restic` snapshot (if enabled).

## Command-line interface

One command, `kura`, in two modes sharing the exact same parser (`hitsu`, `kagami` and `kioku` are subcommands, not separate binaries). Follows flags and exit codes in [../CONVENTIONS.md](../CONVENTIONS.md):

```text
$ kura                         # opens the interactive shell
kura> hitsu add package.zip    # same commands, no "kura" prefix
kura> hitsu search "synthwave"
kura> exit

$ kura hitsu add package.zip   # one-shot: runs once, no shell
```

- **Shell mode:** `kura` opens a shell (`kura>`) with tab completion, history, `help` and `exit`.
- **One-shot mode:** `kura <room> <command> ...` runs once and exits — the mode for scripts and AI agents.
- **One rule:** the shell is a thin loop around the one-shot parser. Nothing is shell-only.
- **Agent-safe one-shot:** never prompts, returns standard exit codes (`0, 1, 2, 3, 4, 69`), supports `--json`, accepts a path or stdin, and supports `-n` / `--dry-run` (shows where an entry would be filed and why without writing).
- **Low-confidence placement:** in shell mode it asks (accept folder, pick another, or send to `Inbox/`); in one-shot mode it files into `Inbox/` with `status: inbox-review` and reports that in output/JSON.
- **History commands:** `kura snap`, `kura log` (reads `_meta/audit.jsonl`), `kura restore <path> [date]`.

## Later rooms and open questions

None of this is built in v1.

**Kagami (journal).** Agent-readable by default, since agents help with your personal life. Keys, passwords and admin documents never enter it (enforced by the same secret scanner). Own design later.

**Kioku (AI memory) and the pattern recognizer.** The recognizer belongs here, not in the Librarian. It reads the journal, spots preferences, checks recency, and proposes memory updates:
- Tag each memory entry as `stated`, `observed`, or `inferred`.
- Link every entry to its journal source and date, with a recency check so stale preferences expire.
- Proposes; you approve, until trusted.
- Only preference-type facts flow into memory, never raw journal content.
- Extend the existing AI memory store rather than building a second one.

**Open questions**

- Phone access: Obsidian on mobile through Drive. To be tested once the vault exists.
- Retrieval: plain text search first (`kura hitsu search`, later SQLite FTS5). Whether embeddings are ever needed is decided after real usage.
- Exact folder taxonomy inside `Library/` (e.g. `Topics/`, `Lists/`, `Projects/`).
- A digest or insight tool that summarizes or analyzes notes is a separate, labeled tool, never part of the Librarian.

## Builder calls and open details

**Settled calls**

- Low-confidence one-shot filings land in `Inbox/` with `status: inbox-review`.
- Near-duplicates are linked one-way (`see_also` / `supersedes`), never merged.
- Single `kura` binary; no separate `hitsu` / `kagami` / `kioku` executables.
- Implementation language (Rust to match `kaika`/`miru`, or Python) decided at build start; Rust is preferred if sharing CLI/quarantine/scanner patterns with YZKR tools.

**Left to the builder**

- Exact folder taxonomy list passed to the decider.
- Confidence threshold and fallback model configuration fields.
- Final wording of the knowledge-package prompt (test once more in Gemini and Claude before freezing).

---

*Left out of this public copy: personal author byline and personal home-directory paths.*
