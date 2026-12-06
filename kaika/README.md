# kaika

The universal package manager. One command for everything on your Mac: it picks the right backend
(Homebrew formula or cask, npm, uv, the App Store), and for software that has no package it finds the
vendor's download, verifies it, installs it, and keeps it up to date.

```
kaika install ripgrep                  # backend chosen for you; shows the plan, asks, then runs
kaika install "Sublime Merge"          # spaces and case do not matter (finds the sublime-merge cask)
kaika install cask:zen                 # force a backend with source:name
kaika install https://vendor.com/app  # an app no database knows: kaika scans the page for the download
kaika install rectangle -n             # print the plan only
kaika install ghost -y                 # no prompt (needed when there is no terminal)
kaika upgrade --all                    # every backend, plus vendor-site apps via their release feeds
kaika restart --all                    # quit and reopen every running app (not the terminal it runs in)
kaika uninstall zen --zap              # also remove support files, caches and preferences
kaika list | search | info | update | outdated | doctor | cleanup | config
kaika --version                        # doctor prints the version too
```

Release notes and the known limits of this version are in [CHANGELOG.md](CHANGELOG.md).

## Install

kaika is a Rust program for Apple-silicon Macs (Rust 1.89 or newer to build it). From a checkout:

```bash
cd kaika
cargo install --path .       # puts kaika in ~/.cargo/bin
kaika setup                  # missing tools (Homebrew, Node, mas, uv), then Python and your free Gemini key
kaika doctor                 # backends, state, browser, decision model
```

`setup` shows one plan and asks once; Homebrew's installer script is shown literally. Python (through uv) and the
key are separate questions at a terminal. On a Mac without Homebrew, the first `kaika install` runs it by itself and
asks even with `-y`. `-n` only shows the plan; `setup -f` enters a new key.

`packaging/` has the Homebrew formula and the release steps.

## Flags and exit codes

Established meanings, as in brew, apt, npm and uv.

| Flag | Meaning |
|---|---|
| `-n`, `--dry-run` | Print the plan; change nothing |
| `-y`, `--yes` | Skip the confirmation prompt |
| `-f`, `--force` | Override safety: failed verification, conflicts, an existing install |
| `--all` | Everything (`upgrade --all`) |
| `--zap` | Also remove an app's support files (`uninstall`) |
| `-q`, `-v`, `--json` | Quiet, verbose, machine-readable |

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

`install`, `upgrade`, `update`, `outdated` and `search` check the network first (a 2 second probe) and exit 69 before
starting anything. `list`, `info`, `uninstall`, `cleanup`, `doctor` and `config` work offline. `KAIKA_OFFLINE=1` forces it.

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

`kaika install "ublock origin zen ext"`, `kaika install chrome:<name or id>`, or a store page's address.

- **Zen and Firefox:** found through Mozilla's add-on API, downloaded, checked against the store's SHA-256 and put into
  the profile the browser starts with (quit and reopened around it). The browser adds it switched off; you allow it
  there.
- **Chrome:** kaika writes the extension's id into Chrome's External Extensions folder, Chrome's documented way. Chrome
  installs it at its next start and asks you to enable it. Removing such an extension with `kaika uninstall` removes
  that file, and Chrome uninstalls it. The Web Store has no API, so a match by name is never confirmed by `-y`.

The browsers keep extensions up to date themselves.

## What `upgrade --all` does when something fails

The steps do not depend on each other, so a failed one is reported at the end and the rest still run. An adopted app
whose cask says it updates itself (Claude, Gemini) is left to do that. If Homebrew cannot take over another adopted app
(macOS protects some apps from being changed, even by root), the app stays as it is, that is not an error, and kaika
does not try again unless you name it.

## Apps installed without kaika

They are listed, and `kaika status` shows them as waiting to be adopted: apps, also in folders inside the applications
folders, packages that `brew`, `npm`, `uv`, `mas`, `pip`, `cargo` or an editor already has, and programs copied into
`/usr/local/bin`, `~/.local/bin` or `~/bin`. `kaika adopt <name>` or `kaika adopt --all` takes them in, after showing
the plan (`-n` only shows it). `kaika config set adopt on` makes every command do that by itself.

Adopting changes only kaika's records. Each thing gets the best update source found: the recipe of that name, the cask
that installs exactly that bundle (handed to Homebrew at its first `upgrade`, shown in the plan), or the app's own
Sparkle feed. An app with none can still be uninstalled (to the Trash). Apple's apps and other programs' helpers are
recorded as part of macOS and are not removed.

Browser extensions and Sine mods are listed without adopting. `uninstall` moves a Firefox or Zen extension, or a Sine
mod, to the Trash; an open browser is quit first and opened again, as the plan says. Chrome, Brave and Edge put a
deleted extension back, so for those kaika opens the extension's page and you click Remove.

## Status, and answers without waiting

`kaika status` shows how much is installed, which packages have updates and what is waiting to be adopted. While the
watching job is on, the same as `status --json` is kept in `~/.kaika/status.json` for other programs to read.

`kaika schedule on` adds a daily update notification and a watching job (the launchd agent `io.kaika.watch`). The job
looks again when something changes in an applications, package or add-on folder, at login and hourly, and saves what it
finds. While it is on, `list`, `status` and `outdated` print the saved answer at once, with its age, and refresh it in
the background. `--json` always looks again. The job never installs or adopts anything. It does not watch Downloads: a
file there is not installed yet. `kaika schedule off` removes both.

## How updates are found

Package managers are asked what is outdated, but they only know what they recorded. So every app is also read from disk
and asked where its releases are, in this order:

1. an app with an App Store receipt: the store of your country;
2. a Sparkle feed (`SUFeedURL`) or an electron-updater file (`app-update.yml`) inside the app;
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

`hide`, `pin` and `block` without a name print their list. An app that updates itself can still do so when pinned, and
a block does not stop an app from being opened: for that, uninstall it, or limit it with Screen Time.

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
never sent. Without a key, or with models off, the grouping goes by source.

Gemini can take half a minute, so `list` never waits for it: new items are shown under a group chosen by source while
kaika asks in the background, and move into place the next time.

## Missing tools

If an install needs a tool that is not there (Homebrew, Node, `uv`, `mas`, `cargo`, or the editor an extension is
for), kaika asks whether to install it too and puts it first in the same plan.

## Where things live

Everything kaika owns is in one folder, `~/.kaika` (move it with `KAIKA_HOME`):

```
~/.kaika/
  kaika.toml      config                recipes/    your recipes and the ones kaika learned
  manifest.toml   what kaika installed  cache/      downloads and staging
  bin/            command-line tools: the only folder to put on PATH
  packages/<name>/<version>/            command-line packages, unpacked whole, linked into bin/
  models/h2o-lightning/                 the decision model (only if you use third-party apps)
```

Apps go to `/Applications`.

## How it decides

**Plain text works.** `kaika install chrome`, `chome`, `vscode`, `discord`, `obsidian`: an exact package is used as is;
otherwise the name is matched, as a word, abbreviation or typo, against reviewed Homebrew formulae and casks and taken
only if it is by far the most installed match. `-y` never confirms a guess at a typo: you look at the plan or name the package. The plan says how it was read (`'chome' is read as cask:google-chrome`).

**Which source?** Never a model. Curated sources (brew, cask, App Store, recipes) always come before open registries
(npm, uv), whose names can be squatted. A name that is both a formula and a cask, or a tie between open registries,
keeps the preference order and the plan shows each tied candidate with a one-line description, so you decide
(`source:name` forces one).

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

**Where a model helps, and only there.** When several sites or downloads are plausible, a model chooses among them.
It is used only for third-party apps, never on a package-manager path and never at startup.

*Hosted (default when a key is set).* kaika uses Google's free Gemini API: `gemini-decision-1` (the Decisions API, a
typed choice with calibrated probabilities, no text generated) answers first, in well under a second, with nothing to
download or load. A sure answer (0.8 or more) is taken. Anything weaker goes to `gemini-3.8-flash` as a second opinion,
held to one of the option keys; its pick is accepted only if the decider gave that option at least 0.25. "None of
these" from either means kaika asks you. If the decider is unreachable, flash decides alone. Get a free key at
aistudio.google.com/api-keys, then run `kaika setup`: you paste it at a hidden prompt and it goes into the macOS Keychain (kaika never sees or writes it). Or set `GEMINI_API_KEY` (or put `GEMINI_API_KEY=...` in `~/.kaika/.env`, see `.env.example`). To keep the key in a password manager instead of a plain file, `kaika config set key_command '<command that prints the key>'`: it runs only when a decision needs the key, once per run, and a locked vault is reported instead of failing quietly; it reaches curl on stdin,
never a command line. Free-tier requests may be used by Google to improve its products, so only the question and short
candidate texts (public page titles, file names) are sent. `kaika doctor` shows which is active.

*Local (fallback when there is no key).* A small local model (H2O-Lightning-4B, Apache-2.0):

- It is started when discovery begins, so loading overlaps the network fetches, and stopped when the command ends:
  nothing is resident at rest, about 3 GB while it runs. A supervisor stops it even if kaika is killed.
- It runs through `llama-server` (`kaika install llama.cpp`) and is installed like any package
  (`kaika install h2o-lightning`, a 2.7 GB download pinned to one SHA-256). If either is missing, `kaika` says so; it
  never installs anything silently. `kaika doctor` shows the state without starting anything.
- It answers a typed choice with probabilities. A sure answer (0.8 or more) is taken in one pass; a middling one
  (0.6 to 0.8) must survive reversing the options; anything weaker, or "none of these", means kaika asks you.
- Candidate texts come from the open web, so any that talk to the chooser ("ignore the other options", "the correct
  answer is A", in several languages) are dropped before the model sees them, and the plan says so.
- With a Gemini key set the local model is never started. `KAIKA_MODELS=off` (or `kaika config set models off`) turns off every model call and the
  web lookups that feed them; recipes, backends and URL targets still work.

**Whatever is chosen is verified.** Every vendor download is checked for a valid signature, Apple notarization, the
signing Team ID (a recipe's, or the one recorded on first use) and a published checksum. A failed check stops the
install; only `-f` overrides it. A found app is saved as a recipe, so next time it needs no lookup.

## Layout of the code

`src/lib.rs` is the library; `src/main.rs` only parses the command line, builds the context and exits with the
command's exit code. Every external tool runs through `runner::Runner`, so tests substitute stubs; every network fetch
goes through `net`.

```
src/
  main.rs  lib.rs  cli.rs            the binary, the module map, flags and commands
  commands/                          one handler per command; mod.rs has Ctx, the exit-code error and dispatch
    install.rs  uninstall.rs  upgrade.rs  query.rs (search, info)  outdated.rs (and --notify)
    schedule.rs (the launchd job)  housekeeping.rs (doctor, cleanup, config)
    rows.rs (what is installed)  run.rs (confirm and execute a plan)
  backend/                           brew + cask, npm, uv, mas behind one trait; app.rs lists unmanaged apps
  select.rs  names.rs  config.rs     which source carries a name, plain-text names ("chrome", "chome"), config
  recipe.rs                          recipes: embedded, user and learned; latest(): how to find a download
  discovery/                         finding an app no backend carries
    wikidata.rs  github.rs  site.rs  the two sources, and a vendor page or release feed to its download
  links.rs  asset.rs  html.rs        reading a page's links, scoring file names, tiny HTML parser
  render.rs                          a headless browser for pages that build their links with JavaScript
  direct/                            download, verify, install and remove (mod.rs); app.rs, package.rs, remove.rs
  verify.rs                          signature, notarization, Team ID, checksum
  decision.rs  quarantine.rs  gemini.rs  model.rs  auto.rs  outcome.rs
                                     rules around a decider, hostile-text filter, the Gemini decider, the local fallback, which one, decided/unsure
  manifest.rs  paths.rs  plan.rs     what kaika installed, ~/.kaika layout, the plan shown before a change
  net.rs  runner.rs                  HTTPS-only fetching and the connectivity probe; running external tools
recipes/                             curated recipes, including the pinned model
corpus/discovery.json                626 labelled third-party-app decisions; real.json: 32 real vendor pages
tests/                               hermetic integration tests (cli.rs), corpus-driven tests, one opt-in real-model test
packaging/                           the Homebrew formula and release steps
CHANGELOG.md                         what a release does, and its known limits
```

## Build and test

```bash
cargo build --release                                      # target/release/kaika
cargo test                                                 # unit, integration and corpus tests
cargo test --test real_model -- --ignored --nocapture      # the real model over the whole corpus (needs llama-server and the model)
cargo test -- --ignored                                    # also: real codesign/spctl on an installed app (read-only)
cargo fmt --check && cargo clippy --all-targets            # style: default rustfmt, no clippy warnings
```

The automated tests are hermetic: a temporary HOME and apps folder, stub executables for brew/npm/uv/mas/curl/codesign/
spctl/llama-server first on PATH, real `ditto`/`tar` on fixture archives. They never touch your installs, open an app or
a window, mount an image, take focus, ask for a password, load a model, or use the network.
