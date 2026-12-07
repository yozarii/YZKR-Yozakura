//! Integration tests for editor extensions, browser add-ons, Sine mods, and Gemini grouping.
mod support;
use predicates::prelude::*;
use support::{Match, Sandbox, bare_release, eventually, sandbox, zen_profile};

// ---------- plugin-style queries ----------

fn with_vscode(s: &Sandbox, results: &str) {
    s.stub("code", 0, Match::Exact);
    s.custom_stub(
        "curl",
        &format!("case \"$*\" in *extensionquery*) printf '%s' '{results}' ;; esac"),
    );
}

const PRETTIER: &str = r#"{"results":[{"extensions":[{"publisher":{"publisherName":"esbenp","isDomainVerified":true},"extensionName":"prettier-vscode","displayName":"Prettier - Code formatter","statistics":[{"statisticName":"install","value":70000000}]},{"publisher":{"publisherName":"rvest","isDomainVerified":false},"extensionName":"vs-code-prettier-eslint","displayName":"Prettier ESLint","statistics":[{"statisticName":"install","value":4000000}]}]}]}"#;

#[test]
fn a_plugin_query_finds_the_editor_extension_and_installs_it() {
    let s = sandbox();
    with_vscode(&s, PRETTIER);
    s.cmd()
        .args(["install", "prettier vscode ext", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "code --install-extension esbenp.prettier-vscode",
        ));
    assert!(
        s.calls()
            .contains("code --install-extension esbenp.prettier-vscode")
    );
    assert!(
        s.manifest().contains("source = \"vscode\""),
        "{}",
        s.manifest()
    );
}

#[test]
fn a_vague_extension_name_lists_the_choices_and_installs_nothing() {
    let s = sandbox();
    with_vscode(&s, PRETTIER);
    s.cmd()
        .args(["install", "formatter extension", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains(
            "kaika install vscode:esbenp.prettier-vscode",
        ));
    assert!(!s.calls().contains("--install-extension"));
}

#[test]
fn an_editor_extension_can_be_named_listed_and_removed() {
    let s = sandbox();
    s.stub("code", 0, Match::Exact);
    s.reply(
        "code --list-extensions --show-versions",
        "ms-python.python@1.2.3\n",
    );
    s.cmd()
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("ms-python.python"));
    s.cmd()
        .args(["uninstall", "ms-python.python", "-y"])
        .assert()
        .success();
    assert!(
        s.calls()
            .contains("code --uninstall-extension ms-python.python")
    );
    s.cmd()
        .args(["install", "vscode:ms-python.python", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "code --install-extension ms-python.python",
        ));
}

#[test]
fn unquoted_sine_mod_mgr_is_read_as_one_query() {
    let s = sandbox();
    let api = bare_release(&s, true);
    s.recipe("sine.toml", "name = \"sine\"\ngithub = \"o/tool\"\n");
    s.cmd()
        .env("KAIKA_GITHUB_API", Sandbox::url(&api))
        .args(["install", "sine", "mod", "mgr", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("==> Resolving \"sine mod mgr\"")
                .and(predicate::str::contains("==> Plan: install sine mod mgr\n"))
                .and(predicate::str::contains("download and install sine v2.3.3")),
        );
}

#[test]
fn plugin_kinds_that_are_not_built_yet_say_so_and_change_nothing() {
    let s = sandbox();
    s.cmd()
        .args(["install", "gmail claude code mcp", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("not built yet"));
}

fn grouped_list(s: &Sandbox, args: &[&str]) -> assert_cmd::assert::Assert {
    s.cmd()
        .env("COLUMNS", "80")
        .env("KAIKA_MODELS", "on")
        .env("GEMINI_API_KEY", "k")
        .args(args.to_vec())
        .assert()
        .success()
}

#[test]
fn on_a_terminal_the_list_never_waits_for_gemini_and_is_grouped_the_next_time() {
    let s = sandbox();
    s.reply("brew leaves", "node\nripgrep\n")
        .reply("brew list --formula --versions", "node 26\nripgrep 14\n");
    let answer = serde_json::json!({"candidates":[{"content":{"parts":[{"text": serde_json::json!([
        {"item":"brew:node","group":"Runtimes & package managers"},
        {"item":"brew:ripgrep","group":"Developer tools"}]).to_string()}]}}]});
    // Gemini answers only once it is let go, as slowly as it likes.
    let release = s.root.path().join("release");
    s.custom_stub(
        "curl",
        &format!(
            "case \"$*\" in *-K*) cat >/dev/null; i=0; while [ ! -f '{}' ] && [ $i -lt 200 ]; do sleep 0.1; i=$((i+1)); done; printf '%s' '{answer}' ;; esac",
            release.display()
        ),
    );
    let started = std::time::Instant::now();
    grouped_list(&s, &["list"]).stdout(
        predicate::str::contains("==> Developer tools (2)")
            .and(predicate::str::contains("in the background")),
    );
    assert!(started.elapsed().as_secs() < 10, "list waited for Gemini");
    std::fs::write(&release, "").unwrap();
    let groups = s.kaika_home().join("groups.toml");
    eventually("the groups are saved", || groups.exists());
    grouped_list(&s, &["list"]).stdout(
        predicate::str::contains("==> Developer tools (1)\nripgrep")
            .and(predicate::str::contains("Runtimes & package managers (1)"))
            .and(predicate::str::contains("node\n").not())
            .and(predicate::str::contains("in the background").not()),
    );
    grouped_list(&s, &["list", "runtimes"])
        .stdout(predicate::str::contains("node").and(predicate::str::contains("26")));
    // Remembered: asked only once.
    assert_eq!(s.calls().matches("-K -").count(), 1, "{}", s.calls());
}

#[test]
fn a_grouping_that_failed_is_explained_and_not_retried_at_once() {
    let s = sandbox();
    s.reply("brew leaves", "ripgrep\n")
        .reply("brew list --formula --versions", "ripgrep 14\n");
    s.custom_stub(
        "curl",
        "case \"$*\" in *-K*) cat >/dev/null; printf '%s' '{\"error\":{\"message\":\"quota used up\"}}' ;; esac",
    );
    grouped_list(&s, &["list"]);
    let failed = s.kaika_home().join("groups.error");
    eventually("the failure is noted", || failed.exists());
    grouped_list(&s, &["list"]).stdout(
        predicate::str::contains("Grouped by source only")
            .and(predicate::str::contains("quota used up")),
    );
    assert_eq!(s.calls().matches("-K -").count(), 1, "{}", s.calls());
}

#[test]
fn a_zen_extension_is_moved_to_the_trash_and_leaves_the_list() {
    let s = sandbox();
    let p = zen_profile(&s);
    s.cmd()
        .args(["uninstall", "uBO Lite", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("removed uBO Lite"));
    assert!(!p.join("extensions/ub@x.xpi").exists());
    assert!(s.home.join(".Trash/ub@x.xpi").exists());
    s.cmd()
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("uBO Lite").not());
    assert!(!s.calls().contains("osascript"), "{}", s.calls());
}

#[test]
fn an_open_browser_is_quit_for_the_removal_and_opened_again() {
    let s = sandbox();
    let p = zen_profile(&s);
    s.custom_stub(
        "pgrep",
        "if [ -f \"$KAIKA_STUB_DIR/quit\" ]; then exit 1; fi; echo 123",
    );
    s.custom_stub("osascript", "touch \"$KAIKA_STUB_DIR/quit\"");
    s.cmd()
        .args(["uninstall", "uBO Lite", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("quit Zen"));
    assert!(!s.calls().contains("osascript"));
    s.cmd()
        .args(["uninstall", "uBO Lite", "-y"])
        .assert()
        .success();
    let c = s.calls();
    assert!(
        c.contains("tell application \"Zen\" to quit") && c.contains("open -a Zen"),
        "{c}"
    );
    assert!(!p.join("extensions/ub@x.xpi").exists());
}

#[test]
fn nothing_is_removed_while_the_browser_will_not_quit() {
    let s = sandbox();
    let p = zen_profile(&s);
    s.custom_stub("pgrep", "echo 123");
    s.cmd()
        .args(["uninstall", "uBO Lite", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("still open"));
    assert!(p.join("extensions/ub@x.xpi").exists());
}

#[test]
fn a_sine_mod_is_removed_with_its_entry_and_its_style_import() {
    let s = sandbox();
    let p = zen_profile(&s);
    s.cmd()
        .args(["uninstall", "Nebula", "-y"])
        .assert()
        .success();
    assert!(!p.join("chrome/sine-mods/Nebula").exists());
    let mods = std::fs::read_to_string(p.join("chrome/sine-mods/mods.json")).unwrap();
    assert!(!mods.contains("Nebula") && mods.contains("Other"), "{mods}");
    let css = std::fs::read_to_string(p.join("chrome/sine-mods/chrome.css")).unwrap();
    assert!(!css.contains("Nebula") && css.contains("Other"), "{css}");
}

#[test]
fn a_chrome_extension_opens_its_page_for_the_last_click() {
    let s = sandbox();
    let id = "abcdefghijklmnopabcdefghijklmnop";
    let d = s
        .home
        .join("Library/Application Support/Google/Chrome/Default/Extensions")
        .join(id)
        .join("1.0");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("manifest.json"), r#"{"name":"Birds","version":"1"}"#).unwrap();
    s.cmd()
        .env("KAIKA_ASSUME_TTY", "1")
        .args(["uninstall", "Birds"])
        .write_stdin("y")
        .assert()
        .success();
    assert!(
        s.calls().contains(&format!("chrome://extensions/?id={id}")),
        "{}",
        s.calls()
    );
    assert!(d.exists(), "kaika must not delete inside Chrome's profile");
}

/// Zen is installed, has run once, and Mozilla's store answers with uBO Lite and a lookalike.
fn zen_and_the_store(s: &Sandbox) -> std::path::PathBuf {
    std::fs::create_dir_all(s.apps.join("Zen.app")).unwrap();
    let zen = s.home.join("Library/Application Support/zen");
    let profile = zen.join("Profiles/p.main");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::create_dir_all(zen.join("Profiles/p.old")).unwrap();
    std::fs::write(
        zen.join("installs.ini"),
        "[ABC]\nDefault=Profiles/p.main\nLocked=1\n",
    )
    .unwrap();
    let xpi = s.root.path().join("ubol.xpi");
    std::fs::write(&xpi, "a signed zip").unwrap();
    let sum = std::process::Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(&xpi)
        .output()
        .unwrap();
    let sum = String::from_utf8_lossy(&sum.stdout)[..64].to_string();
    let found = serde_json::json!({"results": [
        {"guid":"ubol@x","slug":"ubol","name":{"en-US":"uBO Lite"},"average_daily_users":30000,
         "promoted":[{"category":"recommended"}],
         "current_version":{"version":"2.0","file":{"url": Sandbox::url(&xpi),"hash": format!("sha256:{sum}")}}},
        {"guid":"fake@x","slug":"fake","name":{"en-US":"uBO Lite Pro"},"average_daily_users":5,"promoted":[],
         "current_version":{"version":"1","file":{"url": Sandbox::url(&xpi),"hash":"sha256:00"}}}
    ]});
    std::fs::write(s.resp.join("amo.json"), found.to_string()).unwrap();
    s.custom_stub(
        "curl",
        r#"case "$*" in
*file://*) exec /usr/bin/curl "$@" ;;
*addons.mozilla.org/api*) cat "$KAIKA_STUB_DIR/amo.json" ;;
*chromewebstore.google.com/search*) printf '<a href="./detail/dark-reader/eimadpbcbfnmbkopoojfekhnkhdbieeh"></a><a href="./detail/dark-theme/aaaabbbbccccddddeeeeffffgggghhhh"></a>' ;;
esac"#,
    );
    profile
}

#[test]
fn an_extension_is_installed_into_zens_own_profile() {
    let s = sandbox();
    let profile = zen_and_the_store(&s);
    s.cmd()
        .args(["install", "ubo lite zen ext", "-y"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("added uBO Lite")
                .and(predicate::str::contains("switched off")),
        );
    assert!(profile.join("extensions/ubol@x.xpi").exists());
}

#[test]
fn a_download_that_does_not_match_the_stores_checksum_is_not_installed() {
    let s = sandbox();
    let profile = zen_and_the_store(&s);
    std::fs::write(s.root.path().join("ubol.xpi"), "tampered").unwrap();
    s.cmd()
        .args(["install", "ubo lite zen ext", "-y"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("checksum"));
    assert!(!profile.join("extensions/ubol@x.xpi").exists());
}

#[test]
fn a_chrome_extension_is_installed_through_chromes_external_extensions_and_removed_again() {
    let s = sandbox();
    zen_and_the_store(&s);
    std::fs::create_dir_all(s.apps.join("Google Chrome.app")).unwrap();
    let chrome = s.home.join("Library/Application Support/Google/Chrome");
    let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
    let file = chrome.join(format!("External Extensions/{id}.json"));
    // A name alone is never installed unseen: the Web Store gives no way to tell a lookalike.
    s.cmd()
        .args(["install", "dark reader chrome ext", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains(id));
    assert!(!file.exists());
    s.cmd()
        .args(["install", &format!("chrome:{id}"), "-y"])
        .assert()
        .success();
    let json = std::fs::read_to_string(&file).unwrap();
    assert!(
        json.contains("clients2.google.com/service/update2/crx"),
        "{json}"
    );
    // Once Chrome has installed it, kaika can take it out again.
    let d = chrome.join("Default/Extensions").join(id).join("1.0");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("manifest.json"),
        r#"{"name":"Dark Reader","version":"1"}"#,
    )
    .unwrap();
    s.cmd()
        .args(["uninstall", "Dark Reader", "-y"])
        .assert()
        .success();
    assert!(!file.exists());
}

#[test]
fn an_extension_for_an_unnamed_browser_asks_which() {
    let s = sandbox();
    zen_and_the_store(&s);
    std::fs::create_dir_all(s.apps.join("Google Chrome.app")).unwrap();
    s.cmd()
        .args(["install", "ubo lite browser ext", "-n"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("zen, chrome"));
}
