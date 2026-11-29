# kaika: frictionless installs (design, 2026-11-29)

Status: **agreed design, simplified.** No code changes in this PR. Builds on PR #2 (Gemini decider, key lookup order); does not redo it. Scope: **macOS first**.

## Goal

Throw something in, get the installed thing out. The user does nothing but ask; kaika shows everything it does, Homebrew-style. Four inputs:

| # | Input | Examples | Works without AI? | Needs the Gemini key when |
|---|---|---|---|---|
| 1 | **App name** | `obsidian`, `chome`, `Sublime Merge` | **Yes, almost always.** brew/cask/npm/uv/mas, recipes, Wikidata, GitHub, scored downloads (exists; ~9 in 10 vendor downloads settle with no model) | several plausible vendor sites or downloads, no backend carries it |
| 2 | **Plugin name or free-form query** | `sine mod mgr`, `nordpass browser ext`, `gmail claude code` | **Partly.** Split the query into product + host + kind with word lists and an alias table (hosts: claude code, cursor, vscode, zen, chrome...; kinds: ext, plugin, mod, mcp, skill), then search the matching registry by name. Fuzzy name search is deterministic | the product name is vague or abbreviated, several registries or results fit, or nothing in a registry matches and the open web must be searched (e.g. "gmail claude code" = a Gmail MCP server or plugin; which one?) |
| 3 | **Extension** (AI skills, IDE extensions, browser extensions) | `ms-python.python` for VS Code, a `SKILL.md` repo for Claude Code or agy | **Yes once the source is known**: marketplace APIs (VS Marketplace / Open VSX), `code --install-extension`, copy a skill folder to the host's skills dir | picking the right one among look-alikes; judging trustworthiness |
| 4 | **Follow instructions from a page** (site, GitHub README, docs) | `kaika from https://github.com/x/y` | **Only the easy part.** Deterministic parser for fenced code blocks with known install commands (`brew install`, `npm i -g`, `uv tool install`, `cargo install`, releases with a macOS asset) | prose steps, multi-step flows, anything not in the fixed action vocabulary |

Rule for all four: the model reads and chooses; kaika's own code acts. A model never emits a command that runs.

## Decisions (all made 2026-11-29)

1. **One AI path: a guided, free Gemini key, set up once.** Resolution without AI always comes first. No other model layer (see "Removed").
2. **Actionless, shown Homebrew-style.** The user takes as little action as the platform allows; every step and its output is visible (`==>` lines).
3. **First run bootstraps the Mac** with one consolidated plan and one confirmation; asks about Python and pip.
4. **Browser extensions: no policy by default.** One browser-native click is the accepted minimum; a one-time macOS Automation prompt is accepted so kaika can close the store window. Policy install is opt-in.
5. **macOS first.** Linux and Windows later, each its own kaika build with the same name, optimized for that OS.

## The AI path: one guided, free Gemini key

Order of use: **no AI first, then the Gemini key, then ask the user.**

When a model is first needed, `kaika setup`:
1. opens `https://aistudio.google.com/api-keys`;
2. prints "Sign in with Google, click **Create API key** (top right), copy the key";
3. takes the key at a hidden prompt into the macOS Keychain (built in PR #2; lookup env > `key_command` > Keychain > `~/.kaika/.env`);
4. makes one test call and says "ready" or exactly what failed.

The keys page shows the key with "Free tier"; kaika never asks for billing. Optional polish: offer a key-shaped string found on the clipboard. Name the URL and the button in instructions, not screen positions; the page may change. One user's free quota is far more than one person installs.

How the key is used (PR #2, unchanged): `gemini-decision-1` answers a closed choice with probabilities; `gemini-3.8-flash` is a second opinion when it is unsure, held to the option keys; "none of these" means ask the user. Every model reply goes through the existing quarantine and acceptance rules.

Privacy: free-tier Gemini requests may be used by Google to improve its products. Candidate texts are public titles and file names, but input 4 sends README or page text. Say so at setup; `KAIKA_MODELS=off` keeps everything local and kaika falls back to asking.

## "Actionless", and what stays visible

"Silent" means **actionless**, not hidden. Every run prints Homebrew-style progress:

```
==> Resolving "nordpass browser ext"
    matched: NordPass (Chrome Web Store, id abc...), verified publisher
==> Plan
    1. add NordPass to Chrome's external extensions     (no admin, no policy)
    2. open Chrome and wait for the install to finish
==> Installing NordPass for Google Chrome
==> Waiting for Chrome to confirm (click Enable in Chrome's dialog)
==> Verified: extension present in profile "Default"
==> Summary: installed NordPass 5.x. Undo: kaika uninstall nordpass
```

Rules: always print the plan first (`-n` prints it and stops); print each step as it starts with its real output below (`-v` for full); progress bars for downloads; end with a summary and the undo command; never print secrets. Failures name the step and what to do, and leave nothing half-installed (or say exactly what is).

**Confirmation:** only for steps that change the machine beyond the named thing.
- Naming something is consent to install **that** (T1/T2): kaika runs without asking, as `brew install` does.
- Browser extensions need no kaika confirmation by default; the browser's own click is the only one.
- T3 steps ask once with exact files: `sudo`, Homebrew's installer on first run, browser **policy** (opt-in via `kaika config set browser_policy on`), login items and launch agents, rc-file edits. **MCP servers and any page step outside the fixed vocabulary are always confirmed.** No terminal and no consent: exit 4.

## First run: `kaika setup` bootstraps the Mac

On the very first run kaika starts setup by itself, in the same `==>` style, with **one** consolidated plan and **one** confirmation (no terminal: print the plan, exit 4). Homebrew's installer uses a script and `sudo` (T3), so the plan says so literally.

Installs: Xcode Command Line Tools (Homebrew needs them), Homebrew, Node (for npm), `mas`, `uv`. Then asks whether to also install **Python and pip** (default no). Recommendation: Python via `uv` (`uv python install`, `uv tool install`): isolated tools, no system-Python changes; plain `pip` only on request. `mas` needs the user signed in to the App Store app; kaika never touches Apple ID credentials. Then the guided Gemini key step.

## Browser extensions: one click, no policy

Goal: no policy, no "Managed by your organization" label, and as little clicking as the browser allows. **One browser-native click is the floor.** `-n` changes nothing and lists the extension with its store URL.

**Why not "strip the store page with CSS" (checked):** Chrome blocks extensions from injecting scripts into the Web Store, and the final "Add extension" dialog is browser UI no page script can reach. Driving the browser through its debugging port is not available on the real profile in current Chrome (unconfirmed which version). A *modified* store page is not possible; a *small, focused* one is.

**Default for Chrome, Chromium, Brave, Edge: an external-extension file.** Chrome's docs describe, for macOS, a JSON file per extension in `~/Library/Application Support/Google/Chrome/External Extensions/<id>.json` (all users: `/Library/Application Support/...`) with `{"external_update_url": "https://clients2.google.com/service/update2/crx"}`. Chrome picks it up and the user must enable the extension in a confirmation dialog: one click, no store page, no admin, no policy. Verified from Google's docs: path, JSON, dialog. **Unconfirmed, needs the spike:** whether a running Chrome picks it up without a restart; that no "managed" label appears (none expected); that current Chrome still honors it; Brave and Edge paths.

**Fallback, and Firefox/Zen: a small, focused store window.**
- Chromium: `--app=<store URL>` (no tabs or address bar, user's profile). The user clicks **Add to Chrome** then **Add extension**; kaika watches the profile (`<profile>/Extensions/<id>/` and the preferences), prints `==> Verified`, closes the window via AppleScript (needs the accepted one-time Automation permission; if declined the window stays open). Unconfirmed: that Install works in an `--app` window; which profile file changes first.
- Firefox and Zen: a new window on the add-on page (no app mode); the user clicks **Add to Firefox** and **Add**; kaika watches the profile's `extensions.json`/`extensions`. Closing is not planned (no AppleScript support; no Accessibility permission). Mozilla's prompt cannot be skipped except by policy.
- The store window is also the fallback whenever the external-extension file path fails.

**Safari:** no actionless path; extensions ship inside a macOS app. kaika installs the app (cask or `mas`) and opens Safari Settings > Extensions.

**Policy (opt-in only).** `ExtensionInstallForcelist` (Chrome/Edge managed preferences) and Firefox `policies.json` give zero clicks but need admin rights, usually a configuration profile on macOS, and Chrome then shows "Managed by your organization". A pending Chromium change will also cancel policy-forced extensions that override search or the New Tab page on unmanaged machines. Off by default.

**Common rules.** Verify the store listing and publisher first; record every file in the manifest with an undo (delete the JSON; if Chrome keeps the extension, say how to remove it in `chrome://extensions`).

## Architecture

```
input (app | query | extension | page URL)
  1. parse     deterministic: classify input, split queries into product/host/kind
  2. resolve   deterministic: backends, recipes, registries (VS Marketplace, Open VSX, Chrome/AMO, npm, MCP registries, GitHub)
  3. research  only if 2 is empty/ambiguous: web search + fetch -> candidates with evidence   (needs the key)
  4. decide    typed choice over the closed candidate list (gemini-decision-1, then flash); unsure -> ask user
  5. plan      deterministic compile to the fixed action vocabulary; input 4: unmapped steps shown verbatim, marked T3
  6. show      print plan (==> style); ask only where consent is required and not yet remembered
  7. execute   existing runner, streamed ==> output; verify; record in manifest with undo
```

If a step needs a model and no key is set up, kaika offers `kaika setup` instead of failing.

Action vocabulary: `brew`, `cask`, `npm`, `uv`, `mas`, `download+verify+install`, `write_config(file, json_patch)`, `browser_external_ext(browser, extension_id)`, `browser_store_window(browser, url)`, `browser_policy(browser, extension_id)` (opt-in), `cli_extension(code --install-extension ...)`, `copy_skill(dir)`, `open_store_page`. No free-form shell.

## Install targets (macOS)

| Target | Mechanism | Notes |
|---|---|---|
| CLI tools | brew, npm, uv (exists) | typosquat checks, min age and popularity |
| Mac apps | cask, vendor download + verify, App Store via `mas` (exists) | signature + notarization + Team ID |
| IDE extensions | `code`/`cursor`/`windsurf --install-extension <publisher.id>`; JetBrains `installPlugins` | publisher verification. Unconfirmed: current flags per IDE |
| AI skills and plugins | copy skill folder to the host's skills dir; `agy plugin install`; Claude Code plugin install | same trust as MCP |
| Local MCP servers | install runtime if missing, then `write_config` to each client (Claude Desktop JSON, `claude mcp add`, `agy mcp add`, Cursor `~/.cursor/mcp.json`) | highest risk: code with tool access; always confirmed |
| Browser extensions | see the section above | external-extension file, one browser click; store window fallback; policy opt-in |
| Shell/dev env | fonts, shell plugins, runtimes | rc-file edits need a diff + backup |

## Safety tiers

- **T0 read-only** (search, info, plan): no prompt.
- **T1 user-scope, reversible** (brew formula, npm/uv tool, IDE extension from a verified publisher, skill copy, browser external-extension file): no prompt; plan and progress shown.
- **T2 apps** (cask, vendor download): no prompt; plus signature, notarization, Team ID, checksum.
- **T3 beyond the named thing** (`sudo`, first-run bootstrap, browser policy, login items, launch agents, rc-file edits): one-time remembered consent per kind. **MCP servers and out-of-vocabulary page steps are always confirmed.** No terminal and no consent: exit 4.

For every tier: model output is never executed; web and README text is untrusted and quarantined (README prompt injection is the main risk of input 4); each change goes in the manifest with an undo; unknown publisher or low reputation downgrades to "ask".

## Removed in this simplification

Dropped from the earlier draft: Apple's on-device model, running kaika inside an AI CLI (`kaika mcp`), the hosted proxy, the OpenRouter provider, and the local-model fallback layer (existing `model.rs` / H2O path becomes dead weight and can be removed in a later PR). Antigravity as an engine stays ruled out: Google's terms and staff say third-party tools driving `agy` are unsupported on consumer plans, and it does not expose the decider model; the Gemini API key is the path Google points tools to.

## Build order (each a small PR, macOS)

1. `==>`-style output and plan printing across existing commands.
2. `kaika setup`: first-run detection, bootstrap plan (CLT, Homebrew, Node, `mas`, `uv`, Python/pip question), then the guided Gemini key flow. Builds on PR #2.
3. Input parser and registry resolvers for inputs 2 and 3.
4. Input 4, deterministic part: README/page code-block parser into the action vocabulary; T3 for the rest.
5. **Browser-extension spike on a real Mac** (open items above), then `browser_external_ext` and `browser_store_window`.
6. Researcher (web search + fetch candidates) over the decider.
7. Remove the local-model path once the key flow is solid.
8. After macOS: Linux kaika, then Windows kaika, each its own build, sharing recipes, corpus, the action-vocabulary spec, risk tiers and output style, not code. (Windows would lead with winget; Linux with distro packages plus Homebrew.)

## Still open

- Results of the browser spike (step 5), which may change the browser defaults.
- Language and layout of the Linux and Windows builds (decide when macOS is done).

## Sources

- Chrome, alternative installation methods (external extension JSON, macOS paths, enable dialog): https://developer.chrome.com/docs/extensions/how-to/distribute/install-extensions
- Extensions cannot inject into the Web Store and other browser-owned pages: https://extpower.dev/blog/chrome-extension-not-working-on-some-pages
- Firefox policy templates (ExtensionSettings, policies.json): https://mozilla.github.io/policy-templates/
- Chrome policy-forced extension changes on unmanaged devices: https://www.gblock.app/articles/chrome-blocks-policy-forced-new-tab-hijacker-extensions-2026
- Antigravity Additional Terms: https://antigravity.google/terms
- Forum, headless usage (staff replies): https://discuss.ai.google.dev/t/clarifying-headless-agy-cli-usage-with-gemini-subs-not-api/203835
- Google AI Studio API keys page: https://aistudio.google.com/api-keys
