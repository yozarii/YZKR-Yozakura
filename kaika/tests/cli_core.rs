//! Core CLI integration tests: list, search, info, install, uninstall, upgrade, offline, housekeeping, setup.
mod support;
use predicates::prelude::*;
use support::{
    Match, Sandbox, adopting_by_itself, api, browser_path, fixture_recipe, models_on,
    outdated_everywhere, popularity, sandbox, with_ripgrep,
};

// ---------- list, search, info ----------

#[test]
fn list_merges_every_source_and_hides_apps_a_cask_owns() {
    let s = sandbox();
    s.reply("brew leaves", "jq\n")
        .reply("brew list --formula --versions", "jq 1.7\n")
        .reply("brew list --cask --versions", "zen 1.0\n");
    std::fs::create_dir(s.apps.join("Zen.app")).unwrap();
    std::fs::create_dir(s.apps.join("Safari.app")).unwrap();
    let out = s
        .cmd()
        .args(["list", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let rows: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let names: Vec<String> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            format!(
                "{}:{}",
                r["source"].as_str().unwrap(),
                r["name"].as_str().unwrap()
            )
        })
        .collect();
    assert!(
        names.contains(&"brew:jq".into())
            && names.contains(&"cask:zen".into())
            && names.contains(&"app:Safari".into()),
        "{names:?}"
    );
    assert!(!names.contains(&"app:Zen".into()));
}

#[test]
fn search_shows_backend_hits_and_recipes() {
    let s = sandbox();
    s.reply("brew search --formula rect", "rectangle-formula\n");
    s.cmd().args(["search", "rect"]).assert().success().stdout(
        predicate::str::contains("brew:rectangle-formula")
            .and(predicate::str::contains("direct:rectangle")),
    );
}

#[test]
fn search_with_no_results_fails() {
    sandbox()
        .cmd()
        .args(["search", "zzzznothing"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("no results for 'zzzznothing'"));
}

#[test]
fn info_for_an_unknown_name_fails_cleanly() {
    sandbox()
        .cmd()
        .args(["info", "zzzznothing"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("nothing known"));
}

// ---------- install: plan, confirm, force ----------

#[test]
fn dry_run_prints_the_plan_and_changes_nothing() {
    let s = sandbox();
    with_ripgrep(&s);
    s.cmd()
        .args(["install", "ripgrep", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("brew install ripgrep"));
    assert!(!s.calls().contains("brew install"), "{}", s.calls());
    assert!(s.manifest().is_empty());
}

#[test]
fn no_terminal_and_no_yes_exits_4_without_changing_anything() {
    let s = sandbox();
    with_ripgrep(&s);
    s.cmd()
        .args(["install", "ripgrep"])
        .assert()
        .code(4)
        .stdout(predicate::str::contains("brew install ripgrep"))
        .stderr(predicate::str::contains("-y"));
    assert!(!s.calls().contains("brew install"));
}

#[test]
fn force_does_not_skip_the_prompt() {
    let s = sandbox();
    with_ripgrep(&s);
    s.cmd().args(["install", "ripgrep", "-f"]).assert().code(4);
    assert!(!s.calls().contains("brew install"));
}

#[test]
fn yes_runs_the_backend_and_records_the_manifest() {
    let s = sandbox();
    with_ripgrep(&s);
    s.cmd()
        .args(["install", "ripgrep", "-y"])
        .assert()
        .success();
    assert!(s.calls().contains("brew install ripgrep"));
    let m = s.manifest();
    assert!(
        m.contains("name = \"ripgrep\"")
            && m.contains("source = \"brew\"")
            && m.contains("version = \"14.0\""),
        "{m}"
    );
}

#[test]
fn an_interactive_no_cancels_and_a_yes_proceeds() {
    let s = sandbox();
    with_ripgrep(&s);
    s.cmd()
        .env("KAIKA_ASSUME_TTY", "1")
        .write_stdin("n\n")
        .args(["install", "ripgrep"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("cancelled"));
    assert!(!s.calls().contains("brew install"));
    s.cmd()
        .env("KAIKA_ASSUME_TTY", "1")
        .write_stdin("y\n")
        .args(["install", "ripgrep"])
        .assert()
        .success();
    assert!(s.calls().contains("brew install ripgrep"));
}

#[test]
fn an_unknown_name_fails_and_changes_nothing() {
    let s = sandbox();
    s.cmd()
        .args(["install", "zzzznothing", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("no package named"));
    assert!(
        !s.calls().contains("brew install")
            && !s.calls().contains("npm install")
            && !s.calls().contains("mas install")
    );
}

#[test]
fn a_failing_backend_surfaces_and_is_not_recorded() {
    let s = sandbox();
    with_ripgrep(&s);
    s.reply_code("brew install ripgrep", 1);
    s.cmd()
        .args(["install", "ripgrep", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("failed"));
    assert!(!s.manifest().contains("backend lookup"), "{}", s.manifest());
}

#[test]
fn a_name_that_looks_like_an_option_is_a_usage_error_and_reaches_no_backend() {
    let s = sandbox();
    s.cmd()
        .args(["install", "-n", "--", "--cask"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("starts with a dash"));
    s.cmd()
        .args(["install", "-n", "npm:--registry=http://evil.example"])
        .assert()
        .code(2);
    assert!(
        !s.calls().contains("--registry") && !s.calls().contains("brew search"),
        "{}",
        s.calls()
    );
}

#[test]
fn a_bad_source_prefix_is_a_usage_error() {
    sandbox()
        .cmd()
        .args(["install", "gem:requests", "-n"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unknown source 'gem'"));
}

#[test]
fn ambiguous_names_follow_the_preference_order_and_say_so() {
    let s = sandbox();
    s.reply("brew search --formula docker", "docker\n")
        .reply("brew search --cask docker", "docker\n");
    s.cmd()
        .args(["install", "docker", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("brew install docker")
                .and(predicate::str::contains("ambiguous"))
                .and(predicate::str::contains("cask:docker")),
        );
}

#[test]
fn source_prefix_forces_the_backend() {
    let s = sandbox();
    s.reply("brew search --formula docker", "docker\n")
        .reply("brew search --cask docker", "docker\n");
    s.cmd()
        .args(["install", "cask:docker", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("brew install --cask docker"));
}

#[test]
fn config_order_changes_the_winner() {
    let s = sandbox();
    s.reply("brew search --formula docker", "docker\n")
        .reply("brew search --cask docker", "docker\n");
    s.cmd()
        .args(["config", "set", "order", "cask,brew"])
        .assert()
        .success();
    s.cmd()
        .args(["install", "docker", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("brew install --cask docker"));
}

// ---------- uninstall, upgrade ----------

#[test]
fn uninstall_zap_uses_the_casks_own_flag_and_forgets_the_package() {
    let s = sandbox();
    s.reply("brew list --cask --versions", "zen 1.0\n");
    s.cmd()
        .args(["uninstall", "zen", "--zap", "-y"])
        .assert()
        .success();
    assert!(
        s.calls().contains("brew uninstall --cask --zap zen"),
        "{}",
        s.calls()
    );
}

#[test]
fn remove_is_an_alias_for_uninstall() {
    let s = sandbox();
    s.reply("brew list --cask --versions", "zen 1.0\n");
    s.cmd()
        .args(["remove", "zen", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("uninstall --cask zen"));
}

#[test]
fn uninstalling_something_not_installed_fails() {
    sandbox()
        .cmd()
        .args(["uninstall", "ghost", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("not installed"));
}

#[test]
fn a_hand_managed_app_is_listed_but_never_touched() {
    let s = sandbox();
    adopting_by_itself(&s);
    std::fs::create_dir(s.apps.join("Safari.app")).unwrap();
    s.cmd()
        .args(["uninstall", "Safari", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("kaika adopt Safari"));
}

#[test]
fn a_name_in_two_sources_needs_source_prefix() {
    let s = sandbox();
    s.reply("brew leaves", "dup\n")
        .reply("brew list --formula --versions", "dup 1\n")
        .reply("brew list --cask --versions", "dup 2\n");
    s.cmd()
        .args(["uninstall", "dup", "-y"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("source:name"));
}

#[test]
fn upgrade_needs_names_or_all() {
    sandbox()
        .cmd()
        .args(["upgrade"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("--all"));
}

#[test]
fn an_app_store_upgrade_says_up_front_that_administrator_rights_are_needed() {
    let s = sandbox();
    s.reply("mas list", "497799835  Xcode  (15.0)\n");
    s.reply("mas outdated", "497799835  Xcode  (15.0 -> 15.1)\n");
    s.cmd()
        .args(["upgrade", "Xcode", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "mas upgrade 497799835   (needs administrator rights)",
        ));
    s.cmd()
        .args(["upgrade", "--all", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "mas upgrade   (needs administrator rights)",
        ));
}

#[test]
fn upgrade_all_asks_every_backend_that_has_something_to_upgrade() {
    let s = sandbox();
    outdated_everywhere(&s);
    s.cmd().args(["upgrade", "--all", "-y"]).assert().success();
    let c = s.calls();
    for want in [
        "brew upgrade --formula",
        "brew upgrade --cask",
        "npm update -g",
        "uv tool upgrade --all",
        "mas upgrade",
    ] {
        assert!(c.contains(want), "missing {want} in {c}");
    }
}

#[test]
fn a_backend_that_is_not_installed_is_skipped() {
    let s = Sandbox::new();
    s.stub("brew", 0, Match::Exact);
    s.stub("curl", 0, Match::Any); // the connectivity probe must not reach the real network
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.cmd().args(["upgrade", "--all", "-y"]).assert().success();
    assert!(!s.calls().contains("npm") && s.calls().contains("brew upgrade"));
}

// ---------- backend choice: trust and structure, never a model ----------

#[test]
fn a_curated_source_is_never_overruled_by_an_open_registry_and_no_model_is_asked() {
    let s = sandbox();
    s.reply("brew search --formula ripgrep", "ripgrep\n")
        .reply("npm view ripgrep name", "ripgrep\n");
    s.with_gemini_key();
    models_on(&s)
        .args(["install", "ripgrep", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("brew install ripgrep")
                .and(predicate::str::contains("never chosen over brew:ripgrep")),
        );
    assert!(
        !s.calls().contains("-K -"),
        "no model may decide a source: {}",
        s.calls()
    );
}

#[test]
fn a_tie_between_open_registries_keeps_the_order_and_shows_what_each_is() {
    let s = sandbox();
    let head = format!(
        "curl -sfI --proto-redir =https --max-time 10 -A {} https://pypi.org/simple/black/",
        kaika::net::USER_AGENT
    );
    let desc = format!(
        "curl -fsSL --proto-redir =https --max-time 10 -A {} https://pypi.org/pypi/black/json",
        kaika::net::USER_AGENT
    );
    s.reply(&head, "")
        .reply(
            &desc,
            r#"{"info":{"summary":"The uncompromising code formatter."}}"#,
        )
        .reply("npm view black name", "black\n")
        .reply(
            "npm view black description",
            "Helpers missing from JS core\n",
        );
    s.with_gemini_key();
    models_on(&s)
        .args(["install", "black", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("uv tool install black")
                .and(predicate::str::contains(
                    "uv:black (The uncompromising code formatter.)",
                ))
                .and(predicate::str::contains(
                    "npm:black (Helpers missing from JS core)",
                ))
                .and(predicate::str::contains("Use source:name")),
        );
    assert!(
        !s.calls().contains("-K -"),
        "no model may settle a tie of sources"
    );
}

#[test]
fn a_formula_and_a_cask_of_one_name_is_ambiguous_by_structure_with_models_on_or_off() {
    let s = sandbox();
    s.reply("brew search --formula docker", "docker\n")
        .reply("brew search --cask docker", "docker\n");
    s.with_gemini_key();
    for on in [true, false] {
        let mut c = if on { models_on(&s) } else { s.cmd() };
        c.args(["install", "docker", "-n"])
            .assert()
            .success()
            .stdout(
                predicate::str::contains("brew install docker").and(predicate::str::contains(
                    "a command-line tool and a desktop app",
                )),
            );
    }
    assert!(!s.calls().contains("-K -"));
}

// ---------- names the way people type them ----------

#[test]
fn spaces_and_case_still_find_the_hyphenated_package() {
    let s = sandbox();
    s.reply("brew search --cask sublime-merge", "sublime-merge\n");
    s.cmd()
        .args(["install", "Sublime Merge", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "brew install --cask sublime-merge",
        ));
}

// ---------- offline: fail fast, before any solver or model ----------

fn offline() -> Sandbox {
    let s = sandbox();
    s.reply_code(Sandbox::PROBE, 6); // curl exit 6: could not resolve host
    s.with_gemini_key();
    s
}

#[test]
fn offline_network_commands_exit_69_before_anything_starts() {
    let s = offline();
    for args in [
        vec!["install", "ripgrep", "-y"],
        vec!["install", "ghost", "-y"],
        vec!["install", "https://ghost.example/", "-y"],
        vec!["upgrade", "--all", "-y"],
        vec!["update"],
        vec!["outdated"],
        vec!["search", "x"],
    ] {
        models_on(&s).args(args.clone()).assert().code(69).stderr(
            predicate::str::contains("offline")
                .and(predicate::str::contains("nothing was started or changed")),
        );
    }
    let calls = s.calls();
    assert!(
        calls
            .lines()
            .all(|l| l.starts_with("curl -s -o /dev/null -I")),
        "only the probe may run offline:\n{calls}"
    );
    assert!(!calls.contains("brew") && !calls.contains("wikidata.org/w"));
}

#[test]
fn offline_local_commands_still_work() {
    let s = offline();
    s.reply("brew list --cask --versions", "zen 1.0\n");
    for args in [
        vec!["list"],
        vec!["cleanup"],
        vec!["doctor"],
        vec!["config"],
        vec!["uninstall", "zen", "-y"],
        vec!["info", "zen"],
    ] {
        let out = models_on(&s)
            .args(args.clone())
            .assert()
            .get_output()
            .status
            .code();
        assert_ne!(out, Some(69), "{args:?} must not need the network");
    }
}

#[test]
fn kaika_offline_forces_offline_without_even_probing() {
    let s = sandbox();
    s.cmd()
        .env("KAIKA_OFFLINE", "1")
        .args(["install", "ripgrep", "-y"])
        .assert()
        .code(69);
    assert!(!s.calls().contains("curl"), "{}", s.calls());
}

#[test]
fn the_probe_is_the_first_thing_an_online_command_does() {
    let s = sandbox();
    with_ripgrep(&s);
    s.cmd()
        .args(["install", "ripgrep", "-n"])
        .assert()
        .success();
    assert!(
        s.calls()
            .lines()
            .next()
            .unwrap()
            .starts_with("curl -s -o /dev/null -I --connect-timeout 2"),
        "{}",
        s.calls()
    );
}

// ---------- doctor reports Gemini key status cleanly ----------

#[test]
fn doctor_reports_missing_gemini_key_and_points_to_setup() {
    let s = sandbox();
    models_on(&s).arg("doctor").assert().success().stdout(
        predicate::str::contains("no Gemini key configured")
            .and(predicate::str::contains("kaika setup")),
    );
}

#[test]
fn doctor_with_gemini_key_configured_reports_it_and_calls_nothing() {
    let s = sandbox();
    s.with_gemini_key();
    models_on(&s).arg("doctor").assert().success().stdout(
        predicate::str::contains("Gemini API").and(predicate::str::contains("gemini-decision-1")),
    );
    assert!(
        !s.calls().contains("curl"),
        "doctor must not make network calls: {}",
        s.calls()
    );
}

#[test]
fn models_can_be_switched_off_in_the_config_and_then_nothing_is_looked_up() {
    let s = sandbox();
    s.with_gemini_key();
    s.cmd()
        .env_remove("KAIKA_MODELS")
        .args(["config", "set", "models", "off"])
        .assert()
        .success();
    s.cmd()
        .env_remove("KAIKA_MODELS")
        .args(["install", "ghost", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("discovery is off"));
    assert!(!s.calls().contains("wikidata.org/w") && !s.calls().contains("-K -"));
    s.cmd()
        .env_remove("KAIKA_MODELS")
        .args(["config", "get", "models"])
        .assert()
        .success()
        .stdout("off\n");
}

// ---------- housekeeping ----------

#[test]
fn version_flag_and_doctor_report_the_package_version() {
    let s = Sandbox::new();
    let v = env!("CARGO_PKG_VERSION");
    s.cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("kaika {v}")));
    s.cmd()
        .arg("doctor")
        .assert()
        .success()
        .stdout(predicate::str::contains(format!("kaika   {v}")));
}

#[test]
fn doctor_reports_backends_and_the_decision_layer() {
    let s = Sandbox::new();
    s.stub("brew", 0, Match::Exact);
    s.cmd().arg("doctor").assert().success().stdout(
        predicate::str::contains("brew")
            .and(predicate::str::contains("npm"))
            .and(predicate::str::contains("missing"))
            .and(predicate::str::contains("off")),
    );
}

#[test]
fn doctor_fails_on_a_corrupt_manifest() {
    let s = sandbox();
    std::fs::create_dir_all(s.kaika_home()).unwrap();
    std::fs::write(s.kaika_home().join("manifest.toml"), "package = [[[").unwrap();
    s.cmd()
        .arg("doctor")
        .assert()
        .code(1)
        .stdout(predicate::str::contains("error:"))
        .stderr(predicate::str::contains("doctor found problems"));
}

#[test]
fn config_round_trips_and_rejects_unknown_keys() {
    let s = sandbox();
    s.cmd()
        .env_remove("KAIKA_MODELS")
        .args(["config", "set", "models", "off"])
        .assert()
        .success();
    s.cmd()
        .env_remove("KAIKA_MODELS")
        .args(["config", "get", "models"])
        .assert()
        .success()
        .stdout("off\n");
    s.cmd()
        .args(["config", "set", "model", "x"])
        .assert()
        .code(1);
    s.cmd().args(["config", "get", "nope"]).assert().code(1);
    s.cmd().args(["config", "bogus"]).assert().code(2);
}

#[test]
fn cleanup_removes_downloads() {
    let s = sandbox();
    let dl = s.kaika_home().join("cache/downloads");
    std::fs::create_dir_all(&dl).unwrap();
    std::fs::write(dl.join("x.dmg"), "data").unwrap();
    s.cmd()
        .args(["cleanup", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("would"));
    assert!(dl.join("x.dmg").exists());
    s.cmd().arg("cleanup").assert().success();
    assert!(!dl.exists());
}

#[test]
fn cleanup_that_cannot_remove_something_says_so_instead_of_claiming_it_freed_space() {
    use std::os::unix::fs::PermissionsExt;
    let s = sandbox();
    let dl = s.kaika_home().join("cache/downloads");
    std::fs::create_dir_all(&dl).unwrap();
    std::fs::write(dl.join("x.dmg"), "data").unwrap();
    std::fs::set_permissions(&dl, std::fs::Permissions::from_mode(0o555)).unwrap(); // entries cannot be unlinked
    let out = s
        .cmd()
        .arg("cleanup")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("could not remove"))
        .get_output()
        .stdout
        .clone();
    std::fs::set_permissions(&dl, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        !String::from_utf8_lossy(&out).contains("freed"),
        "{}",
        String::from_utf8_lossy(&out)
    );
    assert!(dl.join("x.dmg").exists());
}

#[test]
fn update_refreshes_brew() {
    let s = sandbox();
    s.cmd().arg("update").assert().success();
    assert!(s.calls().contains("brew update"));
}

#[test]
fn a_corrupt_config_is_reported_not_ignored() {
    let s = sandbox();
    std::fs::create_dir_all(s.kaika_home()).unwrap();
    std::fs::write(s.kaika_home().join("kaika.toml"), "order = [[[").unwrap();
    s.cmd()
        .arg("list")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("kaika.toml"));
}

#[test]
fn version_and_help_work_and_nothing_runs_without_a_command() {
    let s = sandbox();
    s.cmd().arg("--version").assert().success();
    s.cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("install"));
    s.cmd().assert().code(2);
}

// ---------- against the real macOS tools (opt-in: `cargo test -- --ignored`) ----------

/// Runs the real `codesign` and `spctl` on an app that is already installed. Read-only, no window, no network.
#[test]
#[ignore]
fn the_real_macos_tools_agree_with_the_parsers() {
    let app = std::env::var("KAIKA_REAL_APP").unwrap_or_else(|_| "/Applications/Claude.app".into());
    let path = std::path::Path::new(&app);
    if !path.exists() {
        eprintln!("skipping: {app} is not installed");
        return;
    }
    let rep = kaika::verify::check_app(
        &kaika::runner::RealRunner::new(false),
        path,
        &kaika::verify::Expect::default(),
    );
    eprintln!(
        "{app}: signature={} notarized={} team={:?} failures={:?}",
        rep.signature, rep.notarized, rep.team_id, rep.failures
    );
    assert!(rep.signature, "a shipping app has a valid signature");
    assert!(
        rep.team_id.as_deref().is_some_and(|t| t.len() == 10),
        "a Developer ID app has a 10-character Team ID: {:?}",
        rep.team_id
    );
    assert!(rep.notarized, "a downloaded Developer ID app is notarized");
    let wrong = kaika::verify::check_app(
        &kaika::runner::RealRunner::new(false),
        path,
        &kaika::verify::Expect {
            team_id: Some("ZZZZZZZZZZ".into()),
        },
    );
    assert!(
        wrong.failures.iter().any(|f| f.contains("does not match")),
        "{:?}",
        wrong.failures
    );
}

// ---------- App Store (mas) ----------

#[test]
fn a_failing_app_store_install_explains_the_sign_in_and_records_nothing() {
    let s = sandbox();
    s.reply_code("mas install 497799835", 1);
    s.cmd()
        .args(["install", "mas:497799835", "-y"])
        .assert()
        .code(1)
        .stderr(
            predicate::str::contains("sign in with your Apple ID")
                .and(predicate::str::contains("never handles Apple ID")),
        );
    assert!(s.manifest().is_empty());
}

#[test]
fn a_failing_brew_install_does_not_mention_the_app_store() {
    let s = sandbox();
    with_ripgrep(&s);
    s.reply_code("brew install ripgrep", 1);
    s.cmd()
        .args(["install", "ripgrep", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("Apple ID").not());
}

#[test]
fn an_app_store_install_by_name_resolves_through_mas_search() {
    let s = sandbox();
    s.reply("mas search Xcode", "497799835  Xcode  (15.0)\n");
    s.cmd()
        .args(["install", "mas:Xcode", "-n"])
        .assert()
        .success()
        .stdout(predicate::str::contains("mas install 497799835"));
}

#[test]
fn doctor_says_the_app_store_uses_the_signed_in_apple_id() {
    sandbox()
        .cmd()
        .arg("doctor")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Apple ID signed in to the App Store app",
        ));
}

// ---------- plain-text names ----------

#[test]
fn a_short_name_installs_the_app_people_mean() {
    let s = sandbox();
    popularity(&s);
    s.reply("npm view chrome name", "chrome\n");
    s.cmd()
        .args(["install", "chrome", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("brew install --cask google-chrome")
                .and(predicate::str::contains("read as cask:google-chrome")),
        );
    s.cmd()
        .args(["install", "vscode", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("brew install --cask visual-studio-code")
                .and(predicate::str::contains("its usual abbreviation")),
        );
}

#[test]
fn a_typo_installs_the_app_and_the_plan_says_so() {
    let s = sandbox();
    popularity(&s);
    s.cmd()
        .args(["install", "chome", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("brew install --cask google-chrome")
                .and(predicate::str::contains("a likely typo")),
        );
}

#[test]
fn counts_are_cached_so_the_second_lookup_is_offline_fast() {
    let s = sandbox();
    popularity(&s);
    s.cmd().args(["install", "chome", "-n"]).assert().success();
    let first = s.calls().matches("formulae.brew.sh").count();
    assert_eq!(first, 2);
    s.cmd().args(["install", "chome", "-n"]).assert().success();
    assert_eq!(
        s.calls().matches("formulae.brew.sh").count(),
        2,
        "the cache served the second run"
    );
    assert!(s.home.join(".kaika/cache/popularity.tsv").exists());
}

#[test]
fn an_exact_package_is_never_reinterpreted() {
    let s = sandbox();
    popularity(&s);
    s.reply("brew search --cask firefox", "firefox\n");
    s.cmd()
        .args(["install", "firefox", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("brew install --cask firefox")
                .and(predicate::str::contains("read as").not()),
        );
    assert!(
        !s.calls().contains("formulae.brew.sh"),
        "no lookup when the name is exact"
    );
}

#[test]
fn no_counts_and_no_clear_winner_fall_back_to_the_old_behaviour() {
    let s = sandbox(); // curl fails: nothing is known about popularity
    s.reply("npm view chrome name", "chrome\n")
        .reply("brew search --cask chrome", "google-chrome\n");
    s.cmd()
        .args(["install", "chrome", "-y"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("nothing was installed"));
}

#[test]
fn a_script_built_button_that_redirects_to_the_file_is_rendered_then_followed() {
    let s = sandbox();
    s.reply(&api("https://ghost.example/"), "<div id=app></div>");
    s.custom_stub(
        "fakebrowser",
        "echo '<a href=\"/api/dl?platform=osx&amp;download=1\">Download for macOS</a>'",
    );
    s.reply("curl -sL --proto-redir =https -r 0-0 -o /dev/null -w %{url_effective} --max-time 20 -A kaika/0.1 (package manager) https://ghost.example/api/dl?platform=osx&download=1", "https://cdn.ghost.example/Ghost.dmg");
    s.cmd()
        .env("KAIKA_BROWSER", browser_path(&s))
        .args(["install", "https://ghost.example/", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("cdn.ghost.example")
                .and(predicate::str::contains("download and install ghost")),
        );
}

// ---------- Homebrew-style output ----------

#[test]
fn an_install_shows_each_step_and_ends_with_how_to_undo_it() {
    let s = sandbox();
    with_ripgrep(&s);
    s.cmd()
        .args(["install", "ripgrep", "-y"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("==> Resolving \"ripgrep\"\n")
                .and(predicate::str::contains("==> Plan: install ripgrep\n    1. run: brew install ripgrep\n    2. record brew:ripgrep"))
                .and(predicate::str::contains("==> Running brew install ripgrep\n"))
                .and(predicate::str::contains(
                    "==> Summary: installed ripgrep. Undo: kaika uninstall ripgrep\n",
                )),
        );
    s.cmd()
        .args(["uninstall", "ripgrep", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("==> Summary: removed ripgrep\n"));
}

#[test]
fn quiet_and_json_print_no_steps() {
    for flag in ["-q", "--json"] {
        let s = sandbox();
        with_ripgrep(&s);
        s.cmd()
            .args(["install", "ripgrep", "-y", flag])
            .assert()
            .success()
            .stdout(predicate::str::contains("==>").not());
    }
}

#[test]
fn a_vendor_download_says_what_was_verified_only_when_it_was() {
    let s = sandbox();
    fixture_recipe(&s, "");
    s.cmd()
        .args(["install", "direct:fixture", "-y"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("==> Downloading and verifying fixture")
                .and(predicate::str::contains(
                    "==> Verified: signature, notarization, Team ID ABCDE12345",
                ))
                .and(predicate::str::contains("Undo: kaika uninstall fixture")),
        );
    let s = sandbox();
    fixture_recipe(&s, "team_id = \"ZZZZZZZZZZ\"\n");
    s.cmd()
        .args(["install", "direct:fixture", "-y", "-f"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Verified").not());
}

#[test]
fn a_failure_names_the_step_and_what_was_already_done() {
    let s = sandbox();
    with_ripgrep(&s);
    fixture_recipe(&s, "team_id = \"ZZZZZZZZZZ\"\n");
    s.cmd()
        .args(["install", "ripgrep", "direct:fixture", "-y"])
        .assert()
        .code(3)
        .stderr(
            predicate::str::contains("verification failed for fixture").and(
                predicate::str::contains("already done before this: installed ripgrep"),
            ),
        );
}

// ---------- first-run setup ----------

const BREW_INSTALLER: &str = "Homebrew/install/HEAD/install.sh";

/// A Mac with nothing: no brew, mas or uv. The stand-in installer (`bash -c ...`) puts a stand-in brew where
/// Homebrew would, which kaika must then find although it is not on PATH.
fn fresh_mac() -> Sandbox {
    let s = sandbox();
    for t in ["brew", "mas", "uv"] {
        std::fs::remove_file(s.stubs.join(t)).unwrap();
    }
    let bin = s.root.path().join("brew/bin");
    s.custom_stub(
        "bash",
        &format!(
            "mkdir -p {b} && printf '#!/bin/sh\\necho \"brew $*\" >> \"$KAIKA_STUB_LOG\"\\n' > {b}/brew && chmod +x {b}/brew",
            b = bin.display()
        ),
    );
    s
}

#[test]
fn setup_shows_one_plan_with_the_literal_homebrew_command_and_changes_nothing_with_n() {
    let s = fresh_mac();
    s.cmd().args(["setup", "-n"]).assert().success().stdout(
        predicate::str::contains(BREW_INSTALLER)
            .and(predicate::str::contains("(needs administrator rights)"))
            .and(predicate::str::contains("brew install node mas uv")),
    );
    assert!(!s.calls().contains("bash -c"), "{}", s.calls());
    assert!(!s.calls().contains("security"), "{}", s.calls());
}

#[test]
fn setup_without_a_terminal_or_yes_exits_4() {
    let s = fresh_mac();
    s.cmd().arg("setup").assert().code(4);
    assert!(!s.calls().contains("bash -c"));
}

#[test]
fn setup_installs_homebrew_then_the_missing_tools_and_records_them() {
    let s = fresh_mac();
    s.cmd()
        .args(["setup", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Undo: kaika uninstall node mas uv",
        ));
    let c = s.calls();
    assert!(
        c.contains("bash -c") && c.contains("brew install node mas uv"),
        "{c}"
    );
    assert!(
        !c.contains("python"),
        "-y never answers the Python question: {c}"
    );
    assert!(s.manifest().contains("name = \"uv\""));
}

#[test]
fn setup_with_every_tool_present_installs_nothing() {
    let s = sandbox();
    s.stub("node", 0, Match::Exact);
    s.cmd()
        .args(["setup", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("==> Tools: all present"));
    assert!(!s.calls().contains("brew install"));
}

#[test]
fn setup_at_a_terminal_asks_for_python_then_guides_the_key_and_tests_it() {
    let s = sandbox();
    s.stub("node", 0, Match::Exact);
    s.stub("security", 0, Match::Exact);
    s.reply(
        "security find-generic-password -a kaika -s kaika-gemini-api-key -w",
        "k\n",
    );
    s.custom_stub(
        "curl",
        "case \"$*\" in *-K*) cat >/dev/null; echo '{\"answers\":{\"q\":{\"probabilities\":{\"a\":0.9,\"b\":0.05,\"none\":0.05}}}}' ;; esac",
    );
    s.cmd()
        .env("KAIKA_ASSUME_TTY", "1")
        .arg("setup")
        .write_stdin("yy")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("click \"Create API key\"")
                .and(predicate::str::contains("==> Gemini key: ready")),
        );
    let c = s.calls();
    assert!(c.contains("uv python install"), "{c}");
    assert!(
        c.contains("open https://aistudio.google.com/api-keys"),
        "{c}"
    );
}

#[test]
fn the_first_install_on_a_mac_without_homebrew_runs_setup_after_asking() {
    let s = fresh_mac();
    s.cmd().args(["install", "jq", "-y"]).assert().code(4);
    assert!(
        !s.calls().contains("bash -c"),
        "-y does not consent to Homebrew"
    );
    let s = fresh_mac();
    let out = s
        .cmd()
        .env("KAIKA_ASSUME_TTY", "1")
        .args(["install", "jq"])
        .write_stdin("ynn")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text.contains("First run"), "{text}");
    assert!(s.calls().contains("bash -c"), "{}", s.calls());
}

#[test]
fn list_asks_each_package_manager_once() {
    let s = sandbox();
    s.cmd().arg("list").assert().success();
    for call in ["brew leaves", "brew list --cask --versions", "uv tool list"] {
        assert_eq!(s.calls().matches(call).count(), 1, "{call}: {}", s.calls());
    }
}

#[test]
fn the_package_managers_are_asked_at_the_same_time() {
    let s = sandbox();
    // brew only answers once npm has been asked too: asked one after the other, it would give up empty.
    let asked = s.root.path().join("npm-asked");
    s.custom_stub(
        "brew",
        &format!(
            "case \"$*\" in leaves) i=0; while [ ! -f '{0}' ]; do [ $i -ge 50 ] && exit 0; sleep 0.1; i=$((i+1)); done; echo jq ;; 'list --formula --versions') echo 'jq 1.7' ;; esac",
            asked.display()
        ),
    );
    s.custom_stub("npm", &format!(": > '{}'", asked.display()));
    s.cmd()
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("jq"));
}

#[test]
fn a_missing_tool_is_put_into_the_same_plan() {
    let s = sandbox();
    std::fs::remove_file(s.stubs.join("npm")).unwrap();
    s.cmd()
        .args(["install", "npm:cowsay", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::is_match("(?s)run: brew install node.*run: npm install -g cowsay")
                .unwrap()
                .and(predicate::str::contains("needs Node")),
        );
}

#[test]
fn at_a_terminal_the_missing_tool_is_asked_for_and_no_means_nothing_happens() {
    let s = sandbox();
    std::fs::remove_file(s.stubs.join("npm")).unwrap();
    s.cmd()
        .env("KAIKA_ASSUME_TTY", "1")
        .args(["install", "npm:cowsay"])
        .write_stdin("n")
        .assert()
        .code(1)
        .stdout(predicate::str::contains("Install it too?"));
    assert!(!s.calls().contains("brew install"), "{}", s.calls());
}

#[test]
fn an_editor_that_is_missing_comes_along_with_its_extension() {
    let s = sandbox();
    s.cmd()
        .args(["install", "vscode:eamodio.gitlens", "-n"])
        .assert()
        .success()
        .stdout(
            predicate::str::is_match(
                "(?s)run: brew install --cask visual-studio-code.*run: code --install-extension eamodio.gitlens",
            )
            .unwrap(),
        );
}

#[test]
fn long_lines_wrap_under_their_text_when_the_width_is_known() {
    let s = sandbox();
    let out = s
        .cmd()
        .env("COLUMNS", "50")
        .args(["install", "npm:a-rather-long-package-name-here", "-n"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).into_owned();
    assert!(text.lines().all(|l| l.chars().count() <= 50), "{text}");
    assert!(text.contains("\n       "), "{text}");
}

#[test]
fn long_names_in_an_opened_group_keep_their_columns_apart_and_fit() {
    let s = sandbox();
    let name = "a-formula-with-a-remarkably-long-name-indeed";
    s.reply("brew leaves", &format!("{name}\n"))
        .reply("brew list --formula --versions", &format!("{name} 1.0\n"));
    let out = s
        .cmd()
        .env("COLUMNS", "50")
        .args(["list", "developer"])
        .assert()
        .success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).into_owned();
    let row = text.lines().find(|l| l.starts_with("brew")).unwrap();
    assert!(
        row.chars().count() <= 50 && row.contains("… ") && row.contains("1.0"),
        "{text}"
    );
}
