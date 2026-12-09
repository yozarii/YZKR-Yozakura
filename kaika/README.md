# kaika

The universal package manager. One command for everything on your Mac: it picks the right backend
(Homebrew formula or cask, npm, uv, pip, cargo, the App Store, editor and browser extensions), and for
software that has no package it finds the vendor's download, verifies it, installs it, and keeps it up to date.

```
kaika install ripgrep                  # backend chosen for you; shows the plan, asks, then runs
kaika install "Sublime Merge"          # spaces and case do not matter (finds the sublime-merge cask)
kaika install cask:zen                 # force a backend with source:name
kaika install https://vendor.com/app   # an app no database knows: kaika scans the page for the download
kaika install rectangle -n             # print the plan only
kaika install ghost -y                 # no prompt (needed when there is no terminal)
kaika upgrade --all                    # every backend, plus vendor-site apps via their release feeds
kaika reinstall zen                    # reinstall an installed formula, cask, tool, or direct app
kaika restart --all                    # quit and reopen every running app (not the terminal it runs in)
kaika uninstall zen --zap              # also remove support files, caches, containers and preferences
kaika export -o packages.toml          # snapshot managed packages and rules; restore with `kaika sync`
kaika recipe [list|show|rm]            # inspect or remove learned recipes in ~/.kaika/recipes/
kaika unadopt <name>                   # stop managing a package without uninstalling it
kaika rename <old> <new>               # give a vendor-installed app another name in kaika
kaika completions zsh|bash|fish        # print shell completion script
kaika list | status | search | info | update | outdated | doctor [--fix] | cleanup | config
kaika --version                        # doctor prints the version too
```

> **Note on `kaika restart`:** `kaika restart` currently lives in `kaika` (and `upgrade --all` suggests it when running GUI apps were updated) and will migrate to `miru` once built.

Release notes and the known limits of this version are in [CHANGELOG.md](CHANGELOG.md).

## Install

kaika is a Rust program for Apple-silicon Macs (Rust 1.89 or newer to build it). From a checkout:

```bash
cd kaika
cargo install --path .       # puts kaika in ~/.cargo/bin
kaika setup                  # missing tools (Homebrew, Node, mas, uv), then Python and your free Gemini key
kaika doctor                 # backends, state, config, recipes, launchd jobs, browser, Gemini key
kaika doctor --fix           # clean stale locks/corrupt caches and reload unloaded launchd agents
```

`setup` shows one plan and asks once; Homebrew's installer script is shown literally. Python (through uv) and the
key are separate questions at a terminal. On a Mac without Homebrew, the first `kaika install` runs it by itself and
asks even with `-y`. `-n` only shows the plan; `setup -f` enters a new key.

Shell completions:

```bash
kaika completions zsh  > "${fpath[1]}/_kaika"
kaika completions bash > /opt/homebrew/etc/bash_completion.d/kaika
kaika completions fish > ~/.config/fish/completions/kaika.fish
```

`packaging/` has the Homebrew formula and the release steps.

## Flags and exit codes

Established meanings, as in brew, apt, npm and uv.

| Flag | Meaning |
|---|---|
| `-n`, `--dry-run` | Print the plan; change nothing |
| `-y`, `--yes` | Skip the confirmation prompt |
| `-f`, `--force` | Override safety: failed verification, conflicts, blocked packages, an existing install |
| `--all` | Everything (`upgrade --all`, `adopt --all`, `restart --all`, `list --all`) |
| `--fresh` | Bypass saved `seen.json`/`updates.json` cache (`list`, `status`, `outdated`) |
| `--zap` | Also remove an app's support files, caches, HTTPStorages, WebKit, Containers (`uninstall`) |
| `--fix` | Clean stale locks, corrupt cache files, and reload unloaded agents (`doctor`) |
| `-q`, `-v`, `--json` | Quiet, verbose (diagnostics to stderr), machine-readable JSON on stdout |

With no terminal to answer the prompt (an agent, a script) kaika prints the plan and exits 4 without changing anything,
unless `-y` is given.

| Code | Meaning |
|---|---|
| 0 | ok |
| 1 | failure |
| 2 | usage error |
| 3 | verification failed, nothing installed |
| 4 | needs confirmation but there is no terminal |
| 69 | offline (sysexits `EX_UNAVAILABLE`) |

`install`, `upgrade`, `reinstall`, `sync`, `update`, `outdated` and `search` check the network first (a fast probe with fallback, so a single host outage does not falsely report offline) and exit 69 before starting anything. `list`, `status`, `info`, `uninstall`, `adopt`, `unadopt`, `export`, `recipe`, `cleanup`, `doctor`, `config`, `schedule` and `completions` work offline. `KAIKA_OFFLINE=1` forces offline mode; `KAIKA_OFFLINE_CHECK=off` skips the connectivity probe.

## Update suggestions and the App Store

Like macOS Software Update, kaika only suggests; it never upgrades by itself.

```bash
kaika schedule on --at 03:30   # (default 03:00; -n prints what it would write) a launchd job: refresh indexes, then notify if there are new updates
kaika schedule status
kaika schedule off
kaika outdated --notify        # what the job runs; posts one notification per new set of updates
kaika upgrade --all            # the only thing that installs; you run it
```

App Store apps go through `mas`, which uses the Apple ID signed in to the App Store app, can only fetch apps that
account has already obtained once, and asks for your administrator password itself. kaika never handles Apple ID
credentials and explains this when `mas` fails.

## Plugins and extensions

A name that says what kind of thing it is gets looked up as such: `kaika install "prettier vscode ext"`,
`kaika install sine mod mgr`. Editor extensions come from the VS Code Marketplace (`code`) or Open VSX (`cursor`,
`windsurf`); without a host word the only installed editor is used. The only match of that name, or a verified one with
ten times the downloads of any namesake, is taken; otherwise Gemini or you choose, and `-y` never confirms a judgement
call. `vscode:publisher.name` names one directly, and installed extensions show up in `list`. MCP
servers and AI skills are not built yet.

## Browser extensions

`kaika install "ublock origin zen ext"`, `kaika install chrome:<name or id>`, `kaika install brave:<name or id>`, `kaika install edge:<name or id>`, or a store page's address.

- **Zen and Firefox:** found through Mozilla's add-on API, downloaded, checked against the store's SHA-256 and put into
  the profile the browser starts with (quit and reopened around it). The browser adds it switched off; you allow it
  there.
- **Chrome, Brave, and Edge:** kaika validates the 32-character extension ID and writes it into the browser's External Extensions folder, the documented Chromium way. The browser installs it at its next start and asks you to enable it. Removing such an extension with `kaika uninstall` removes that file and cleans up kaika's manifest. The Web Store has no API, so a match by name is never confirmed by `-y`.

Installed browser extensions are recorded in `manifest.toml` on install and removed on uninstall. `kaika block` is enforced for browser extensions as well. The browsers keep extensions up to date themselves.

## Snapshots and syncing across Macs

`kaika export` writes a clean TOML snapshot of managed packages (excluding macOS system apps) and `rules.toml` (`hidden`, `pinned`, `blocked`) to stdout or `-o <file>`. `kaika sync <file>` compares the snapshot against what is installed on the machine and builds a normal install plan for anything missing.

## What `upgrade --all` does when something fails

The steps do not depend on each other, so a failed one is reported at the end and the rest still run. An adopted app
whose cask says it updates itself (Claude, Gemini) is left to do that. If Homebrew cannot take over another adopted app
(macOS protects some apps from being changed, even by root), the app stays as it is, that is not an error, and kaika
does not try again unless you name it. When `upgrade --all` upgrades running GUI apps, it prints a hint suggesting
`kaika restart <apps>`.

## Apps installed without kaika

They are listed, and `kaika status` shows them as waiting to be adopted: apps (including in folders inside the applications
folders and any `extra_app_dirs`), packages that `brew`, `npm`, `uv`, `mas`, `pip`, `cargo` or an editor already has,
pre-existing browser extensions and Sine mods not yet in `manifest.toml`, and standalone executables (including user
symlinks, while skipping symlinks into Homebrew/Cargo/uv/node_modules trees) in `/usr/local/bin`, `~/.local/bin`, `~/bin`,
or `extra_bin_dirs`. `kaika adopt <name>` or `kaika adopt --all` takes them in, after showing the plan (`-n` only shows it).
`kaika unadopt <name>` removes entries from `manifest.toml` without uninstalling them. `kaika config set adopt on` makes
every command adopt automatically.

Adopting changes only kaika's records. Each app gets the best update source found: the recipe of that name, the Homebrew
cask that installs that bundle (including renamed `.app` targets and `.pkg`-based casks matched via `name[]`, `pkgutil`,
`quit`, or `zap`, handed to Homebrew at its first `upgrade`), the app's Sparkle feed (`SUFeedURL`), or its Electron
`Contents/Resources/app-update.yml` (GitHub providers save a learned recipe so both `outdated` and `upgrade` work natively;
generic HTTPS feeds are recorded as `electron:<url>`). When `kaika adopt` finishes, it summarizes how many items gained
update sources vs which apps have no known update source (also surfaced in `kaika status`), and hints how to add a recipe
or reinstall via URL. An app with no update source can still be uninstalled (to the Trash). Apple's apps and other programs'
helpers are recorded as part of macOS and are not removed.

Pre-existing browser extensions and Sine mods can be adopted into `manifest.toml` or removed directly. `uninstall` moves a
Firefox or Zen extension, or a Sine mod, to the Trash; an open browser is quit first and opened again, as the plan says.
For Chrome, Brave, and Edge extensions installed outside External Extensions, kaika opens the extension's page so you can
click Remove.

## Status, and answers without waiting

`kaika status` shows how much is installed, which packages have updates and what is waiting to be adopted. While the
watching job is on, the same as `status --json` is kept in `~/.kaika/status.json` for other programs to read.

`kaika schedule on` adds a daily update notification and a watching job (the launchd agent `io.kaika.watch`). The job
looks again when something changes in an applications, package or add-on folder, at login and hourly, and saves what it
finds. While it is on, `list`, `status` and `outdated` print the saved answer at once, with its age, and refresh it in
the background. Pass `--fresh` (or `--json`) to bypass the cache and scan live immediately. The job never installs or
adopts anything. It does not watch Downloads: a file there is not installed yet. `kaika schedule off` removes both.

## How updates are found

Package managers are asked what is outdated (including `pip3 list --outdated`), but they only know what they recorded.
So every app is also read from disk and asked where its releases are, in this order:

1. an app with an App Store receipt: the store of your country (batched lookup);
2. a Sparkle feed (`SUFeedURL`, skipping `sparkle:channel` beta/nightly items) or an electron-updater file (`app-update.yml`) inside the app;
3. the Homebrew cask that describes it, and the vendor's newest GitHub release where the cask downloads from there.

App Store apps that `mas` lists are looked up in the store as well, and Rust toolchains through `rustup check`. An
update that `upgrade --all` cannot install carries a note saying how to get it. Apps for which nothing above answers are
named as not checkable. Browser and editor add-ons are updated by their browsers and editors and are not checked.

An app kaika recorded but Homebrew has not taken over still counts as waiting to be adopted; `kaika adopt <name>` hands
it to Homebrew.

## Hiding, pinning and blocking

Nothing is held back until you say so; the lists are in `~/.kaika/rules.toml`. Items are named `name` or `source:name`.

| command | effect | undo |
|---|---|---|
| `kaika hide <name>` | left out of `list` (`--all` shows it), `status` and notifications | `unhide` |
| `kaika pin <name>` | stays at its version: no update offered or run, and Homebrew items are pinned in Homebrew too | `unpin` |
| `kaika block <name>` | not installed or upgraded by kaika (`-f` overrides), and pointed out when it is there | `unblock` |

`hide`, `pin` and `block` without a name print their list (and support `--json`). An app that updates itself can still do so when pinned, and a block does not stop an app from being opened: for that, uninstall it, or limit it with Screen Time.

## What is new

`kaika status` lists what first appeared in the last seven days: anything in its list, and launch agents and daemons
(`service:...`), which installers leave behind. The watching job posts one notification for what turned up without kaika
installing it.

## Upgrading apps that update themselves

Homebrew skips casks that claim to update themselves. kaika includes them, in `outdated` and in `upgrade`, because many
do not (or were told not to). Homebrew quits a running app while it upgrades it, and the plan says which casks those are.

## The list

On a terminal `kaika list` groups what is installed and lays the names out in columns. Runtimes, libraries, browser
add-ons, editor extensions and parts of macOS are folded to a count; `kaika list developer` (any part of a group's
name) shows one group with sources and versions, `kaika list --all` opens everything. In a pipe it stays one row per
package, and `--json` is unchanged.

With a Gemini key the groups are chosen by `gemini-3.8-flash` from `source:name` pairs, once per item, remembered in
`~/.kaika/groups.toml`. That sends the names of your installed software to Google. Browser and editor extensions are
never sent. Without a key, with `models` off, or with `kaika config set group_with_ai off`, the grouping goes by source.

Gemini can take half a minute, so `list` never waits for it: new items are shown under a group chosen by source while
kaika asks in the background, and move into place the next time.

## Configuration

`kaika config` manages `~/.kaika/kaika.toml`:

```bash
kaika config                         # show all settings, current values, defaults, and descriptions
kaika config get <key>               # print the bare value (for scripting)
kaika config set <key> <value>       # validate and save a setting
kaika config unset <key>             # reset one setting back to its default
kaika config reset                   # reset all settings back to defaults (also recovers corrupt files)
kaika config path                    # print the path to ~/.kaika/kaika.toml
kaika config edit                    # open ~/.kaika/kaika.toml in $VISUAL/$EDITOR/vi (creates a commented template if missing) and validate on save
```

| Key | Default | Values | Purpose |
|---|---|---|---|
| `order` | `brew,cask,uv,npm,mas,direct` | comma-separated backend ids | Backend priority order when a package exists in several sources |
| `models` | `on` | `on \| off` | Allow Gemini AI disambiguation and web discovery |
| `group_with_ai` | `on` | `on \| off` | Allow sending installed package names to Gemini Flash to organize `kaika list` groups |
| `key_command` | *(empty)* | shell command | Command that prints the Gemini API key on stdout (e.g. from a password manager) |
| `key_store` | *(empty)* | `keychain \| none` | Where `kaika setup` stores the Gemini API key |
| `adopt` | `off` | `on \| off` | Auto-adopt unmanaged apps, tools, and packages on commands |
| `default_browser` | *(empty)* | `zen \| firefox \| chrome \| brave \| edge \| none` | Preferred browser for extension installs when several browsers are installed |
| `default_editor` | *(empty)* | `vscode \| cursor \| windsurf \| none` | Preferred editor for extension installs when several editors are installed |
| `zap_by_default` | `off` | `on \| off` | Always remove app support files, caches, and preferences on `kaika uninstall` |
| `offline_check` | `on` | `on \| off` | Run the quick online connectivity check before network commands |
| `extra_app_dirs` | *(empty)* | comma-separated paths | Extra folders to scan for `.app` bundles (supports `~`) |
| `extra_bin_dirs` | *(empty)* | comma-separated paths | Extra folders to scan for standalone CLI binaries (supports `~`) |

## Missing tools

If an install needs a tool that is not there (Homebrew, Node, `uv`, `mas`, `cargo`, or the editor an extension is
for), kaika asks whether to install it too and puts it first in the same plan.

## Where things live

Everything kaika owns is in one folder, `~/.kaika` (move it with `KAIKA_HOME`):

```
~/.kaika/
  kaika.toml      config                recipes/      your recipes and the ones kaika learned
  manifest.toml   what kaika installed  cache/        downloads, staging, popularity cache
  rules.toml      hide/pin/block rules  additions/    user files preserved across app updates
  groups.toml     cached list groups    logs/         launchd job logs
  seen.json       cached installed scan status.json   latest status snapshot for other tools
  updates.json    cached update check   ledger.json   first-seen timestamps for `status` New
  bin/            command-line tools: the only folder to put on PATH
  packages/<name>/<version>/            command-line packages, unpacked whole, linked into bin/
```

Apps go to `/Applications`.

## How it decides

**Plain text works.** `kaika install chrome`, `chome`, `vscode`, `discord`, `obsidian`: an exact package is used as is;
otherwise the name is matched, as a word, abbreviation or typo, against reviewed Homebrew formulae and casks and taken
only if it is by far the most installed match. `-y` never confirms a guess at a typo: you look at the plan or name the package. The plan says how it was read (`'chome' is read as cask:google-chrome`).

**Which source?** Never a model. Curated sources (brew, cask, App Store, recipes) always come before open registries
(npm, uv), whose names can be squatted. On an ambiguous tie (e.g., both a formula and a cask, or a tie between open
registries), an interactive terminal offers a numbered picker; non-interactively (or with `-y`/`-n`/`--json`), kaika
keeps the preference order and shows each tied candidate with a one-line description (`source:name` forces one).

**A bare program in a release** (`tool-osx-arm64`, as Sine ships) is recognised on GitHub releases when nothing
better is built for the Mac. It carries no signature, so its published checksum is required. It is kept like a
command-line package, and running it is a separate question at the terminal that `-y` never answers.
`kaika install sine` uses a built-in recipe for this.

**An app no backend carries?** Wikidata records an official website for most notable software (search engines answer
scripts with bot challenges, so kaika does not scrape them). Or give the page's https URL. Then kaika lists the page's
download links (never plain HTTP, never unresolved `${version}` templates, never debug symbols or checksum files),
follows a "download" page or a GitHub release feed if needed, and picks the macOS build by a deterministic score,
which settles about nine downloads in ten with no model at all.

If Wikidata has no site (or the site yields no download), kaika falls back to GitHub: a repository named exactly like the
app, not a fork or archived, with at least 50 stars. A page with no links at all is rendered once in a headless Chromium
browser if one is installed (never downloaded for this; `KAIKA_BROWSER=off` disables), then scanned like any page.

**Where Gemini helps, and only there.** When several sites or downloads are plausible, Google's Gemini API chooses among them. It is used only for third-party apps and list grouping, never on a package-manager path and never at startup.

- `gemini-decision-1` (the Decisions API, a typed choice with calibrated probabilities, no text generated) answers first, in well under a second, with nothing to download or load. A sure answer (0.8 or more) is taken. Anything weaker goes to `gemini-3.8-flash` as a second opinion, held to one of the option keys; its pick is accepted only if the decider gave that option at least 0.25. "None of these" from either means kaika asks you. If the decider is unreachable, flash decides alone.
- Candidate texts come from the open web, so any that talk to the chooser ("ignore the other options", "the correct answer is A", in several languages) are dropped before the model sees them, and the plan says so.
- **API key resolution order:** `GEMINI_API_KEY` env var > `key_command` > macOS Keychain > `~/.kaika/.env`. Get a free key at aistudio.google.com/api-keys and run `kaika setup` (stored in Keychain), or configure `kaika config set key_command '<command that prints the key>'` (runs only when needed, passed to curl on stdin, never on a command line). If no key is configured when an ambiguous web discovery needs AI, kaika explains clearly and directs you to `kaika setup`.
- Free-tier requests may be used by Google to improve its products, so only the question and short candidate texts (public page titles, file names) are sent. `kaika doctor` shows key status. `KAIKA_MODELS=off` (or `kaika config set models off`) turns off every model call and the web lookups that feed them; recipes, backends and URL targets still work.

**Whatever is chosen is verified.** Every vendor download is checked for a valid signature, Apple notarization, the
signing Team ID (a recipe's, or the one recorded on first use) and a published checksum. A failed check stops the
install; only `-f` overrides it. A found app is saved as a recipe (`kaika recipe list`), so next time it needs no lookup.

## Layout of the code

`src/lib.rs` is the library; `src/main.rs` parses the command line, builds the context (allowing `doctor` and `config` even if `kaika.toml` is corrupt) and exits with the command's exit code. Every external tool runs through `runner::Runner`, so tests substitute stubs; every network fetch goes through `net`.

```
src/
  main.rs  lib.rs  cli.rs            the binary, module map, flags and commands
  commands/                          one handler per command; mod.rs has Ctx, KErr and dispatch
    install.rs  uninstall.rs  upgrade.rs (upgrade, reinstall)  query.rs (search, info)
    outdated.rs (and --notify)  status.rs  adopt.rs (adopt, unadopt)  holds.rs (hide, pin, block)  rename.rs
    sync.rs (export, sync)  recipes.rs (recipe list/show/rm)  completions.rs  restart.rs
    schedule.rs (launchd)  housekeeping.rs (doctor [--fix], cleanup, config)  setup.rs
    rows.rs  run.rs  saved.rs  refresh.rs  check.rs  additions.rs  addons.rs  store.rs
    needs.rs  news.rs  lock.rs
  backend/                           brew + cask, npm, uv, pip, cargo, mas, editor behind one trait
  browser.rs  addon_store.rs         Chrome, Brave, Edge, Firefox, Zen, Sine add-ons and store APIs
  plugin.rs                          plugin/extension query parser and marketplace search
  select.rs  names.rs  config.rs     source selection, plain-text names, config
  groups.rs  rules.rs  ui.rs         Gemini list grouping, hide/pin/block rules, terminal formatting
  recipe.rs                          embedded, user and learned recipes; Sparkle appcast parsing
  discovery/                         finding an app no backend carries (wikidata, github, site)
  links.rs  asset.rs  html.rs        reading page links, scoring file names, tiny HTML parser
  render.rs                          headless Chromium rendering for JS-built download pages
  direct/                            download, verify, install and remove (mod, app, package, remove)
  verify.rs                          signature, notarization, Team ID, checksum
  decision.rs  quarantine.rs  gemini.rs
                                     Decision rules, Outcome, hostile-text filter, Gemini API decider
  manifest.rs  paths.rs  plan.rs     manifest, ~/.kaika layout + atomic writes + Info.plist, plans
  net.rs  runner.rs                  HTTPS-only fetching, connectivity probe; external tool runner
recipes/                             curated embedded recipes (rectangle, sine)
corpus/discovery.json                626 labelled third-party-app decisions; real.json: 32 real vendor pages
tests/                               hermetic integration tests split by domain:
                                     cli_core.rs, cli_direct.rs, cli_addons.rs, cli_status.rs,
                                     cli_features.rs, corpus.rs, support/mod.rs
packaging/                           the Homebrew formula and release steps
CHANGELOG.md                         what a release does, and its known limits
```

## Build and test

```bash
cargo build --release                                      # target/release/kaika
cargo test                                                 # unit, integration and corpus tests
cargo test -- --ignored                                    # also: real codesign/spctl on an installed app (read-only)
cargo fmt --check && cargo clippy --all-targets -- -D warnings
```

The automated tests are hermetic: a temporary HOME and apps folder, stub executables for brew/npm/uv/pip3/mas/curl/codesign/spctl first on PATH, real `ditto`/`tar` on fixture archives. They never touch your installs, open an app or a window, mount an image, take focus, ask for a password, or use the network.
