# Kura: Librarian v1 design

Nov 22, 2026 (copied into the repo 2026-11-29; this copy is now the main version)

## Intent and why

Kura is a private, agent-readable home for everything you find interesting, so you can finally answer "do I have this written down?" Today your ideas live in your head, in chats across several AI providers and in scattered files, with no structure and no way to search them.

Kura has three rooms, built one at a time:

- **Zuihitsu (随筆)**, the knowledge base: research, watch and anime lists, project ideas and workstation plans. Subcommand of kura: `hitsu`.
- **Kagami (鏡)**, the journal: day-to-day life, memories and personal context.
- **Kioku (記憶)**, provider-independent AI memory, so no single provider holds yours.

This document designs version 1 of Kura itself: the kura command with its shell and one-shot modes, and the Librarian. Only one room ships in v1, Zuihitsu. The vault holds knowledge, not truth: it stores what you found interesting, not verified fact. Kura sits outside the YZKR family on purpose.

**Built for others later.** Kura is meant to become an app and CLI (with a TUI) that other people can use, like kaika. It is built for you first, but nothing personal is hard-coded: paths, model and snapshot location come from a config file, and prompts and rules are plain data files.

## Goals, non-goals, anti-goals

Version 1 succeeds if you can hand over a finished chat and later find it again without effort.

**Goals**

- One searchable place for research, lists and ideas, readable by you and by AI agents.
- Near-zero friction to add things: you give a package, and the Librarian files it.
- Duplicates caught, related notes linked, nothing lost.

**Non-goals for v1**

- The journal (Kagami) and AI memory (Kioku), including the pattern recognizer. Each gets its own design later.
- Phone access decisions and any always-on cloud service. (Drive is the master store from v1.)
- A database or embedding index. Plain files and text search come first.

**Anti-goals (a failure even if it technically works)**

- The Librarian rewrites, summarizes or "improves" your content.
- Notes get changed behind your back, with no way to see or undo it.
- Capturing something feels like paperwork, so you stop doing it.
- The vault is treated as a source of truth rather than a record of what you found.

## Constraints

Keep it simple: plain files in a Google Drive folder (the master), restic snapshots for history, one workstation to run it, and one model for judgment.

- **Privacy means private from people in your life,** not from AI providers. Agents may read everything in Kura. Keys, passwords and admin documents stay out entirely, in the `np` vault, reached only through bounded MCP calls.
- **Storage and sync:** the library is a folder in Google Drive, so it is not tied to any computer. Drive is the master. Obsidian opens that folder as a vault through Drive for desktop. No paid Obsidian Sync. Kura reads and writes it as a normal directory, so iCloud, Dropbox or a local disk would work the same. If a Google plan ever lapses, the vault is plain files that can be copied anywhere.
- **Never keep a live `.git` folder inside a Drive-synced folder.** Drive syncs file by file and can corrupt a repo.
- **Models:** Perplexity Decider V1.3 (or Flash) through OpenRouter's Decisions API for judgment calls. It returns structured decisions and cannot write prose, which fits the rule that the Librarian never invents. It is free but rate limited, served by one provider, and not available through EU in-region routing. The model must be swappable behind one interface, with a local model as fallback.
- **Provenance:** every package records which model and surface made it. Search-backed chat content is stored as found, not as verified.

## Storage, versioning and growth

**Layout.** `Library/` is the Drive folder and the Obsidian vault. Everything lands in `Inbox/` first and the Librarian files it. Pictures sit in an `_img/` subfolder beside their note. Rename or move notes only inside Obsidian (automatic link updates on) or through the Librarian.

**What belongs in it.** Markdown notes, PDFs, images, small code snippets and AI packages. Not videos, project source code, large code files or build outputs: those stay in their own repos or storage, and a note links to them. This keeps the library to a few GB at most.

**Versioning.** `restic` snapshots `Library/` daily and after each Librarian run. It is encrypted, deduplicated and works for every file type. The CLI wraps it as `kura snap`, `kura log` and `kura restore <path> [date]`. A custom versioning engine is not built, because it would mostly rebuild restic. Plain git history for the text files is optional on top.

**Where snapshots live.** In a separate Drive folder, `Library-Backup/`, next to `Library/` and never inside it or the vault. Only one machine writes to it, and restic does not run while Drive is still syncing. Trade-off: the library and its history share one Google account, so an extra copy on an external disk can be added later with one command. Expect the backup to be about the size of the library plus 10 to 30 percent for history.

**Index and database (later).** Files stay the truth; any index is a disposable cache that can be deleted and rebuilt from the vault. The planned engine is SQLite with full-text search, behind a `kura search` command. A shared index with permissions and several writers is a separate design for when teams use Kura. Until then, every note and package carries stable metadata (id, date, source, tags) so an index can be built later without changing the vault.

**Rules for others to use it later.** No personal paths or names in code; the model is swappable behind one interface; prompts and rules are data files; the vault format is documented; one binary, one entry point.

**First steps (no code).**

1. In Drive, create `Library/` (with `Inbox/` and `_meta/`) and `Library-Backup/`. Drive for desktop is set up on the Mac.
2. Open `Library/` in Obsidian. Set attachments to "in subfolder under current folder" (`_img`) and turn on automatic link updates.
3. Run the knowledge-package prompt in one real AI chat and save the package into `Inbox/`.
4. Run one restic snapshot of `Library/` into `Library-Backup/` and restore one file to prove it works.
5. Only then build the Librarian (`kura hitsu add`).

## Approaches considered

B was picked: a pipeline where code does the mechanical work and a model makes only the judgment calls.

| | A. Agent with instructions | B. Pipeline + model for judgment | C. Always-on cloud service |
|---|---|---|---|
| How it works | `kura hitsu add` starts an agent session in the repo that follows a rulebook, files notes and commits | Code unzips, validates, de-duplicates, writes and commits; a model only picks locations and relations | A hosted service watches an intake folder and keeps a database or embedding index |
| Strength | Fastest to build; rules live in markdown | Predictable, cheap, testable; cannot invent text | Most convenient |
| Weakness | Less predictable; a model call per entry; changes reviewed only via git diff | More code up front; rules must settle first | Most infrastructure; runs unseen; hard to debug; overkill for now |
| Verdict | Rejected: needs a chat-capable model, which the judgment model is not | **Chosen** | Deferred |

Why B: the decider returns structured decisions and cannot generate prose, so "never invents or rewrites" is structural rather than a matter of instructions. A tiny verbatim check in code backs it up. If the rules later prove too rigid, parts of A can sit inside B.

## Decisions made

**Names**

| Room | Name | Meaning | Command |
|---|---|---|---|
| Umbrella | Kura (蔵) | storehouse | `kura`, the single entry point |
| Knowledge base | Zuihitsu (随筆) | loose personal writing, "following the brush" | `kura hitsu` |
| Journal | Kagami (鏡) | mirror | `kura kagami` |
| AI memory | Kioku (記憶) | memory | `kura kioku` |

**The Librarian** only sorts, organizes and retrieves. It never writes, rewrites or improves content. It places text where it belongs and puts it in order without changing the wording. You give it an entry; it does not take dictation.

**The package.** At the end of a chat you have the chat model produce a package of three parts and hand it to the Librarian. A test in Gemini search produced a working zip with the transcript and one screenshot, so capable surfaces can make real packages.

```text
entry-YYYY-MM-DD-topic/
  summary.md      structured end result, written by the chat model
  transcript.md   full chat; media shown as placeholders
  assets/         files worth keeping (screenshots, saved media)
  manifest        every media item with a status; model, surface, date
```

- Manifest status is one of **included**, **link-only** or **missing**. The Librarian flags anything missing, so a gap never looks like a complete entry.
- Default to link-only for search results. Keep a file only when you would miss it. Screenshots go to a capture folder inside Kura so they are findable by timestamp.
- The summary describes each screenshot in words, so retrieval works even if the file is lost.
- The first test also showed what the prompt must fix: add the summary and manifest, use one placeholder style, and end the transcript cleanly at the packaging request.

**Prompts.** One core prompt per entry type (knowledge, journal, memory). Each says: if you can create files, produce the package folder; otherwise output one text block in the same format. The prompts live in Kura, versioned in git. Only the knowledge prompt is in scope for v1.

**Librarian v1 pipeline**

1. `kura hitsu add package.zip` unpacks the package into a scratch folder.
2. Code validates it: required parts present, manifest consistent, assets match placeholders.
3. Code checks for an exact duplicate by content hash.
4. The model picks the folder and position and proposes related notes, as choices from lists the code supplies.
5. Code writes the text verbatim, adds links and "see also" or "supersedes" marks, and never edits the content of an existing note.
6. A verbatim check confirms every block of input text appears unchanged in the output.
7. Code commits to git with a clear message, so every change can be reviewed and undone.

## Command-line interface

You work through one command, `kura`, in two modes that run exactly the same commands. `hitsu`, `kagami` and `kioku` are subcommands, not separate programs.

```text
$ kura                         # opens the shell
kura> hitsu add package.zip    # same commands, no "kura" prefix
kura> kioku add ...
kura> exit

$ kura hitsu add package.zip   # one-shot: runs once, no shell
```

- **Shell mode:** `kura` opens a shell with the prompt `kura>`. It has tab completion, history, `help` and `exit`.
- **One-shot mode:** `kura <room> <command> ...` runs once and exits. It is the mode for scripts and AI agents.
- **One rule:** the shell is a loop around the one-shot parser. Every command works identically in both, and nothing is shell-only.
- **Agent-safe one-shot:** it never prompts, returns clear exit codes, takes `--json` for machine-readable output, and accepts a path or stdin as input. `add` also takes `--dry-run`, which shows where an entry would be filed and why without writing anything.
- **Low-confidence placement depends on the mode.** In the shell it asks you: accept the suggested folder, pick another, or send to `inbox/`. In one-shot mode it never asks: the entry goes to `inbox/` and the result says so, so an agent can report it back to you.
- **Commands beyond `add`** (search and show, for example) follow the same pattern and are left to the builder.

## Later rooms and open questions

None of this is built in v1. These are the decisions already made for later, and what is still open.

**Kagami (journal).** Agent-readable by default, since agents help with your personal life. Keys, passwords and admin documents never enter it. Own design later.

**Kioku (AI memory) and the pattern recognizer.** The recognizer belongs here, not in the Librarian. It reads the journal, spots preferences, checks they are recent, and proposes memory updates. Guardrails agreed in principle:

- Tag each memory entry as stated by you, observed, or inferred.
- Link every entry to its journal source and date, with a recency check so stale preferences expire.
- It proposes; you approve, until you trust it.
- Only preference-type facts flow into memory, never raw journal content.
- Extend the existing AI memory store rather than building a second one.

**Open questions**

- Phone access: Obsidian on the phone through Drive. To be tested once the vault exists.
- Retrieval: "do I have this written down?" needs text search first. Whether embeddings are ever needed is decided after you have real entries.
- Large binaries: settled by Drive as master. Media lives in the vault next to its note (in an `_img/` subfolder) and is versioned by restic, so Git LFS is not needed.
- The exact folder layout and note format of the vault.
- A digest or insight tool that summarizes or analyzes your notes is a separate, labeled tool, not part of the Librarian.

## Left to the builder, and calls made

The following minor questions were settled while reading this as the builder would. Check the calls below; everything else here is yours.

**Calls, not yet agreed**

- **Low-confidence placement goes to a holding folder.** In one-shot mode, when the model's confidence is below a threshold, the entry lands in `inbox/` and is flagged for you rather than guessed into place.
- **Near-duplicates are linked, not merged.** Only exact duplicates (same content hash) are rejected. Similar entries get "see also" or "supersedes" marks and are never combined.
- **Shortcuts:** no separate `hitsu`, `kagami` or `kioku` programs. Only `kura` is installed, and aliases can be added later.
- **Language and tooling** (for example Python) are left to the builder, to match what you already run.
- **Verbatim check:** compare normalized text blocks, ignoring whitespace and Markdown link-wrapping, and fail the run if any block of input text is missing or altered.
- **One git commit per entry,** with the package's model and surface in the commit message.

**Left to the builder**

- The folder layout, note frontmatter and the lists of locations given to the model.
- The request format for the decider API (not reviewed here).
- The confidence threshold, and how a swap to a fallback model is configured.
- The wording of the knowledge-package prompt, to be tested once more in Gemini and in Claude.ai.

**Out of scope:** everything under "Non-goals for v1" above.

---

*Left out of this public copy: the author byline (a personal name and mention) and the user's personal home-directory path for the AI memory store. Snapshot location follows the later decision (`Library-Backup/` in Drive, instead of the original external disk or bucket).*
