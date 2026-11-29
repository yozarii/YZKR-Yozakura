# kaika: frictionless installs (design, 2026-11-29)

Status: proposal. No code changes. Builds on PR #2 (Gemini decider, key lookup order); does not redo it.

## Goal

Throw something in, get the installed thing out. No steps from the user. Four inputs:

| # | Input | Examples | Works without AI? | Needs researcher/decider when |
|---|---|---|---|---|
| 1 | **App name** | `obsidian`, `chome`, `Sublime Merge` | **Yes, almost always.** brew/cask/npm/uv/mas, recipes, Wikidata, GitHub, scored downloads (exists; ~9 in 10 vendor downloads settle with no model) | several plausible vendor sites or downloads, no backend carries it |
| 2 | **Plugin name or free-form query** | `sine mod mgr`, `nordpass browser ext`, `gmail claude code` | **Partly.** Split the query into product + host + kind with word lists and an alias table (hosts: claude code, cursor, vscode, zen, chrome...; kinds: ext, plugin, mod, mcp, skill), then search the matching registry by name. Fuzzy name search is deterministic | the product name is vague or abbreviated, several registries or results fit, or nothing in a registry matches and the open web must be searched (e.g. "gmail claude code" = a Gmail MCP server or plugin; which one?) |
| 3 | **Extension** (AI skills, IDE extensions, browser extensions) | `ms-python.python` for VS Code, a `SKILL.md` repo for Claude Code or agy | **Yes once the source is known**: marketplace APIs (VS Marketplace / Open VSX), `code --install-extension`, copy a skill folder to the host's skills dir, `agy plugin install` | picking the right one among look-alikes; judging a skill or extension's trustworthiness |
| 4 | **Follow instructions from a page** (site, GitHub README, docs) | `kaika from https://github.com/x/y` | **Only the easy part.** Deterministic parser for fenced code blocks with known install commands (`brew install`, `npm i -g`, `uv tool install`, `cargo install`, releases with a macOS asset) | prose steps, multi-step flows, platform branches, anything not in the fixed action vocabulary |

Rule for all four: the model reads and chooses; kaika's own code acts. A model never emits a command that runs.

## The key decision (decided 2026-11-29)

**One guided, free Gemini key is acceptable friction.** It is one time, per user, costs nothing, and no one installs thousands of things a day, so a user's own free quota is far more than enough. This replaces "no key at all" as the goal.

Order of use, first that applies:

1. **No AI** (default, always tried first). Covers inputs 1 and 3 and the easy parts of 2 and 4. Most runs end here and never need a key.
2. **Guided free Gemini key (main AI path).** First time a model is needed, `kaika setup`:
   1. opens `https://aistudio.google.com/api-keys` in the default browser;
   2. prints one line: "Sign in with Google, click **Create API key** (top right), copy the key";
   3. takes the key at a hidden prompt and stores it in the macOS Keychain (already built in PR #2; lookup order env > `key_command` > Keychain > `~/.kaika/.env`);
   4. makes one cheap test call and says "ready", or says exactly what failed.
   The key list page shows the key and "Free tier" billing, so the user can see it is free. kaika should say so and never ask to set up billing. Optional polish: detect the clipboard holding a key-shaped string and offer to use it (no paste needed). The key's page layout may change; the instructions should name the URL and the button, not coordinates.
3. **Optional extras (never required):** Apple's on-device model (below) for users who want zero cloud calls and no key; kaika running as a tool inside the user's AI CLI (MCP), for people who live in one.
4. **Hosted proxy:** last resort only; it bills our quota. Not planned.

Privacy note for the doc and `kaika doctor`: free-tier Gemini requests may be used by Google to improve its products. Candidate texts are public page titles and file names, but input 4 sends README or page text; say so at setup, and let `KAIKA_MODELS=off` keep everything local.

## Apple on-device model (optional extra)

Checked 2026-11-29. "Unconfirmed" marks what I could not verify.

- **What it is.** The on-device language model behind Apple Intelligence, exposed as the Foundation Models framework (Swift; macOS 26+). WWDC26 adds a rebuilt on-device model with better reasoning and tool calling, and a `PrivateCloudComputeLanguageModel` (32k context, free for small App Store developers; not usable by kaika, which is not an App Store app).
- **Capability.** Small model, quality-limited: weak at arithmetic, code, complex reasoning and broad world knowledge, and tool choice is not guaranteed correct. Good at classification, extraction, short summaries, picking among options.
- **Context.** 4,096 tokens in the first release (macOS 26); WWDC26 sample shows 8,192 with token-counting APIs (iOS 26.4 and later). Pages must be chunked; fine for choosing among candidates and extracting steps, poor for reading a whole README at once.
- **Tool calling and structured output.** Both exist (`Tool` protocol; guided generation with `@Generable`, constrained to a schema so an enum of option keys works). kaika does not need model tool calling: its own code does search and fetch. Unconfirmed: calibrated probabilities like the Gemini decider's. Without them, use agreement checks (ask twice with reversed options, as the local model path does) and ask the user on disagreement.
- **Access from kaika (Rust).** A small Swift helper binary linking FoundationModels (macOS 26+; no Swift toolchain needed to run), or the new `fm` CLI (`fm respond`, `fm schema`; reported for macOS 27 and shipped with the OS; Unconfirmed: runs without Xcode, exact flags, since sources are third-party recaps). The Python SDK reportedly needs Xcode, so not for end users.
- **Which Macs and OS.** Apple silicon (M1 or later), macOS 26 or newer, Apple Intelligence on, model downloaded, supported language and region. Intel Macs are out; kaika is already Apple-silicon only. Unconfirmed: exact minimum macOS for the rebuilt model (reports say 27).
- **Role.** Decider for closed-option picks and first-pass extractor for input 4; never the researcher. Same acceptance rules as any model: unsure or "none of these" means ask the user.
- **Next step (low priority now that a free key is acceptable).** Spike a Swift helper over `corpus/discovery.json`, compare against `gemini-decision-1` and the local H2O model.

## Antigravity as the engine: ruled out

Checked 2026-11-28 (unchanged).

| Question | Finding |
|---|---|
| Headless? | **Yes.** `agy -p "<prompt>" --output-format json --json-schema <schema>`; needs one earlier interactive login; unapproved tool actions are soft-denied. |
| Terms allow kaika to drive it? | **Almost certainly not on consumer plans.** Terms: using "third party software, tools, or services to access the Service (e.g. using OpenClaw with Antigravity OAuth) is a breach"; staff on the forum say delegating to `agy -p` or `agy acp` from another harness is unsupported and unattended runs are unsupported; the supported path for tools is a Gemini API key. Unconfirmed: the FAQ section staff cite (read via a summarizing scraper). |
| Reaches `gemini-decision-1`? | No evidence; headless docs list agent models only. |
| Quota per user? | Free tier: weekly agent quota, no published figure, metered by agent work, cut several times. Paid via Google AI plans ($19.99 Pro and up). |

**Conclusion:** do not spawn `agy` as kaika's backend. The Gemini API key path (the one Google says to use) gives the same result with clear terms.

## Architecture

```
input (app | query | extension | page URL)
  1. parse     deterministic: classify input, split queries into product/host/kind
  2. resolve   deterministic: backends, recipes, registries (VS Marketplace, Open VSX, Chrome/AMO, npm, MCP registries, GitHub)
  3. research  only if 2 is empty/ambiguous: web search + fetch -> candidates with evidence  (model reads pages)
  4. decide    typed choice over the closed candidate list; unsure -> second opinion -> ask user
  5. plan      deterministic compile to the fixed action vocabulary; input 4: extracted steps are mapped, unmapped steps are shown verbatim and marked T3
  6. confirm   plan + risk tier
  7. execute   existing runner; verify; record in manifest with undo
```

Model layers, first available wins: none -> Gemini key (`gemini-decision-1`, then flash) -> Apple on-device (if enabled) -> local model (existing fallback) -> ask the user. Every layer sits behind the same quarantine and acceptance rules (`quarantine.rs`, thresholds). If a step needs a model and none is set up, kaika offers `kaika setup` instead of failing.

Action vocabulary: `brew`, `cask`, `npm`, `uv`, `mas`, `download+verify+install`, `write_config(file, json_patch)`, `cli_extension(code --install-extension ...)`, `copy_skill(dir)`, `open_store_page`. No free-form shell.

## Install targets

| Target | Mechanism | Notes |
|---|---|---|
| CLI tools | brew, npm, uv (exists) | typosquat checks, min age and popularity |
| Mac apps | cask, vendor download + verify, App Store via `mas` (exists) | signature + notarization + Team ID |
| IDE extensions | `code`/`cursor`/`windsurf --install-extension <publisher.id>`; JetBrains `installPlugins` | publisher verification. Unconfirmed: current flags per IDE |
| AI skills and plugins | copy skill folder to the host's skills dir; `agy plugin install`; Claude Code plugin install | same trust as MCP |
| Local MCP servers | install runtime if missing, then `write_config` to each client (Claude Desktop JSON, `claude mcp add`, `agy mcp add`, Cursor `~/.cursor/mcp.json`) | highest risk: code with tool access |
| Browser extensions | Hardest. Chrome blocks silent external installs; policy force-install needs admin and marks the browser "managed". Firefox has `policies.json`. Safari = App Store app extension. Mod managers (e.g. Sine for Zen, my reading of "sine mod mgr", unverified) install via their own flow. | Proposed default: open the exact store page and say what to click. Unconfirmed: current policy behavior on macOS; needs a spike |
| Shell/dev env | fonts, shell plugins, runtimes | rc-file edits need a diff + backup |

## Safety and confirmation

Tiers shown in the plan; `-y` never exceeds tier 2.

- **T0 read-only** (search, info, plan): no prompt.
- **T1 user-scope, reversible** (brew formula, npm/uv tool, IDE extension from a verified publisher, skill copy): one confirm with exact steps.
- **T2 apps** (cask, vendor download): confirm plus signature, notarization, Team ID, checksum.
- **T3 privileged or persistent** (sudo, system/kernel extensions, login items, launch agents, `curl | sh`, rc-file edits, broad-permission browser extensions, any MCP server, force-install policies, **any step from a page that is not in the vocabulary**): interactive confirm with literal commands and file diffs. No `-y`. No terminal means exit 4. A harness-driven call hands the plan to the human; it never self-approves.

For every tier: model output is never executed; web and README text is untrusted and quarantined (prompt-injection in a README is the main risk of input 4); each change goes in the manifest with an undo; unknown publisher or low reputation downgrades to "ask".

## Build order (each a small PR)

1. `kaika setup` guided key flow (open the keys page, instructions, hidden prompt, test call, clipboard detect). Small; builds on PR #2.
2. Input parser and registry resolvers for inputs 2 and 3 (deterministic, testable offline with stubs).
3. Input 4, deterministic part: README/page code-block parser into the action vocabulary; T3 for the rest.
4. Researcher (web search + fetch candidates) over the decider, for ambiguous queries and prose instructions.
5. Browser-extension spike (policy behavior), then decide how far to go.
6. Optional extras: `kaika mcp` for use inside AI CLIs; Apple on-device spike.

## Open decisions

- Browser extensions: open the store page with exact click instructions by default, silent policy install only on opt-in? (Still unanswered.)
- Should `kaika setup` run automatically the first time a model is needed, or only suggest it?

## Sources

- Apple, What's new in the Foundation Models framework (WWDC26): https://developer.apple.com/videos/play/wwdc2026/241/
- Apple, fm CLI and Python SDK session: https://developer.apple.com/videos/play/wwdc2026/334/
- fm CLI and SDK recap: https://chatforest.com/builders-log/apple-fm-cli-python-sdk-fm-serve-openai-compatible-psotu-wwdc-2026/
- Framework limits (4,096 tokens, weak areas): https://www.cloudspress.com/apple-foundation-models-framework-at-wwdc25-what-it-does-how-to-use-it-and-its-real-limits/
- Antigravity headless docs: https://antigravity.google/docs/cli/headless
- Antigravity Additional Terms: https://antigravity.google/terms
- Forum, policy clarification: https://discuss.ai.google.dev/t/policy-clarification-private-monitoring-app-using-official-antigravity-cli-and-subscription-quota/190756
- Forum, headless usage (staff replies): https://discuss.ai.google.dev/t/clarifying-headless-agy-cli-usage-with-gemini-subs-not-api/203835
- agy flags, MCP, plugins: https://computingforgeeks.com/antigravity-cli-cheat-sheet/
- Antigravity pricing and quota: https://www.cloudzero.com/blog/google-antigravity-pricing/
- Google AI Studio API keys page: https://aistudio.google.com/api-keys
