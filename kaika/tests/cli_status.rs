//! Integration tests for scheduling, adoption, status, version checks, holds, restart, and app additions.
mod support;
use predicates::prelude::*;
use support::{
    Sandbox, adopting_by_itself, app_at, cask_json, eventually, outdated_everywhere, plist_keys,
    popularity, sandbox, stdout_of, zen_profile,
};

// ---------- scheduled upgrades (launchd) ----------

fn agent(s: &Sandbox) -> std::path::PathBuf {
    s.home.join("Library/LaunchAgents/io.kaika.upgrade.plist")
}

#[test]
fn schedule_on_writes_the_agent_and_loads_it_with_launchctl() {
    let s = sandbox();
    s.cmd()
        .args(["schedule", "on", "--at", "04:15"])
        .assert()
        .success()
        .stdout(predicate::str::contains("daily at 04:15"));
    let plist = std::fs::read_to_string(agent(&s)).unwrap();
    assert!(
        plist.contains("<string>--notify</string>")
            && !plist.contains("--yes")
            && plist.contains("<integer>4</integer>")
            && plist.contains("<integer>15</integer>"),
        "{plist}"
    );
    assert!(
        s.calls().contains("launchctl bootstrap gui/"),
        "{}",
        s.calls()
    );
}

#[test]
fn schedule_status_reads_back_what_is_scheduled() {
    let s = sandbox();
    s.cmd()
        .arg("schedule")
        .assert()
        .success()
        .stdout(predicate::str::contains("not scheduled"));
    s.cmd().args(["schedule", "on"]).assert().success();
    s.cmd()
        .args(["schedule", "status"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("every day at 03:00")
                .and(predicate::str::contains("installs nothing")),
        );
    s.cmd()
        .arg("doctor")
        .assert()
        .success()
        .stdout(predicate::str::contains("daily update check scheduled"));
}

#[test]
fn schedule_off_unloads_and_removes_it_and_is_harmless_when_nothing_is_scheduled() {
    let s = sandbox();
    s.cmd()
        .args(["schedule", "off"])
        .assert()
        .success()
        .stdout(predicate::str::contains("not scheduled"));
    s.cmd().args(["schedule", "on"]).assert().success();
    s.cmd().args(["schedule", "off"]).assert().success();
    assert!(!agent(&s).exists());
    assert!(s.calls().contains("launchctl bootout"), "{}", s.calls());
}

#[test]
fn schedule_dry_run_changes_nothing() {
    let s = sandbox();
    s.cmd()
        .args(["schedule", "on", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("would"));
    assert!(!agent(&s).exists());
    assert!(!s.calls().contains("launchctl"), "{}", s.calls());
}

#[test]
fn a_bad_time_is_a_usage_error_and_a_failed_load_is_reported() {
    let s = sandbox();
    s.cmd()
        .args(["schedule", "on", "--at", "25:00"])
        .assert()
        .code(2);
    assert!(!agent(&s).exists());
    s.custom_stub("launchctl", "exit 5");
    s.cmd()
        .args(["schedule", "on"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("launchctl could not load"));
}

#[test]
fn a_schedule_that_launchctl_would_not_load_is_not_left_behind_as_scheduled() {
    let s = sandbox();
    s.custom_stub("launchctl", "exit 5");
    s.cmd().args(["schedule", "on"]).assert().code(1);
    assert!(
        !agent(&s).exists(),
        "the plist must not stay if the job never loaded"
    );
    s.cmd()
        .args(["schedule", "status"])
        .assert()
        .success()
        .stdout(predicate::str::contains("not scheduled"));
}

#[test]
fn scheduling_works_offline_because_it_touches_no_network() {
    let s = sandbox();
    s.reply_code(Sandbox::PROBE, 7);
    s.cmd().args(["schedule", "on"]).assert().success();
}

// ---------- the daily check only notifies ----------

fn outdated_jq(s: &Sandbox) {
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
}

#[test]
fn the_daily_check_notifies_once_per_set_of_updates_and_installs_nothing() {
    let s = sandbox();
    outdated_jq(&s);
    s.cmd()
        .args(["outdated", "--notify"])
        .assert()
        .success()
        .stdout(predicate::str::contains("notified"));
    let calls = s.calls();
    assert!(
        calls.contains("osascript -e display notification")
            && calls.contains("kaika upgrade --all"),
        "{calls}"
    );
    assert!(
        !calls.contains("brew upgrade") && !calls.contains("brew install"),
        "{calls}"
    );
    s.cmd()
        .args(["outdated", "--notify"])
        .assert()
        .success()
        .stdout(predicate::str::contains("already notified"));
    assert_eq!(
        s.calls().matches("osascript").count(),
        1,
        "the same updates are announced once"
    );
}

#[test]
fn a_new_update_is_news_again_and_being_up_to_date_resets_it() {
    let s = sandbox();
    outdated_jq(&s);
    s.cmd().args(["outdated", "--notify"]).assert().success();
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.9\n");
    s.cmd().args(["outdated", "--notify"]).assert().success();
    assert_eq!(s.calls().matches("osascript").count(), 2);
    s.reply("brew outdated --formula --verbose", "");
    s.cmd()
        .args(["outdated", "--notify"])
        .assert()
        .success()
        .stdout(predicate::str::contains("up to date"));
    assert!(!s.home.join(".kaika/notified").exists());
    assert_eq!(
        s.calls().matches("osascript").count(),
        2,
        "nothing to say, nothing said"
    );
}

#[test]
fn the_daily_check_stays_quiet_and_exits_69_when_offline() {
    let s = sandbox();
    outdated_jq(&s);
    s.reply_code(Sandbox::PROBE, 7);
    s.cmd().args(["outdated", "--notify"]).assert().code(69);
    assert!(!s.calls().contains("osascript"), "{}", s.calls());
}

#[test]
fn yes_never_confirms_a_guess_at_a_typo_but_a_plan_can_and_a_word_match_may_proceed() {
    let s = sandbox();
    popularity(&s);
    s.cmd()
        .args(["install", "chome", "-y"])
        .assert()
        .code(1)
        .stderr(
            predicate::str::contains("looks like a typo")
                .and(predicate::str::contains("cask:google-chrome")),
        );
    assert!(!s.calls().contains("brew install"), "{}", s.calls());
    s.cmd()
        .args(["install", "chome", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "brew install --cask google-chrome",
        ));
    s.cmd().args(["install", "chrome", "-y"]).assert().success();
    assert!(s.calls().contains("brew install --cask google-chrome"));
}

// ---------- adopting what was installed without kaika ----------

fn outside_app(s: &Sandbox, name: &str, bundle_id: &str, extra: &str) -> std::path::PathBuf {
    let app = s.apps.join(format!("{name}.app"));
    std::fs::create_dir_all(app.join("Contents")).unwrap();
    std::fs::write(
        app.join("Contents/Info.plist"),
        format!(
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{bundle_id}</string>\
             <key>CFBundleShortVersionString</key><string>1.0</string>{extra}</dict></plist>"
        ),
    )
    .unwrap();
    app
}

#[test]
fn an_outside_app_is_adopted_on_sight_and_can_be_uninstalled() {
    let s = sandbox();
    adopting_by_itself(&s);
    let app = outside_app(&s, "Wall Paper", "x.Wallpaper", "");
    s.cmd()
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("==> Adopted Wall Paper"));
    let m = s.manifest();
    assert!(
        m.contains("name = \"Wall Paper\"")
            && m.contains("resolved_by = \"adopted\"")
            && m.contains("version = \"1.0\"")
            && m.contains("team_id = \"ABCDE12345\""),
        "{m}"
    );
    // Only once, and nothing about the app changed.
    s.cmd()
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("Adopted").not());
    assert!(app.exists());
    s.cmd().args(["outdated"]).assert().success();
    s.cmd()
        .args(["upgrade", "Wall Paper", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("no update source"));
    s.cmd()
        .args(["uninstall", "Wall Paper", "-y"])
        .assert()
        .success();
    assert!(!app.exists() && s.home.join(".Trash/Wall Paper.app").exists());
}

#[test]
fn apples_own_apps_and_adoption_switched_off_are_left_alone() {
    let s = sandbox();
    adopting_by_itself(&s);
    outside_app(&s, "Safari", "com.apple.Safari", "");
    s.cmd().arg("list").assert().success();
    assert!(
        s.manifest().contains("source = \"system\""),
        "{}",
        s.manifest()
    );
    s.cmd()
        .args(["uninstall", "Safari", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("part of macOS"));
    std::fs::remove_dir_all(s.apps.join("Safari.app")).unwrap();
    s.cmd().arg("list").assert().success();
    assert!(!s.manifest().contains("Safari"), "{}", s.manifest());
    outside_app(&s, "Other", "x.other", "");
    s.cmd()
        .args(["config", "set", "adopt", "off"])
        .assert()
        .success();
    s.cmd().arg("list").assert().success();
    assert!(!s.manifest().contains("Other"), "{}", s.manifest());
}

#[test]
fn a_dry_run_adopts_nothing() {
    let s = sandbox();
    outside_app(&s, "Other", "x.other", "");
    s.cmd().args(["upgrade", "--all", "-n"]).assert().success();
    assert!(s.manifest().is_empty(), "{}", s.manifest());
}

#[test]
fn an_adopted_app_that_a_cask_carries_is_handed_to_homebrew_on_upgrade() {
    let s = sandbox();
    adopting_by_itself(&s);
    let app = outside_app(&s, "Claude", "com.anthropic.claude", "");
    // A same-named cask for another product must not match.
    outside_app(&s, "Gemini", "com.google.GeminiMacOS", "");
    s.reply(
        "brew info --cask --json=v2 claude",
        r#"{"casks":[{"token":"claude","artifacts":[{"app":["Claude.app"]}]}]}"#,
    )
    .reply(
        "brew info --cask --json=v2 gemini",
        r#"{"casks":[{"token":"gemini","artifacts":[{"app":["Gemini 2.app"]}]}]}"#,
    );
    s.cmd().arg("list").assert().success();
    let m = s.manifest();
    assert!(m.contains("update_source = \"cask:claude\""), "{m}");
    assert!(!m.contains("cask:gemini"), "{m}");
    assert!(
        !s.calls().contains("--adopt"),
        "listing changes nothing in Homebrew"
    );
    s.cmd()
        .args(["upgrade", "Claude", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Undo").not());
    let c = s.calls();
    assert!(
        c.contains("brew install --cask --adopt claude")
            && c.contains("brew upgrade --cask claude"),
        "{c}"
    );
    assert!(
        s.manifest().contains("source = \"cask\""),
        "{}",
        s.manifest()
    );
    assert!(app.exists());
}

#[test]
fn an_adopted_app_with_an_update_feed_is_checked_against_it() {
    let s = sandbox();
    adopting_by_itself(&s);
    outside_app(
        &s,
        "Feedy",
        "x.feedy",
        "<key>SUFeedURL</key><string>https://feedy.example/appcast.xml</string>",
    );
    s.cmd().arg("list").assert().success();
    assert!(
        s.manifest()
            .contains("update_source = \"appcast:https://feedy.example/appcast.xml\"")
    );
    let recipe = std::fs::read_to_string(s.kaika_home().join("recipes/Feedy.toml")).unwrap();
    assert!(
        recipe.contains("appcast = ") && recipe.contains("Feedy.app"),
        "{recipe}"
    );
}

#[test]
fn an_adopted_app_deleted_by_hand_is_forgotten() {
    let s = sandbox();
    let app = outside_app(&s, "Gone", "x.gone", "");
    s.cmd().arg("list").assert().success();
    std::fs::remove_dir_all(app).unwrap();
    s.cmd().arg("list").assert().success();
    assert!(!s.manifest().contains("Gone"), "{}", s.manifest());
}

#[test]
fn packages_hand_copied_programs_and_browser_add_ons_are_all_taken_in() {
    use std::os::unix::fs::PermissionsExt;
    let s = sandbox();
    adopting_by_itself(&s);
    s.reply("brew leaves", "jq\n")
        .reply("brew list --formula --versions", "jq 1.7\n");
    let bin = s.root.path().join("localbin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("handy"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(bin.join("handy"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let profile = s
        .home
        .join("Library/Application Support/zen/Profiles/p.default");
    std::fs::create_dir_all(profile.join("chrome/sine-mods")).unwrap();
    std::fs::write(
        profile.join("extensions.json"),
        r#"{"addons":[{"id":"ub@x","location":"app-profile","version":"1","defaultLocale":{"name":"uBO Lite"}},{"id":"b@x","location":"app-builtin"}]}"#,
    )
    .unwrap();
    std::fs::write(
        profile.join("chrome/sine-mods/mods.json"),
        r#"{"Nebula":{"name":"Nebula","version":"3"}}"#,
    )
    .unwrap();
    s.cmd().arg("list").assert().success().stdout(
        predicate::str::contains("uBO Lite")
            .and(predicate::str::contains("Nebula"))
            .and(predicate::str::contains("handy")),
    );
    let m = s.manifest();
    assert!(
        m.contains("name = \"jq\"") && m.contains("name = \"handy\""),
        "{m}"
    );
    // Without a file in the profile there is nothing kaika may move: the browser has to do it.
    s.cmd()
        .args(["uninstall", "uBO Lite", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("about:addons"));
    s.cmd()
        .args(["uninstall", "handy", "-y"])
        .assert()
        .success();
    assert!(!bin.join("handy").exists() && s.home.join(".Trash/handy").exists());
    // A package removed behind kaika's back is forgotten.
    s.reply("brew leaves", "")
        .reply("brew list --formula --versions", "");
    s.cmd().arg("list").assert().success();
    assert!(!s.manifest().contains("name = \"jq\""), "{}", s.manifest());
}

#[test]
fn installing_takes_in_outside_apps_while_search_skips_adoption() {
    let s = sandbox();
    adopting_by_itself(&s);
    outside_app(&s, "Other", "x.other", "");
    let _ = s.cmd().args(["search", "cowsay"]).assert();
    assert!(
        !s.manifest().contains("name = \"Other\""),
        "search should not run full adoption scan: {}",
        s.manifest()
    );
    let _ = s.cmd().args(["install", "npm:cowsay", "-y"]).assert();
    assert!(
        s.manifest().contains("name = \"Other\""),
        "install should adopt outside apps: {}",
        s.manifest()
    );
}

#[test]
fn apps_in_folders_inside_applications_are_found() {
    let s = sandbox();
    adopting_by_itself(&s);
    let app = outside_app(&s, "Nested", "x.nested", "");
    let folder = s.apps.join("Web Apps");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::rename(&app, folder.join("Nested.app")).unwrap();
    s.cmd().arg("list").assert().success();
    assert!(
        s.manifest().contains("Web Apps/Nested.app"),
        "{}",
        s.manifest()
    );
}

#[test]
fn a_command_that_only_reads_does_not_write_while_another_kaika_is_at_work() {
    let s = sandbox();
    adopting_by_itself(&s);
    outside_app(&s, "Other", "x.other", "");
    std::fs::create_dir_all(s.kaika_home()).unwrap();
    let lock = std::fs::File::create(s.kaika_home().join("lock")).unwrap();
    lock.lock().unwrap();
    s.cmd().arg("list").assert().success();
    assert!(s.manifest().is_empty(), "{}", s.manifest());
    drop(lock);
    s.cmd().arg("list").assert().success();
    assert!(s.manifest().contains("Other"), "{}", s.manifest());
}

#[test]
fn the_schedule_also_watches_what_gets_installed_and_adopts_nothing() {
    let s = sandbox();
    zen_profile(&s);
    let agents = s.home.join("Library/LaunchAgents");
    std::fs::create_dir_all(s.root.path().join("brew/lib/python3.13/site-packages")).unwrap();
    let file = agents.join("io.kaika.watch.plist");
    s.cmd().args(["schedule", "on"]).assert().success();
    let plist = std::fs::read_to_string(&file).unwrap();
    for want in [
        "<key>WatchPaths</key>".to_string(),
        s.apps.display().to_string(),
        "/Cellar</string>".into(),
        "/python3.13/site-packages</string>".into(),
        "/p.default/extensions</string>".into(),
        "/p.default/chrome/sine-mods</string>".into(),
        "<string>refresh</string>".into(),
        "<key>RunAtLoad</key><true/>".into(),
    ] {
        assert!(plist.contains(&want), "{want} missing from {plist}");
    }
    s.cmd().args(["schedule", "off"]).assert().success();
    assert!(!file.exists());
}

/// A Zen profile with one extension and one Sine mod; returns the profile folder.
fn two_adopted_cask_apps(s: &Sandbox, claude_updates_itself: bool) -> std::path::PathBuf {
    let app = outside_app(s, "Claude", "com.anthropic.claude", "");
    outside_app(s, "Gemini", "com.google.gemini", "");
    s.reply(
        "brew info --cask --json=v2 claude",
        &format!(
            r#"{{"casks":[{{"token":"claude","auto_updates":{claude_updates_itself},"artifacts":[{{"app":["Claude.app"]}}]}}]}}"#
        ),
    )
    .reply(
        "brew info --cask --json=v2 gemini",
        r#"{"casks":[{"token":"gemini","artifacts":[{"app":["Gemini.app"]}]}]}"#,
    );
    s.cmd().arg("list").assert().success();
    app
}

#[test]
fn an_app_that_updates_itself_is_not_handed_to_homebrew() {
    let s = sandbox();
    adopting_by_itself(&s);
    two_adopted_cask_apps(&s, true);
    s.cmd().args(["upgrade", "--all", "-y"]).assert().success();
    let c = s.calls();
    assert!(!c.contains("--adopt claude"), "{c}");
    assert!(c.contains("--adopt gemini"), "{c}");
    s.cmd()
        .args(["upgrade", "Claude", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("updates itself"));
    assert!(!s.calls().contains("--adopt claude"));
    s.cmd()
        .args(["upgrade", "Claude", "-y", "-f"])
        .assert()
        .success();
    assert!(s.calls().contains("brew install --cask --adopt claude"));
}

#[test]
fn an_app_homebrew_cannot_take_over_is_left_and_the_upgrade_goes_on() {
    let s = sandbox();
    adopting_by_itself(&s);
    let app = two_adopted_cask_apps(&s, false);
    s.reply_code("brew install --cask --adopt claude", 1);
    s.cmd()
        .args(["upgrade", "--all", "-y"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("left as it is")
                .and(predicate::str::contains("handed Gemini to Homebrew")),
        );
    let c = s.calls();
    assert!(!c.contains("brew upgrade --cask claude"), "{c}");
    assert!(c.contains("brew upgrade --cask gemini"), "{c}");
    assert!(app.exists() && s.manifest().contains("name = \"Claude\""));
    // Not tried again on every run, with its download and password prompt; naming it does try.
    s.cmd().args(["upgrade", "--all", "-y"]).assert().success();
    assert_eq!(s.calls().matches("--adopt claude").count(), 1);
    s.cmd().args(["upgrade", "Claude", "-y"]).assert().success();
    assert_eq!(s.calls().matches("--adopt claude").count(), 2);
}

#[test]
fn one_failing_step_does_not_stop_upgrade_all() {
    let s = sandbox();
    outdated_everywhere(&s);
    s.reply_code("brew upgrade --formula", 1);
    s.cmd()
        .args(["upgrade", "--all", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("brew upgrade --formula"));
    let c = s.calls();
    assert!(
        c.contains("npm update -g") && c.contains("mas upgrade"),
        "{c}"
    );
}

// ---------- adopting on request, status, saved results ----------

/// What `kaika schedule on` leaves behind, as far as the saved results are concerned.
fn watching(s: &Sandbox) {
    let dir = s.home.join("Library/LaunchAgents");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("io.kaika.watch.plist"), "").unwrap();
}

fn one_formula(s: &Sandbox, name: &str, version: &str) {
    s.reply("brew leaves", &format!("{name}\n")).reply(
        "brew list --formula --versions",
        &format!("{name} {version}\n"),
    );
}

#[test]
fn nothing_is_adopted_without_being_asked() {
    let s = sandbox();
    outside_app(&s, "Other", "x.other", "");
    one_formula(&s, "jq", "1.7");
    s.cmd()
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("Other").and(predicate::str::contains("Adopted").not()));
    assert!(!s.manifest().contains("name = "), "{}", s.manifest());
    s.cmd()
        .args(["uninstall", "Other", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("kaika adopt Other"));
}

#[test]
fn adopt_takes_in_what_is_named_or_everything() {
    let s = sandbox();
    outside_app(&s, "Other", "x.other", "");
    one_formula(&s, "jq", "1.7");
    s.cmd().arg("adopt").assert().code(2);
    s.cmd()
        .args(["adopt", "--all", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("adopt Other").and(predicate::str::contains("adopt jq")));
    assert!(!s.manifest().contains("name = "), "{}", s.manifest());
    s.cmd().args(["adopt", "other", "-y"]).assert().success();
    let m = s.manifest();
    assert!(
        m.contains("name = \"Other\"") && !m.contains("name = \"jq\""),
        "{m}"
    );
    s.cmd().args(["adopt", "--all", "-y"]).assert().success();
    assert!(s.manifest().contains("name = \"jq\""), "{}", s.manifest());
    s.cmd()
        .args(["adopt", "--all", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("nothing to adopt"));
}

#[test]
fn upgrading_includes_the_casks_that_update_themselves_and_says_they_are_quit() {
    let s = sandbox();
    s.reply("brew list --cask --versions", "zen 1.0\n").reply(
        "brew outdated --cask --verbose --greedy-auto-updates",
        "zen (1.0) != 1.1\n",
    );
    s.cmd()
        .args(["upgrade", "--all", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("brew upgrade --cask --greedy-auto-updates")
                .and(predicate::str::contains("zen 1.0 -> 1.1"))
                .and(predicate::str::contains("quits a running app")),
        );
    s.cmd()
        .arg("outdated")
        .assert()
        .success()
        .stdout(predicate::str::contains("cask:zen"));
}

#[test]
fn status_counts_what_is_installed_outdated_and_not_adopted() {
    let s = sandbox();
    outside_app(&s, "Other", "x.other", "");
    one_formula(&s, "jq", "1.7");
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.cmd().arg("status").assert().success().stdout(
        predicate::str::contains("==> Installed (2)")
            .and(predicate::str::contains("1 app, 1 command-line tool"))
            .and(predicate::str::contains("==> Updates (1)"))
            .and(predicate::str::contains("brew:jq"))
            .and(predicate::str::contains("==> Needs adopting (2)"))
            .and(predicate::str::contains("app:Other")),
    );
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&s, &["status", "--json"])).unwrap();
    assert_eq!(v["installed"]["total"], 2, "{v}");
    assert_eq!(v["updates"][0]["package"], "brew:jq", "{v}");
    assert_eq!(v["needs_adopting"].as_array().unwrap().len(), 2, "{v}");
}

#[test]
fn while_watching_list_status_and_outdated_answer_from_what_was_saved() {
    let s = sandbox();
    watching(&s);
    one_formula(&s, "jq", "1.7");
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.cmd().arg("refresh").assert().success();
    // Something is installed behind kaika's back: the saved answer comes first, the news the next time.
    one_formula(&s, "fzf", "0.5");
    let first = stdout_of(&s, &["list"]);
    assert!(
        first.contains("jq") && !first.contains("fzf"),
        "not the saved list: {first}"
    );
    eventually("the list is refreshed", || {
        stdout_of(&s, &["list"]).contains("fzf")
    });
}

#[test]
fn saved_updates_are_shown_with_their_age_even_offline() {
    let s = sandbox();
    watching(&s);
    one_formula(&s, "jq", "1.7");
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.cmd().arg("refresh").assert().success();
    s.custom_stub("curl", "exit 7"); // offline
    s.cmd()
        .arg("outdated")
        .assert()
        .success()
        .stdout(predicate::str::contains("brew:jq").and(predicate::str::contains("as of")));
    s.cmd()
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("==> Updates (1)").and(predicate::str::contains("as of")));
    // Upgraded since: no longer an update.
    one_formula(&s, "jq", "1.8");
    s.cmd().args(["list", "--json"]).assert().success();
    s.cmd()
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("==> Updates (0)"));
}

#[test]
fn after_a_change_the_list_is_fresh() {
    let s = sandbox();
    watching(&s);
    one_formula(&s, "jq", "1.7");
    s.cmd().arg("refresh").assert().success();
    s.cmd().args(["uninstall", "jq", "-y"]).assert().success();
    s.reply("brew leaves", "")
        .reply("brew list --formula --versions", "");
    let now = stdout_of(&s, &["list"]);
    assert!(!now.contains("jq"), "{now}");
}

#[test]
fn while_watching_the_status_is_also_kept_in_a_file_for_other_programs() {
    let s = sandbox();
    watching(&s);
    one_formula(&s, "jq", "1.7");
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.cmd().arg("refresh").assert().success();
    let read = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(s.kaika_home().join("status.json")).unwrap())
            .unwrap()
    };
    let v = read();
    assert_eq!(v["installed"]["total"], 1, "{v}");
    assert_eq!(v["updates"][0]["package"], "brew:jq", "{v}");
    assert_eq!(v["needs_adopting"][0], "brew:jq", "{v}");
    assert!(v["checked_at"].is_u64(), "{v}");
    // The same as `status --json` says.
    let said: serde_json::Value =
        serde_json::from_str(&stdout_of(&s, &["status", "--json"])).unwrap();
    for key in ["installed", "updates", "needs_adopting"] {
        assert_eq!(said[key], v[key], "{key}");
    }
}

// ---------- checking apps against their latest versions ----------

fn recorded_app(s: &Sandbox, name: &str, app: &std::path::Path, update_source: &str) {
    std::fs::create_dir_all(s.kaika_home()).unwrap();
    std::fs::write(
        s.kaika_home().join("manifest.toml"),
        format!(
            "[[package]]\nname = \"{name}\"\nsource = \"direct\"\nversion = \"0.9\"\npath = \"{}\"\nreference = \"\"\n\
             team_id = \"\"\nupdate_source = \"{update_source}\"\nresolved_by = \"adopted\"\ninstalled_at = 1\n",
            app.display()
        ),
    )
    .unwrap();
}

#[test]
fn an_app_outside_homebrew_is_checked_against_its_cask_and_waits_to_be_adopted() {
    let s = sandbox();
    let app = app_at(&s, "Gemini", "com.google.gemini", "1.0");
    recorded_app(&s, "Gemini", &app, "cask:google-gemini");
    s.reply(
        "brew info --cask --json=v2 google-gemini",
        &format!(
            r#"{{"casks":[{}]}}"#,
            cask_json("google-gemini", "2.0,99", "https://x/g.dmg", "Gemini.app")
        ),
    );
    s.cmd().arg("status").assert().success().stdout(
        predicate::str::contains("direct:Gemini  1.0 -> 2.0")
            .and(predicate::str::contains("updates itself"))
            .and(predicate::str::contains("==> Needs adopting (1)"))
            .and(predicate::str::contains("direct:Gemini")),
    );
    // The record follows what is really on disk.
    assert!(
        s.manifest().contains("version = \"1.0\""),
        "{}",
        s.manifest()
    );
    s.cmd()
        .args(["adopt", "Gemini", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("hand Gemini to Homebrew"));
}

#[test]
fn a_cask_app_is_judged_by_the_app_on_disk_and_by_its_vendor() {
    let s = sandbox();
    app_at(&s, "Zen", "app.zen", "1.25b");
    app_at(&s, "Mos", "com.mos", "4.4.1");
    s.reply(
        "brew list --cask --versions",
        "firefox 1.0\nmos 4.0\nzen 1.25b\n",
    )
    // Homebrew's own record of Mos is behind: the app updated itself.
    .reply(
        "brew outdated --cask --verbose --greedy-auto-updates",
        "mos (4.0) != 4.4.1\n",
    )
    .reply(
        "brew info --cask --json=v2 firefox mos zen",
        &format!(
            r#"{{"casks":[{},{},{}]}}"#,
            cask_json("firefox", "1.0", "https://x/f.dmg", "Firefox.app"),
            cask_json("mos", "4.4.1,7", "https://x/m.dmg", "Mos.app"),
            cask_json(
                "zen",
                "1.25b",
                "https://github.com/zen-browser/desktop/releases/download/1.25b/zen.dmg",
                "Zen.app"
            )
        ),
    );
    s.custom_stub(
        "curl",
        r#"case "$*" in *repos/zen-browser/desktop/releases/latest*) echo '{"tag_name":"1.25.1b"}' ;; esac"#,
    );
    s.cmd().arg("status").assert().success().stdout(
        predicate::str::contains("cask:zen  1.25b -> 1.25.1b")
            .and(predicate::str::contains("Homebrew does not have it yet"))
            .and(predicate::str::contains("cask:mos  ").not())
            .and(predicate::str::contains("Firefox.app is gone")),
    );
}

#[test]
fn app_store_apps_and_rust_toolchains_are_checked_too() {
    let s = sandbox();
    app_at(&s, "Chat", "x.chat", "1.0");
    s.reply("mas list", "42  Chat  (1.0)\n");
    s.custom_stub("defaults", "echo en_US@rg=atzzzz");
    s.custom_stub(
        "curl",
        r#"case "$*" in *"lookup?id=42&country=at&entity=desktopSoftware"*) echo '{"results":[{"version":"1.1"}]}' ;; esac"#,
    );
    s.custom_stub(
        "rustup",
        "echo 'stable-aarch64 - update available: 1.0.0 (aaa 2026-01-01) -> 1.0.1 (bbb 2026-02-01)'; echo 'rustup - up to date: 1.29'",
    );
    s.cmd().arg("status").assert().success().stdout(
        predicate::str::contains("mas:Chat  1.0 -> 1.1").and(predicate::str::contains(
            "rustup:stable-aarch64  1.0.0 -> 1.0.1",
        )),
    );
}

#[test]
fn apps_nothing_can_check_are_named() {
    let s = sandbox();
    let app = app_at(&s, "Wallper", "x.wallper", "1.0");
    recorded_app(&s, "Wallper", &app, "");
    s.cmd().arg("status").assert().success().stdout(
        predicate::str::contains("cannot be checked").and(predicate::str::contains("Wallper")),
    );
}

#[test]
fn an_app_nobody_recorded_is_checked_against_the_feed_it_declares() {
    let s = sandbox();
    let app = app_at(&s, "Mover", "x.mover", "1.0");
    plist_keys(
        &app,
        "<key>SUFeedURL</key><string>https://x.test/appcast.xml</string>",
    );
    s.custom_stub(
        "curl",
        r#"case "$*" in *x.test/appcast.xml*) cat <<'XML'
<rss><channel>
<item><sparkle:channel>beta</sparkle:channel><sparkle:shortVersionString>2.0</sparkle:shortVersionString></item>
<item><sparkle:version>12</sparkle:version><sparkle:shortVersionString>1.2</sparkle:shortVersionString></item>
<item><enclosure url="https://x.test/m.zip" sparkle:shortVersionString="1.1" sparkle:version="11"/></item>
</channel></rss>
XML
;; esac"#,
    );
    s.cmd().arg("status").assert().success().stdout(
        predicate::str::contains("app:Mover  1.0 -> 1.2")
            .and(predicate::str::contains("updates itself"))
            .and(predicate::str::contains("cannot be checked").not()),
    );
}

#[test]
fn electron_apps_and_store_receipts_are_checked_where_they_point() {
    let s = sandbox();
    let desk = app_at(&s, "Desk", "x.desk", "7.0");
    std::fs::create_dir_all(desk.join("Contents/Resources")).unwrap();
    std::fs::write(
        desk.join("Contents/Resources/app-update.yml"),
        "provider: generic\nurl: https://dl.test/mac/\n",
    )
    .unwrap();
    let skip = app_at(&s, "Skipper", "x.skipper", "2.0");
    std::fs::create_dir_all(skip.join("Contents/_MASReceipt")).unwrap();
    s.custom_stub("defaults", "echo de_AT");
    s.custom_stub(
        "curl",
        r#"case "$*" in
*"dl.test/mac/latest"*) printf 'version: 7.3\nfiles:\n  - url: Desk.zip\n' ;;
*"lookup?bundleId=x.skipper&country=at&entity=desktopSoftware"*) echo '{"results":[{"version":"2.5"}]}' ;;
esac"#,
    );
    s.cmd().arg("status").assert().success().stdout(
        predicate::str::contains("app:Desk  7.0 -> 7.3")
            .and(predicate::str::contains("app:Skipper  2.0 -> 2.5"))
            .and(predicate::str::contains("App Store")),
    );
}

#[test]
fn an_app_that_belongs_to_another_is_not_reported_on_its_own() {
    let s = sandbox();
    app_at(&s, "Drive", "x.drive", "1.0");
    app_at(&s, "Sheets", "x.drive.shortcuts.sheets", "1.0");
    s.cmd()
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "cannot be checked, no source of versions is known: Drive\n",
        ));
}

// ---------- hiding, pinning, blocking, and what is new ----------

#[test]
fn a_hidden_item_is_left_out_until_asked_for() {
    let s = sandbox();
    app_at(&s, "Alpha", "x.alpha", "1.0");
    app_at(&s, "Beta", "x.beta", "1.0");
    s.cmd().args(["hide", "Alpha"]).assert().success();
    let status = stdout_of(&s, &["status"]);
    assert!(
        status.contains("==> Needs adopting (1)")
            && !status.contains("app:Alpha")
            && status.contains("==> Hidden (1)"),
        "{status}"
    );
    assert!(!stdout_of(&s, &["list"]).contains("Alpha"));
    assert!(stdout_of(&s, &["list", "--all"]).contains("Alpha"));
    assert!(stdout_of(&s, &["hide"]).contains("Alpha"));
    s.cmd().args(["unhide", "Alpha"]).assert().success();
    assert!(stdout_of(&s, &["list"]).contains("Alpha"));
    s.cmd()
        .args(["hide", "Nothing"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not installed"));
}

#[test]
fn a_pinned_item_is_not_offered_updates() {
    let s = sandbox();
    one_formula(&s, "jq", "1.7");
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.cmd().args(["pin", "jq"]).assert().success();
    assert!(s.calls().contains("brew pin --formula jq"), "{}", s.calls());
    let status = stdout_of(&s, &["status"]);
    assert!(
        status.contains("==> Updates (0)")
            && status.contains("==> Pinned (1)")
            && status.contains("1.8"),
        "{status}"
    );
    assert!(!stdout_of(&s, &["outdated"]).contains("jq"));
    s.cmd()
        .args(["upgrade", "jq", "-y"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("pinned"));
    s.cmd().args(["unpin", "jq"]).assert().success();
    assert!(s.calls().contains("brew unpin --formula jq"));
    assert!(stdout_of(&s, &["status"]).contains("==> Updates (1)"));
}

#[test]
fn upgrading_everything_goes_around_what_is_pinned() {
    let s = sandbox();
    s.reply("npm ls -g --depth=0 --json", r#"{"dependencies":{"left":{"version":"1.0.0"},"right":{"version":"1.0.0"}}}"#)
        .reply(
            "npm outdated -g --json",
            r#"{"left":{"current":"1.0.0","latest":"2.0.0"},"right":{"current":"1.0.0","latest":"2.0.0"}}"#,
        );
    s.cmd().args(["pin", "npm:left"]).assert().success();
    s.cmd().args(["upgrade", "--all", "-y"]).assert().success();
    let c = s.calls();
    assert!(
        c.lines().any(|l| l.starts_with("npm update -g right"))
            && !c
                .lines()
                .any(|l| l.trim() == "npm update -g" || l.starts_with("npm update -g left")),
        "{c}"
    );
}

#[test]
fn a_blocked_name_is_not_installed_without_force_and_is_pointed_out_when_there() {
    let s = sandbox();
    s.cmd().args(["block", "htop"]).assert().success();
    s.cmd()
        .args(["install", "brew:htop", "-n"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("blocked"));
    s.cmd()
        .args(["install", "brew:htop", "-n", "-f"])
        .assert()
        .success();
    one_formula(&s, "htop", "3.0");
    let status = stdout_of(&s, &["status"]);
    assert!(
        status.contains("==> Blocked but installed (1)") && status.contains("kaika uninstall"),
        "{status}"
    );
    s.cmd().args(["unblock", "htop"]).assert().success();
    assert!(!stdout_of(&s, &["status"]).contains("Blocked"));
}

#[test]
fn what_appears_later_is_reported_as_new_and_announced_once() {
    let s = sandbox();
    watching(&s);
    app_at(&s, "Old", "x.old", "1.0");
    s.cmd().arg("refresh").assert().success();
    assert!(!stdout_of(&s, &["status"]).contains("==> New"));
    assert!(!s.calls().contains("osascript"), "{}", s.calls());
    app_at(&s, "Fresh", "x.fresh", "1.0");
    let agents = s.home.join("Library/LaunchAgents");
    std::fs::write(agents.join("com.x.helper.plist"), "").unwrap();
    s.cmd().arg("refresh").assert().success();
    let told = s.calls();
    let told: Vec<&str> = told
        .lines()
        .filter(|l| l.starts_with("osascript"))
        .collect();
    assert!(
        told.len() == 1 && told[0].contains("Fresh") && told[0].contains("com.x.helper"),
        "{told:?}"
    );
    s.cmd().arg("refresh").assert().success();
    assert_eq!(s.calls().matches("osascript").count(), 1);
    let status = stdout_of(&s, &["status", "--json"]);
    assert!(
        status.contains("app:Fresh")
            && status.contains("service:com.x.helper")
            && !status.contains("\"new\":[\"app:Old"),
        "{status}"
    );
}

#[test]
fn taking_something_in_does_not_make_it_new() {
    let s = sandbox();
    app_at(&s, "Foo", "x.foo", "1.0");
    s.cmd().arg("status").assert().success();
    s.cmd().args(["adopt", "Foo", "-y"]).assert().success();
    let status = stdout_of(&s, &["status"]);
    assert!(!status.contains("==> New"), "{status}");
}

// ---------- restart ----------

const RUNNING: &str = r#" 1) "Ghostty" ASN:0x0-0x3003:
    bundleID="com.mitchellh.ghostty"
    bundle path="/Applications/Ghostty.app"
    pid = 2147483001 token=[sess=1] type="Foreground" flavor=3
 2) "Zen" ASN:0x0-0x4004:
    bundleID="app.zen-browser.zen"
    bundle path="/Applications/Zen.app"
    pid = 2147483002 token=[sess=1] type="Foreground" flavor=3
10) "Mos" ASN:0x0-0x5005:
    bundleID="com.mos"
    bundle path="/Applications/Mos.app"
    pid = 2147483003 token=[sess=1] type="UIElement" flavor=3
"#;

#[test]
fn restart_all_quits_and_reopens_every_app_but_the_terminal_it_runs_in() {
    let s = sandbox();
    s.custom_stub("lsappinfo", &format!("cat <<'EOF'\n{RUNNING}EOF"));
    s.cmd()
        .env("__CFBundleIdentifier", "com.mitchellh.ghostty")
        .args(["restart", "--all", "-y"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("quit and open again: Zen, Mos")
                .and(predicate::str::contains("kaika runs inside it: Ghostty")),
        );
    let c = s.calls();
    assert!(c.contains("osascript -l JavaScript"), "{c}");
    assert!(c.contains("open -g /Applications/Zen.app"), "{c}");
    assert!(c.contains("open -g /Applications/Mos.app"), "{c}");
    assert!(!c.contains("Ghostty.app"), "{c}");
}

#[test]
fn restart_needs_names_or_all_and_does_nothing_for_an_app_that_is_not_running() {
    let s = sandbox();
    s.cmd().args(["restart"]).assert().code(2);
    s.custom_stub("lsappinfo", &format!("cat <<'EOF'\n{RUNNING}EOF"));
    s.cmd()
        .args(["restart", "Nope", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("nothing to restart"));
    assert!(!s.calls().contains("open -g"));
    s.cmd()
        .args(["restart", "zen", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("quit and open again: Zen"));
}

#[test]
fn a_cask_that_homebrew_records_ahead_of_the_app_on_disk_is_reinstalled() {
    let s = sandbox();
    app_at(&s, "Gemini", "com.google.gemini", "1.0");
    s.reply("brew list --cask --versions", "google-gemini 2.0\n")
        .reply(
            "brew info --cask --json=v2 google-gemini",
            &format!(
                r#"{{"casks":[{}]}}"#,
                cask_json("google-gemini", "2.0,99", "https://x/g.dmg", "Gemini.app")
            ),
        );
    s.cmd()
        .args(["upgrade", "--all", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("run: brew reinstall --cask google-gemini")
                .and(predicate::str::contains("Homebrew has 2.0 recorded")),
        );
}

// ---------- files added to apps ----------

#[test]
fn files_added_to_an_app_are_put_back_after_an_update_and_forgotten_when_removed() {
    let s = sandbox();
    // Like codesign: name whatever is in Resources, since the app shipped with nothing there.
    s.custom_stub(
        "codesign",
        r#"for a; do app="$a"; done
find "$app/Contents/Resources" -type f 2>/dev/null | sed 's/^/file added: /'"#,
    );
    let install = |version: &str| {
        let _ = std::fs::remove_dir_all(s.apps.join("Zen.app"));
        app_at(&s, "Zen", "app.zen", version)
    };
    let app = install("1.0");
    let loader = app.join("Contents/Resources/defaults/config.js");
    std::fs::create_dir_all(loader.parent().unwrap()).unwrap();
    std::fs::write(&loader, "load").unwrap();
    s.cmd().arg("refresh").assert().success();

    install("2.0");
    assert!(!loader.exists());
    s.cmd()
        .arg("refresh")
        .assert()
        .success()
        .stdout(predicate::str::contains("Zen: put back files"));
    assert_eq!(std::fs::read_to_string(&loader).unwrap(), "load");

    // Taken out while the app stays the same: it is wanted gone, now and after the next update.
    std::fs::remove_file(&loader).unwrap();
    s.cmd().arg("refresh").assert().success();
    install("3.0");
    s.cmd().arg("refresh").assert().success();
    assert!(!loader.exists());
}

#[test]
fn adopted_sub_apps_are_reclassified_as_system_and_not_shown_as_no_update_source() {
    let s = sandbox();
    app_at(&s, "Drive", "com.example.drive", "135.0");
    let sheets = app_at(&s, "Sheets", "com.example.drive.shortcuts.sheets", "135.0");
    recorded_app(&s, "Sheets", &sheets, "");
    let status = stdout_of(&s, &["status"]);
    assert!(
        !status.contains("No update source") && !status.contains("direct:Sheets"),
        "{status}"
    );
    let m = s.manifest();
    assert!(
        m.contains("name = \"Sheets\"") && m.contains("source = \"system\""),
        "{m}"
    );
    assert!(!m.contains("source = \"direct\""), "{m}");
}

#[test]
fn unreadable_chrome_profile_never_wipes_adopted_extensions_from_manifest() {
    use std::os::unix::fs::PermissionsExt;
    let s = sandbox();
    watching(&s);
    let chrome = s.home.join("Library/Application Support/Google/Chrome");
    let ext = chrome.join("Default/Extensions/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/1.0");
    std::fs::create_dir_all(&ext).unwrap();
    std::fs::write(
        ext.join("manifest.json"),
        r#"{"name":"My Ext","version":"1.2"}"#,
    )
    .unwrap();

    s.cmd().args(["adopt", "--all", "-y"]).assert().success();
    assert!(
        s.manifest().contains("name = \"My Ext\""),
        "{}",
        s.manifest()
    );

    // Simulate a background launchd refresh without macOS TCC access to Chrome's app-data folder.
    std::fs::set_permissions(&chrome, std::fs::Permissions::from_mode(0o000)).unwrap();
    let res = s.cmd().arg("refresh").assert();
    std::fs::set_permissions(&chrome, std::fs::Permissions::from_mode(0o700)).unwrap();
    res.success();

    assert!(
        s.manifest().contains("name = \"My Ext\""),
        "background refresh must not delete adopted extensions when Chrome folder is unreadable: {}",
        s.manifest()
    );
    let status = std::fs::read_to_string(s.home.join(".kaika/status.json")).unwrap();
    assert!(
        status.contains("\"addons\":1"),
        "status.json should preserve unreadable browser's managed addons: {status}"
    );
}

#[test]
fn adopt_discovers_update_source_for_app_with_no_update_source() {
    let s = sandbox();
    let app = app_at(&s, "Wallper", "sandimax.Wallper", "1.13.1");
    recorded_app(&s, "Wallper", &app, "");
    s.custom_stub(
        "curl",
        r#"if printf '%s' "$*" | grep -q -- '-K -'; then
  cat >/dev/null
  printf '%s' '{"candidates":[{"content":{"parts":[{"text":"[{\"url\":\"https://wallper.test/download\",\"title\":\"Wallper official\"}]"}]}}]}'
  exit 0
fi
case "$*" in
  *wallper.test/download*) printf '<a href="/files/Wallper-1.13.1-arm64.dmg">Download</a>' ;;
  *) printf '{}' ;;
esac"#,
    );
    s.cmd()
        .env("KAIKA_MODELS", "on")
        .env("GEMINI_API_KEY", "test-key")
        .args(["adopt", "Wallper", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("updates from its recipe"));
    let m = s.manifest();
    assert!(
        m.contains("update_source = \"recipe:Wallper\""),
        "expected discovered recipe in manifest: {m}"
    );
    let recipe = std::fs::read_to_string(s.home.join(".kaika/recipes/wallper.toml")).unwrap();
    assert!(
        recipe.contains("page = \"https://wallper.test/download\""),
        "{recipe}"
    );
    let status = stdout_of(&s, &["status"]);
    assert!(
        !status.contains("No update source") && !status.contains("cannot be checked"),
        "{status}"
    );
}
