# kaika: frictionless installs (design, 2026-11-29)

Status: proposal. No code changes. Builds on PR #2 (Gemini decider, key lookup order); does not redo it. Scope: **macOS first**; other operating systems later (see "Other operating systems").

## Goal

Throw something in, get the installed thing out. The user does nothing but ask; kaika shows everything it does, Homebrew-style. Four inputs:

| # | Input | Examples | Works without AI? | Needs researcher/decider when |
|---|---|---|---|---|
| 1 | **App name** | `obsidian`, `chome`, `Sublime Merge` | **Yes, almost always.** brew/cask/npm/uv/mas, recipes, Wikidata, GitHub, scored downloads (exists; ~9 in 10 vendor downloads settle with no model) | several plausible vendor sites or downloads, no backend carries it |
| 2 | **Plugin name or free-form query** | `sine mod mgr`, `nordpass browser ext`, `gmail claude code` | **Partly.** Split the query into product + host + kind with word lists and an alias table (hosts: claude code, cursor, vscode, zen, chrome...; kinds: ext, plugin, mod, mcp, skill), then search the matching registry by name. Fuzzy name search is deterministic | the product name is vague or abbreviated, several registries or results fit, or nothing in a registry matches and the open web must be searched (e.g. "gmail claude code" = a Gmail MCP server or plugin; which one?) |
| 3 | **Extension** (AI skills, IDE extensions, browser extensions) | `ms-python.python` for VS Code, a `SKILL.md` repo for Claude Code or agy | **Yes once the source is known**: marketplace APIs (VS Marketplace / Open VSX), `code --install-extension`, copy a skill folder to the host's skills dir, `agy plugin install` | picking the right one among look-alikes; judging a skill or extension's trustworthiness |
| 4 | **Follow instructions from a page** (site, GitHub README, docs) | `kaika from https://github.com/x/y` | **Only the easy part.** Deterministic parser for fenced code blocks with known install commands (`brew install`, `npm i -g`, `uv tool install`, `cargo install`, releases with a macOS asset) | prose steps, multi-step flows, platform branches, anything not in the fixed action vocabulary |

Rule for all four: the model reads and chooses; kaika's own code acts. A model never emits a command that runs.

## "Actionless", and what stays visible (decided 2026-11-29)

"Silent" here means **actionless**: the user takes no action. It does not mean hidden. Every run prints Homebrew-style progress:

```
==> Resolving "nordpass browser ext"
    matched: NordPass (Chrome Web Store, id abc...), verified publisher
==> Plan
    1. write Chrome policy for NordPass            [T3, needs your OK once]
    2. verify the extension appears in Chrome
==> Installing NordPass for Google Chrome
==> Writing /Library/.../com.google.Chrome.plist
==> Verified: extension loaded
==> Summary: installed NordPass 5.x. Undo: kaika uninstall nordpass
```

Rules: always print the plan first (`-n` prints it and stops); print each step as it starts and its real output below it (`-v` for full); show progress bars for downloads; end with a summary and the undo command; never print secrets. Numbered `==>` steps match Homebrew so the output feels familiar. Failures name the step and what to do, and leave nothing half-installed (or say exactly what is).

**Is a confirmation still needed?** Yes for a small set of steps, but only once, not per install.
- Naming something is consent to install **that** (T1/T2): kaika runs without asking, as `brew install` does. The plan and progress are visible, and the manifest records an undo.
- A step that changes the machine beyond the named thing is not covered by naming it. Those are the T3 steps: `sudo`, Homebrew's own installer on first run, browser **force-install policies** (they put Chrome or Edge in "Managed by your organization" mode and are a persistent system change, the same mechanism malware uses), login items and launch agents, rc-file edits, any MCP server (code with tool access), and any step from a page that is not in the fixed vocabulary.
- For those, kaika asks **one** question the first time, in plain words with the exact files, and remembers the answer in `~/.kaika/kaika.toml` per kind of change ("manage Chrome through a policy file for browser extensions: yes/no"). After that, browser extensions are fully actionless. With no terminal and no remembered consent, kaika prints the plan and exits 4, as today. An MCP server or an out-of-vocabulary page step is **always** confirmed, since it changes with each target.

This keeps the experience actionless for the normal case and keeps the one irreversible-feeling surface (system policy) behind a one-time yes. Proposal; correct if you want even that one question removed.

## The key decision (decided 2026-11-29)

**One guided, free Gemini key is acceptable friction.** One time, per user, free, and no one installs thousands of things a day, so a user's own free quota is far more than enough.

Order of use, first that applies:

1. **No AI** (always tried first). Covers inputs 1 and 3 and the easy parts of 2 and 4. Most runs end here.
2. **Guided free Gemini key (main AI path).** When a model is first needed, `kaika setup` opens `https://aistudio.google.com/api-keys`, prints "Sign in with Google, click **Create API key** (top right), copy the key", takes the key at a hidden prompt into the macOS Keychain (built in PR #2; lookup env > `key_command` > Keychain > `~/.kaika/.env`), makes one test call and says "ready" or exactly what failed. The page shows the key with "Free tier"; kaika never asks for billing. Optional polish: offer a key-shaped string found on the clipboard. Name the URL and the button in instructions, not screen positions; the page may change.
3. **Optional extras, never required:** Apple's on-device model (below); kaika as a tool inside the user's AI CLI (`kaika mcp`).
4. **Hosted proxy:** last resort; bills our quota. Not planned.

Privacy: free-tier Gemini requests may be used by Google to improve its products. Candidate texts are public titles and file names, but input 4 sends README or page text. Say so at setup; `KAIKA_MODELS=off` keeps everything local.

## First run: `kaika setup` bootstraps the Mac (decided 2026-11-29)

On the very first run kaika starts setup by itself and installs what it needs, in the same `==>` style. It shows **one** consolidated plan and asks **once** (not per tool); with no terminal it prints the plan and exits 4. Homebrew's official installer uses a script and `sudo` (T3), so the plan says so literally.

macOS installs: Xcode Command Line Tools (Homebrew needs them), Homebrew, Node (for npm), `mas`, `uv`. Then it asks whether to also install **Python and pip** (default no). Recommendation: Python through `uv` (`uv python install`, `uv tool install`): isolated tools, no system-Python changes; plain `pip` only on request. `mas` still needs the user signed in to the App Store app; kaika never touches Apple ID credentials (as today). Then the guided Gemini key step.

## Other operating systems (later, separate builds)

Decided 2026-11-29: Linux and Windows wait until macOS is done. Each gets its **own kaika, same name, optimized for that OS**, not one cross-platform codebase. Consequences for the design:

- Share **data and specs**, not code: recipes and corpus, the action-vocabulary spec, the risk tiers, the output style, and the decision rules. Each OS build implements them with its own tools and paths.
- **Linux kaika** would bootstrap Homebrew on Linux and Node and `uv`, using the distro package manager (apt, dnf, pacman) for Homebrew's prerequisites, usually via `sudo`. Verification is checksums and GPG, since there is no notarization. Unconfirmed: per-distro prerequisite lists.
- **Windows kaika** would use **winget** (built into current Windows 10 and 11 as "App Installer") by default and as the only required manager; **Scoop** (per-user, no admin, CLI tools and portable apps) as an opt-in; **Chocolatey** (oldest, large community catalog, needs admin) only if a package exists nowhere else. Verification is Authenticode and hashes. Unconfirmed in this session: current catalog sizes and winget on Windows 10 LTSC.
- Python and pip are asked about on every OS, default no, with the `uv` recommendation.
- The language and structure of those builds is open (the Mac build is Rust); decide when macOS is finished.

## Browser extensions: actionless installs

In plan mode (`-n`) kaika changes nothing and lists the extension with its store page URL. The store page is also the fallback kaika opens when an actionless install is impossible. Confirmation rules are in the "Actionless" section above.

What each browser actually allows (checked 2026-11-29):

| Browser | Mechanism | Limits |
|---|---|---|
| **Chrome, Chromium, Brave, Edge** | Enterprise policy `ExtensionInstallForcelist` (macOS: `com.google.Chrome` / `com.microsoft.Edge` managed preferences, normally a configuration profile or MDM). Alternative: "external extension" JSON files that point at the Web Store | Browser then shows **"Managed by your organization"**. Policy needs admin rights and, on macOS, a managed-preferences profile; a plain user `defaults write` is not guaranteed to be honored (unconfirmed). Chrome is changing this for **unmanaged** machines: a Chromium change (under review as of 2026-08, no ship date) cancels policy-forced extensions that override search or the New Tab page; other forced extensions stay allowed. Unconfirmed whether external-extension JSON still enables without a user prompt in current Chrome. **Needs a spike on a real Mac.** |
| **Firefox** | `policies.json` with `ExtensionSettings` (`installation_mode`: `force_installed` or `normal_installed`; `install_url`) in `Firefox.app/Contents/Resources/distribution` | `force_installed` stops the user removing it; prefer `normal_installed`. Writing inside the app bundle may need admin or be blocked by macOS app protection (unconfirmed). Visible in `about:policies`. |
| **Zen** (Firefox-based) | Same policy mechanism; Zen mods (Sine) are not browser extensions and install through Zen's own mod flow | Unconfirmed: Zen's policy file location; spike |
| **Safari** | **No actionless path.** Extensions ship inside a macOS app (App Store or Developer ID) | kaika installs the app (cask or `mas`) and opens Safari Settings > Extensions; the user switches it on. The plan says so. |

Also: verify the store listing and publisher before writing anything; record the policy in the manifest with an undo (remove the entry; remove the file to clear the "managed" banner).

## Apple on-device model (optional extra)

Checked 2026-11-29. "Unconfirmed" marks what I could not verify.

- **What.** The model behind Apple Intelligence via the Foundation Models framework (Swift; macOS 26+). WWDC26 adds a rebuilt on-device model with better tool calling and a Private Cloud Compute model (32k context, free for small App Store developers; not usable by kaika).
- **Capability.** Small and quality-limited: weak at arithmetic, code, complex reasoning, world knowledge; tool choice not guaranteed correct. Fine for classification, extraction, short summaries, picking among options.
- **Context.** 4,096 tokens at first, 8,192 in newer builds. Pages must be chunked.
- **Tool calling and structured output.** Both exist (`Tool`, `@Generable` constrained to a schema, so an enum of option keys works). kaika does not need model tool calling. Unconfirmed: calibrated probabilities; use reversed-option agreement checks and ask the user on disagreement.
- **Access from Rust.** Small Swift helper linking FoundationModels, or the new `fm` CLI (`fm respond`, `fm schema`; reported for macOS 27; unconfirmed whether it runs without Xcode). The Python SDK reportedly needs Xcode.
- **Macs.** Apple silicon, macOS 26+, Apple Intelligence on, model downloaded, supported language and region. Unconfirmed: minimum macOS for the rebuilt model (reports say 27).
- **Role.** Decider and first-pass extractor, never the researcher. Low priority now that the free key is accepted.

## Antigravity as the engine: ruled out

Checked 2026-11-28 (unchanged).

| Question | Finding |
|---|---|
| Headless? | **Yes.** `agy -p "<prompt>" --output-format json --json-schema <schema>`; needs one earlier interactive login. |
| Terms allow kaika to drive it? | **Almost certainly not on consumer plans.** Terms: using "third party software, tools, or services to access the Service (e.g. using OpenClaw with Antigravity OAuth) is a breach"; staff say delegating to `agy -p` or `agy acp` from another harness is unsupported and unattended runs are unsupported; the supported path for tools is a Gemini API key. Unconfirmed: the FAQ section staff cite (read via a summarizing scraper). |
| Reaches `gemini-decision-1`? | No evidence; headless docs list agent models only. |
| Quota per user? | Free: weekly agent quota, no published figure, cut several times. Paid via Google AI plans. |

**Conclusion:** do not spawn `agy` as kaika's backend; the Gemini API key path (the one Google points tools to) has clear terms.

## Architecture

```
input (app | query | extension | page URL)
  1. parse     deterministic: classify input, split queries into product/host/kind
  2. resolve   deterministic: backends, recipes, registries (VS Marketplace, Open VSX, Chrome/AMO, npm, MCP registries, GitHub)
  3. research  only if 2 is empty/ambiguous: web search + fetch -> candidates with evidence  (model reads pages)
  4. decide    typed choice over the closed candidate list; unsure -> second opinion -> ask user
  5. plan      deterministic compile to the fixed action vocabulary; input 4: unmapped steps shown verbatim, marked T3
  6. show      print plan (==> style); ask only where consent is required and not yet remembered
  7. execute   existing runner, streamed ==> output; verify; record in manifest with undo
```

Model layers, first available wins: none -> Gemini key (`gemini-decision-1`, then flash) -> Apple on-device (if enabled) -> local model (existing fallback) -> ask the user. Each sits behind the same quarantine and acceptance rules. If a step needs a model and none is set up, kaika offers `kaika setup` instead of failing.

Action vocabulary: `brew`, `cask`, `npm`, `uv`, `mas`, `download+verify+install`, `write_config(file, json_patch)`, `browser_policy(browser, extension_id)`, `cli_extension(code --install-extension ...)`, `copy_skill(dir)`, `open_store_page`. No free-form shell.

## Install targets (macOS)

| Target | Mechanism | Notes |
|---|---|---|
| CLI tools | brew, npm, uv (exists) | typosquat checks, min age and popularity |
| Mac apps | cask, vendor download + verify, App Store via `mas` (exists) | signature + notarization + Team ID |
| IDE extensions | `code`/`cursor`/`windsurf --install-extension <publisher.id>`; JetBrains `installPlugins` | publisher verification. Unconfirmed: current flags per IDE |
| AI skills and plugins | copy skill folder to the host's skills dir; `agy plugin install`; Claude Code plugin install | same trust as MCP |
| Local MCP servers | install runtime if missing, then `write_config` to each client (Claude Desktop JSON, `claude mcp add`, `agy mcp add`, Cursor `~/.cursor/mcp.json`) | highest risk: code with tool access; always confirmed |
| Browser extensions | see the section above | actionless after one-time consent |
| Shell/dev env | fonts, shell plugins, runtimes | rc-file edits need a diff + backup |

## Safety tiers

- **T0 read-only** (search, info, plan): no prompt.
- **T1 user-scope, reversible** (brew formula, npm/uv tool, IDE extension from a verified publisher, skill copy): no prompt; plan and progress shown.
- **T2 apps** (cask, vendor download): no prompt; plus signature, notarization, Team ID, checksum.
- **T3 beyond the named thing** (see "Actionless"): one-time remembered consent per kind, except MCP servers and out-of-vocabulary page steps, which are always confirmed. No terminal and no consent: exit 4. A harness-driven call hands the plan to the human; it never self-approves.

For every tier: model output is never executed; web and README text is untrusted and quarantined (README prompt injection is the main risk of input 4); each change goes in the manifest with an undo; unknown publisher or low reputation downgrades to "ask".

## Build order (each a small PR, macOS)

1. `==>`-style output and plan printing across existing commands (the visible-progress contract).
2. `kaika setup`: first-run detection, consolidated bootstrap plan (CLT, Homebrew, Node, `mas`, `uv`, Python/pip question), then the guided Gemini key flow. Builds on PR #2.
3. Input parser and registry resolvers for inputs 2 and 3 (deterministic, offline-testable).
4. Input 4, deterministic part: README/page code-block parser into the action vocabulary; T3 for the rest.
5. Browser-extension spike on a real Mac (Chrome external-extension JSON and policy, Firefox and Zen `policies.json`), then `browser_policy` with the one-time consent.
6. Researcher (web search + fetch candidates) over the decider.
7. Optional extras: `kaika mcp`; Apple on-device spike.
8. After macOS is finished: Linux kaika, then Windows kaika, each its own build (see above).

## Open decisions

- Is one remembered consent for browser policy changes acceptable, or must even that go? (Proposed: keep it; it is a persistent system change.)
- Language and layout of the Linux and Windows builds (later).

## Sources

- Firefox policy templates (ExtensionSettings, policies.json locations): https://mozilla.github.io/policy-templates/
- Chrome policy-forced extension changes on unmanaged devices: https://www.gblock.app/articles/chrome-blocks-policy-forced-new-tab-hijacker-extensions-2026
- macOS browser policy domains and Firefox policies.json path: https://whatpulse.pro/help/docs/getting-started/automated-installs/browser-extension/macos
- Windows package managers overview: https://blog.logrocket.com/6-best-package-managers-windows-beyond/
- Apple, What's new in the Foundation Models framework (WWDC26): https://developer.apple.com/videos/play/wwdc2026/241/
- fm CLI and SDK recap: https://chatforest.com/builders-log/apple-fm-cli-python-sdk-fm-serve-openai-compatible-psotu-wwdc-2026/
- Foundation Models limits: https://www.cloudspress.com/apple-foundation-models-framework-at-wwdc25-what-it-does-how-to-use-it-and-its-real-limits/
- Antigravity headless docs: https://antigravity.google/docs/cli/headless
- Antigravity Additional Terms: https://antigravity.google/terms
- Forum, policy clarification: https://discuss.ai.google.dev/t/policy-clarification-private-monitoring-app-using-official-antigravity-cli-and-subscription-quota/190756
- Forum, headless usage (staff replies): https://discuss.ai.google.dev/t/clarifying-headless-agy-cli-usage-with-gemini-subs-not-api/203835
- Antigravity pricing and quota: https://www.cloudzero.com/blog/google-antigravity-pricing/
- Google AI Studio API keys page: https://aistudio.google.com/api-keys
