# kaika: frictionless installs (design, 2026-11-28)

Status: proposal. No code changes. Builds on PR #2 (Gemini decider, key lookup order); does not redo it.

## Goal

The most frictionless installer. The user says what they want ("set up Obsidian", "a Docker MCP server for Claude", "uBlock for Firefox"), not the steps. No bring-your-own-key for end users. Covers apps, CLI tools, browser and IDE extensions, plugins and local MCP servers.

## Verdict on "install Antigravity and use it as the engine"

Checked 2026-11-28. Sources at the end. "Unconfirmed" marks what I could not verify first-hand.

| Question | Finding |
|---|---|
| 1. Headless? | **Yes, technically.** `agy -p "<prompt>" --output-format json --json-schema <schema>` prints one JSON envelope (`status`, `response`, `structured_output`, `usage`). `--input-format stream-json` takes NDJSON on stdin. `--model` picks a model. Needs one earlier interactive login (headless without it exits "authentication required"). Tool actions needing approval are soft-denied unless pre-allowed via `permissions.allow`. |
| 2. Terms allow kaika to drive it? | **Almost certainly not on consumer plans.** Additional Terms: using "third party software, tools, or services to access the Service (e.g. using OpenClaw with Antigravity OAuth) is a breach", and can lead to account suspension. Google staff on the forum (2026-11): delegating to `agy -p` or `agy acp` from another harness is "not supported" under consumer plans; unattended or automatic background runs are not supported either; the supported path for tools is a Gemini API key or Gemini Enterprise. A shipped installer that spawns `agy` for every user is exactly that. Unconfirmed: the exact wording of the FAQ section staff cite (I read the forum thread and terms page through a summarizing scraper). Interactive use through an ACP-speaking editor is reported as fine, which does not cover kaika. |
| 3. Reaches `gemini-decision-1`? | **No evidence.** The headless docs list agent models only (gemini-4-*, gemini-3.x-flash/pro, orchestrators). `agy` is an agent harness; it does not expose the Decisions API's calibrated probabilities. The decider stays a separate path (the API in PR #2). Unconfirmed: whether any `agy models` slug maps to it. |
| 4. Quota per user? | Free Individual tier: unlimited tab/command, **a weekly agent quota with no published number**, metered by agent work (not prompts), "primarily determined to the degree we have capacity", cut several times since launch. Paid (Google AI Pro $19.99, Ultra $99.99 / $199.99) refreshes every 5 h under a weekly cap. CLI shares the IDE pool. Each user pays their own quota, so no cost to us, but the number is not predictable and an installer that burns it on routine decisions is a poor neighbor. |

**Conclusion:** do not make `agy` kaika's backend. Technically easy, but it breaks Google's terms for a distributed tool and risks users' Google accounts (forum reports of suspensions). Keep Antigravity as one of the *front doors* instead (see below).

Also earlier finding, unchanged: a kaika-hosted proxy or Google OAuth with our client bills **our** project quota, so neither is free at scale. Fallbacks only.

## Architecture

Principle: the model never writes commands. It picks among options kaika built, from evidence kaika fetched; kaika's deterministic code does the rest.

```
request ("obsidian", "ublock for firefox", "filesystem mcp for agy")
  1. resolve   deterministic: names, recipes, brew/cask/npm/uv/mas, target registry   (no model, no key)
  2. research  tool-using model: web search + fetch  -> candidate set with evidence    (only when 1 finds nothing or is ambiguous)
  3. decide    typed choice over the closed candidate list, calibrated probabilities  (gemini-decision-1; unsure -> flash -> ask user)
  4. plan      deterministic compile of the choice to steps from a fixed action vocabulary
  5. confirm   show plan + risk tier; ask per tier
  6. execute   existing runner; verify (signature, notarization, Team ID, checksum); record in manifest
```

- **Researcher** (new). Search/fetch tools, may call an LLM to read pages. Output is a list of `{target_type, name, source_url, evidence}`. It cannot execute anything and its text is untrusted (reuse `quarantine.rs`).
- **Decider** (exists). Closed options in, one option + probability out. A model is optional; the first goal is that step 1 settles most requests with no model at all (today ~9 in 10 vendor downloads).
- **Planner/executor** (exists, extend). Fixed vocabulary: `brew`, `cask`, `npm`, `uv`, `mas`, `download+verify+install`, `write_config(file, json_patch)`, `cli_extension(code --install-extension ...)`, `open_store_page`. No free-form shell.

## How the user gets "no key"

No free lunch: someone's quota pays for steps 2 and 3. Options, best first:

1. **Deterministic first (default, free, keyless).** Make steps 1 and 4 to 6 cover as much as possible; most users never hit a model.
2. **kaika as a tool inside the AI CLI the user already runs (MCP server + skill).** `kaika mcp` exposes `search`, `plan`, `install`, `verify`. The user's own CLI (Antigravity, Claude Code, Codex, Gemini CLI) plays researcher/decider on **their** quota, interactively, which is the supported way to extend those tools (`agy mcp add kaika -- kaika mcp`, `agy plugin install`). No key, no terms problem, no cost to us. Cost: needs a CLI; the harness model is a generalist decider, so kaika still verifies every artifact itself and caps what a tool call can do (tier rules below). If no CLI is present, kaika offers to install Antigravity (free tier, one Google login) as the front door. **Recommended.**
3. **Standalone `kaika do "..."` with a guided free key.** `kaika setup` opens aistudio.google.com/api-keys, takes the paste into the Keychain (PR #2). One extra step, once; per-user free quota; zero cost to us. For people who want the CLI without a harness.
4. **Hosted proxy (fallback).** A thin service with per-install rate limit and abuse controls; we pay. Only if usage justifies it; cheap per call (tiny choices) but unbounded in principle. Google OAuth with our client has the same billing issue.

Other CLIs (Claude Code etc.) lack a decider model, so they are used as in option 2: as the generalist harness, with kaika's own typed decider replaced by a plain "pick one of these keys" prompt plus the same acceptance rules (reject picks the evidence does not support, ask on doubt).

## Install targets

| Target | Mechanism | Notes / risk |
|---|---|---|
| CLI tools | brew, npm, uv (exists) | npm/uv: typosquat checks, min age and popularity |
| Mac apps | cask, vendor download + verify, App Store via `mas` (exists) | signature + notarization + Team ID |
| IDE extensions | `code`/`cursor`/`windsurf --install-extension <publisher.id>`; JetBrains `installPlugins` | publisher verification; per-IDE detection. Unconfirmed: current flags per IDE |
| Browser extensions | Hardest. Chrome blocks silent external installs; managed-policy force-install needs admin and marks the browser "managed". Firefox has `policies.json`. Safari = App Store app extension. | Default: open the exact store page and say what to click; silent install only behind an explicit opt-in. Unconfirmed: current Chrome/Firefox policy behavior on macOS, needs a spike |
| Local MCP servers | install runtime if missing, then `write_config` to each client (Claude Desktop JSON, `claude mcp add`, `agy mcp add`, Cursor `~/.cursor/mcp.json`) | highest risk: an MCP server is code with tool access. Show command, env vars, and what it can reach |
| AI CLI plugins/skills | `agy plugin install`, Claude Code plugin install | same trust as MCP |
| Shell/Dev env | fonts, shell plugins, runtimes (node, python) | via brew; touching rc files needs a diff + backup |

## Safety and confirmation

Risk tiers, shown in the plan; `-y` never exceeds tier 2.

- **T0 read-only** (search, info, plan): no prompt.
- **T1 user-scope, easily reversed** (brew formula, npm/uv tool, IDE extension from a verified publisher): one confirm showing exact steps.
- **T2 apps** (cask or vendor download): confirm plus signature, notarization, Team ID, checksum, as today.
- **T3 privileged or persistent** (sudo, system/kernel extensions, login items, launch agents, `curl | sh`, any rc-file edit, browser extension with broad permissions, any MCP server, force-install policies): always an interactive confirm with the literal commands and the diff of every file touched. No `-y`. Refuse when there is no terminal (exit 4, as today); a harness-driven call (option 2) must hand the plan to the human, never self-approve.

Rules for every tier: model output is never executed; planner emits only the fixed vocabulary; web text is quarantined; every change recorded in the manifest with an undo; unknown publisher or low reputation downgrades to "ask"; the model's pick is accepted only if the decider's threshold and the verification both pass.

## Build order (each a small PR)

1. `kaika mcp`: expose `search/plan/install/verify` over stdio, with tier gating. Test with `agy mcp add` and Claude Code.
2. Researcher: web search + fetch candidates for unknown targets; reuse quarantine and the decider.
3. Target registry: IDE extension and MCP-server targets with `write_config`, manifest undo.
4. Front-door bootstrap: detect AI CLIs; if none, offer Antigravity install and register kaika's MCP.
5. Browser-extension spike (policy behavior), then decide how far to go.
6. Only if needed: hosted proxy.

## Open decisions

- Is option 2 (kaika inside the user's AI CLI) acceptable as the "no key" answer, with option 3 as the standalone mode? Recommended: yes.
- Browser extensions: guided store page by default, silent policy install opt-in only?
- Does a first-party exemption exist for a signed, registered integration? Worth asking on the Antigravity forum before relying on any `agy` spawn at all.

## Sources

- Antigravity headless docs: https://antigravity.google/docs/cli/headless
- Antigravity Additional Terms: https://antigravity.google/terms
- Forum, policy clarification (Oct 2026): https://discuss.ai.google.dev/t/policy-clarification-private-monitoring-app-using-official-antigravity-cli-and-subscription-quota/190756
- Forum, headless usage clarification (Nov 2026, staff replies): https://discuss.ai.google.dev/t/clarifying-headless-agy-cli-usage-with-gemini-subs-not-api/203835
- agy flags, MCP, plugins: https://computingforgeeks.com/antigravity-cli-cheat-sheet/
- Pricing and quota: https://www.cloudzero.com/blog/google-antigravity-pricing/
