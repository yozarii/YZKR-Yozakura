# Changelog

## 0.1.0 (2026-12-11)

The first release. kaika is one command-line tool for coordinating, installing, upgrading and removing software across
package managers, vendor sites, feeds and browser add-ons on an Apple-silicon Mac.

### What it does

- **Accurate Mac App Store checks.** Queries Apple's catalog with `entity=desktopSoftware` so Universal Purchase / Mac
  Catalyst apps report their macOS build (never the iOS build), and honors macOS ICU region overrides (`@rg=`) when
  selecting the storefront.
- **Grounded open-web source discovery.** When registries, Wikidata and GitHub miss, `kaika install` and `kaika adopt`
  use Gemini Google Search grounding (`gemini-3.8-flash`) to find candidate vendor sites — still passing every URL
  through quarantine, download scoring and Team ID / signature / checksum verification.
- **TCC-safe browser add-on tracking.** Distinguishes `PermissionDenied` (such as macOS `com.apple.macl` App Data
  protection under `launchd`) from an empty extensions folder so background refreshes never wipe adopted extensions, and
  skips Chromium browser themes and pre-installed default extensions.
- **Sub-app reclassification.** Helper apps nested under another installed app's bundle ID are automatically
  reclassified as `system` instead of showing as missing an update source.

- **Hide, pin and block.** `kaika hide`, `pin` and `block` (with `unhide`, `unpin`, `unblock`) decide what is listed,
  upgraded and installed.
- **New installs are pointed out**, including the launch agents and daemons installers leave behind.
- **Updates are checked at the source.** Every app is compared with what is on disk, using the App Store, the update
  feed the app declares or its cask and vendor releases; App Store apps and Rust toolchains are covered too.
- **`kaika status`** shows how much is installed, what has updates and what is waiting to be adopted.
- **Adopting is yours to decide.** `kaika adopt <name>` or `--all` takes things in; `config set adopt on` restores
  doing it by itself.
- **Answers are ready.** With `kaika schedule on` a watching job keeps `list`, `status` and `outdated` saved.
- **Self-updating casks are upgraded too.**
- **`list` is quick.** The package managers are asked once, all at the same time, and Gemini groups new items in the
  background instead of keeping the list waiting.

- **`upgrade --all` goes on.** Self-updating apps are no longer handed to Homebrew, an app Homebrew cannot take over is
  left as it is, and one failed step no longer stops the others.

- **`upgrade --all` only runs what has something to do.** A backend with nothing outdated adds no step (and no
  administrator prompt), a held-back package is named in a warning, and a cask that Homebrew records ahead of the app on
  disk (an interrupted upgrade) is reinstalled, since `brew upgrade` sees nothing to do there.

- **`kaika restart --all`** quits every running app as its Quit menu would, then opens them again in the background.
  The terminal kaika runs in (and any other app it runs inside) stays; an app that asks to save stays open too.

- **Files added to an app survive its updates.** What a mod loader (such as Sine in Zen) puts inside an app is kept
  and put back after `upgrade`, or by the background job when the app updated itself.

- **A download URL names its app**, not the storage host it is served from.

- **Browser extensions can be installed** into Zen and Firefox from Mozilla's store (checksum verified) and into Chrome
  from the Web Store, by name or store address.

- **Browser add-ons can be uninstalled.** Firefox and Zen extensions and Sine mods go to the Trash, with the browser
  quit and reopened around it; for Chrome, Brave and Edge kaika opens the extension's page.

- **One kaika changes the records at a time**, and apps in subfolders of the applications folders are found.

- **Missing tools come along.** An install that needs Homebrew, Node, `uv`, `mas`, `cargo` or an editor asks for it and
  puts it in the same plan.
- **A grouped list.** On a terminal `kaika list` shows groups in columns and folds runtimes, libraries and add-ons;
  `kaika list <group>` or `--all` opens them. Gemini picks the groups from the names. Long lines wrap with an indent.
- **Everything is listed**: existing packages (also `pip` and `cargo`), hand-copied programs, browser extensions and
  Sine mods, and macOS's own apps (never removed).
- **Plugin-style queries and editor extensions** for VS Code, Cursor and Windsurf (`prettier vscode ext`); mod
  managers such as `sine mod mgr`.
- **First-run setup.** `kaika setup` installs what is missing (Homebrew with its Command Line Tools, Node, `mas`, `uv`)
  from one plan, offers Python, and walks you through a free Gemini key with a test call. A Mac without Homebrew gets it
  before its first install.
- **Homebrew-style output.** `==>` headings for resolving, the numbered plan, each step and what was verified, with a
  progress bar for downloads and a closing summary that says how to undo an install. `-q` and `--json` stay terse.
- **One-key confirmations.** As in Homebrew, press `y` or `n`; no Return needed.
- **Bare installer programs.** A GitHub release that ships a plain Mac executable (`sine-osx-arm64`) installs it after
  checking the published checksum; running it is asked separately, never by `-y`. `kaika install sine` is built in.
- **One front door.** `kaika install | uninstall | upgrade | update | list | search | info | outdated | doctor |
  cleanup | schedule | config`. It picks the backend (Homebrew formula or cask, npm, uv, the App Store through `mas`),
  always preferring curated sources over open registries, and shows the plan before it changes anything.
- **Plain-text names.** `chrome`, `vscode`, `"Sublime Merge"`, a typo: matched against reviewed Homebrew formulae and
  casks; a guess at a typo is never confirmed by `-y`. `source:name` forces a backend.
- **Apps no backend carries.** The vendor's site is found through Wikidata, GitHub, an https URL you give, or Gemini
  Google Search grounding; its download is picked by a deterministic score, and Google's free Gemini API
  (`gemini-decision-1`, then `gemini-3.8-flash` as a second opinion) decides only when candidates are ambiguous.
  `KAIKA_MODELS=off` (or `kaika config set models off`) keeps everything 100% local.
- **Verification.** Every vendor download is checked for signature, notarization, the signing Team ID (a recipe's, or
  the one recorded on first use) and a published checksum. A failure installs nothing (exit 3); only `-f` overrides it.
  Redirects may not leave https. Text from the web that tries to talk to the chooser is dropped before the model sees it.
- **Update suggestions.** `kaika schedule on [--at HH:MM]` installs a launchd job that checks once a day and posts a
  notification. It never installs anything; you run `kaika upgrade --all`.
- **State** lives in one folder, `~/.kaika` (`KAIKA_HOME`); apps go to `/Applications`.
- **Exit codes** 0 ok, 1 failure, 2 usage, 3 verification failed, 4 needs confirmation but no terminal, 69 offline.

### Known limits

- **Vendor-page accuracy is measured, not gated.** On 32 real vendor download pages (`corpus/real.json`) the
  deterministic choice is right for 21. The misses are bare archive names with no system in them, an unversioned file
  against a versioned older-macOS one (Itsycal), and arm64 against the universal build (Wireshark, Audacity). A wrong
  pick fails verification and installs nothing, but kaika then asks you or stops; it does not always find the right file.
- **The model gate is synthetic.** The 95% / 1% release gates apply to 626 labelled cases written for this project
  (`corpus/discovery.json`), not to the open web. The real-model test is opt-in (`cargo test --test real_model --
  --ignored`) and is not part of `cargo test` or CI.
- **The daily check is opt-in.** Nothing is scheduled until you run `kaika schedule on`.
- **A `.pkg` can be raced.** The file is fingerprinted before the checks and again just before `sudo installer`, and a
  change is refused even with `-f`. That narrows the window; it cannot close it against another process running as the
  same user.
- Archive path safety relies on `ditto` and `tar`'s own defaults; kaika does not re-check what they extract.
- App Store installs go through `mas`, need an Apple ID already signed in to the App Store app, and need administrator
  rights that `mas` asks for itself.
- Apple silicon is the tested target. The formula builds from source, so an Intel Mac may build it, but it has not
  been tried.
- Unsigned: the binary is not notarized (installed through Homebrew it is not quarantined).

The living design document is in `docs/design/kaika.md` (with historical v0 drafts in `docs/design/archive/`).
