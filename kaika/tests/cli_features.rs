//! Integration tests for new features, security fixes, JSON consistency, and CLI ergonomics.
mod support;
use predicates::prelude::*;
use support::{Match, Sandbox, app_at, fixture_recipe, sandbox, stdout_of};

// ---------- export & sync ----------

#[test]
fn export_writes_managed_packages_and_rules_and_sync_installs_missing() {
    let s = sandbox();
    s.reply("brew leaves", "jq\n")
        .reply("brew list --formula --versions", "jq 1.7\n");
    s.cmd().args(["adopt", "jq", "-y"]).assert().success();
    s.cmd().args(["pin", "jq"]).assert().success();
    s.cmd().args(["block", "htop"]).assert().success();

    let exported = stdout_of(&s, &["export"]);
    assert!(
        exported.contains("brew:jq") && exported.contains("pinned") && exported.contains("blocked"),
        "{exported}"
    );

    let snap_file = s.root.path().join("packages.toml");
    s.cmd()
        .args(["export", "-o", snap_file.to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicate::str::contains("exported 1 packages"));
    assert!(snap_file.exists());

    // Export --json outputs structured JSON.
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&s, &["export", "--json"])).unwrap();
    assert_eq!(v["packages"][0], "brew:jq");

    // When everything is already installed, sync reports up to date.
    s.cmd()
        .args(["sync", snap_file.to_str().unwrap(), "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("already installed"));

    // Add a missing package to the snapshot and sync it.
    std::fs::write(&snap_file, "packages = [\"brew:jq\", \"npm:cowsay\"]\n").unwrap();
    s.cmd()
        .args(["sync", snap_file.to_str().unwrap(), "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("npm install -g cowsay"));
    assert!(s.calls().contains("npm install -g cowsay"));
    assert!(!s.calls().contains("brew install jq"));
}

// ---------- unadopt ----------

#[test]
fn unadopt_removes_from_manifest_without_uninstalling() {
    let s = sandbox();
    let app = app_at(&s, "Widget", "com.example.widget", "1.0");
    s.cmd().args(["adopt", "Widget", "-y"]).assert().success();
    assert!(s.manifest().contains("name = \"Widget\""));

    let out = stdout_of(&s, &["unadopt", "Widget", "--json"]);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["unadopted"][0], "direct:Widget");
    assert!(!s.manifest().contains("Widget"), "{}", s.manifest());
    assert!(app.exists(), "unadopt must not delete the app on disk");

    // Trying again fails cleanly.
    s.cmd()
        .args(["unadopt", "Widget"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("not in kaika's manifest"));
}

// ---------- recipe list / show / rm ----------

#[test]
fn recipe_subcommands_list_show_and_remove_learned_recipes() {
    let s = sandbox();
    s.recipe(
        "mytool.toml",
        "name = \"mytool\"\ndescription = \"Custom tool\"\nurl = \"https://example.test/mytool.zip\"\n",
    );

    let list_out = stdout_of(&s, &["recipe", "list"]);
    assert!(
        list_out.contains("learned") && list_out.contains("mytool"),
        "{list_out}"
    );
    let list_json: serde_json::Value =
        serde_json::from_str(&stdout_of(&s, &["recipe", "list", "--json"])).unwrap();
    assert!(
        list_json
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == "mytool" && r["kind"] == "learned"),
        "{list_json}"
    );

    let show_out = stdout_of(&s, &["recipe", "show", "mytool"]);
    assert!(show_out.contains("Custom tool"), "{show_out}");

    // Removing a learned recipe succeeds.
    s.cmd()
        .args(["recipe", "rm", "mytool"])
        .assert()
        .success()
        .stdout(predicate::str::contains("removed recipe mytool"));
    assert!(!s.kaika_home().join("recipes/mytool.toml").exists());

    // Embedded recipes cannot be removed.
    s.cmd()
        .args(["recipe", "rm", "sine"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("embedded recipe"));
}

// ---------- reinstall ----------

#[test]
fn reinstall_reinstalls_formula_cask_and_uv_packages() {
    let s = sandbox();
    s.reply("brew leaves", "jq\n")
        .reply("brew list --formula --versions", "jq 1.7\n")
        .reply("brew list --cask --versions", "zen 1.0\n")
        .reply("uv tool list", "ruff v0.5.0\n- ruff\n");

    s.cmd()
        .args(["reinstall", "jq", "zen", "ruff", "-y"])
        .assert()
        .success();
    let c = s.calls();
    assert!(c.contains("brew reinstall jq"), "{c}");
    assert!(c.contains("brew reinstall --cask zen"), "{c}");
    assert!(c.contains("uv tool install --reinstall ruff"), "{c}");
}

// ---------- completions ----------

#[test]
fn completions_generate_scripts_for_zsh_bash_and_fish() {
    let s = sandbox();
    let zsh = stdout_of(&s, &["completions", "zsh"]);
    assert!(
        zsh.contains("#compdef kaika") && zsh.contains("reinstall"),
        "{zsh}"
    );
    let bash = stdout_of(&s, &["completions", "bash"]);
    assert!(
        bash.contains("complete -F _kaika_completions kaika") && bash.contains("export"),
        "{bash}"
    );
    let fish = stdout_of(&s, &["completions", "fish"]);
    assert!(
        fish.contains("complete -c kaika") && fish.contains("unadopt"),
        "{fish}"
    );
}

// ---------- doctor --fix & corrupt kaika.toml ----------

#[test]
fn doctor_and_config_still_run_when_kaika_toml_is_corrupt_and_doctor_fix_cleans_up() {
    let s = sandbox();
    std::fs::create_dir_all(s.kaika_home()).unwrap();
    std::fs::write(s.kaika_home().join("kaika.toml"), "not = [valid toml\n").unwrap();
    std::fs::write(s.kaika_home().join("groups.toml"), "corrupt = [[\n").unwrap();
    std::fs::write(s.kaika_home().join("groups.error"), "old err").unwrap();
    std::fs::write(s.kaika_home().join("seen.json"), "{broken").unwrap();
    std::fs::write(s.kaika_home().join("lock"), "").unwrap();

    // `config path` works even with corrupt kaika.toml.
    s.cmd()
        .args(["config", "path"])
        .assert()
        .success()
        .stdout(predicate::str::contains("kaika.toml"));

    // `doctor --json` reports the config error without crashing before dispatch.
    let doc_out = s.cmd().args(["doctor", "--json"]).output().unwrap();
    assert_eq!(doc_out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&doc_out.stdout).unwrap();
    assert_eq!(v["config"]["ok"], false, "{v}");
    assert_eq!(v["groups"]["ok"], false, "{v}");

    // `doctor --fix` removes corrupt groups.toml, groups.error, broken cache JSONs, and stale lock.
    let fix_out = s
        .cmd()
        .args(["doctor", "--fix", "--json"])
        .output()
        .unwrap();
    let fv: serde_json::Value = serde_json::from_slice(&fix_out.stdout).unwrap();
    let fixed = fv["fixed"].as_array().unwrap();
    assert!(!fixed.is_empty(), "expected fixes: {fv}");
    assert!(!s.kaika_home().join("groups.toml").exists());
    assert!(!s.kaika_home().join("groups.error").exists());
    assert!(!s.kaika_home().join("seen.json").exists());
    assert!(!s.kaika_home().join("lock").exists());
}

// ---------- --fresh bypasses saved cache ----------

#[test]
fn fresh_flag_bypasses_saved_seen_and_updates_cache() {
    let s = sandbox();
    let agents = s.home.join("Library/LaunchAgents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(agents.join("io.kaika.watch.plist"), "").unwrap();
    s.reply("brew leaves", "jq\n")
        .reply("brew list --formula --versions", "jq 1.7\n")
        .reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.cmd().arg("refresh").assert().success();

    // Change live backend state without refreshing.
    s.reply("brew leaves", "fzf\n")
        .reply("brew list --formula --versions", "fzf 0.5\n")
        .reply("brew outdated --formula --verbose", "fzf (0.5) < 0.6\n");

    // Without --fresh, returns cached jq.
    let cached = stdout_of(&s, &["list"]);
    assert!(cached.contains("jq") && !cached.contains("fzf"), "{cached}");

    // With --fresh, immediately returns live fzf.
    let fresh_list = stdout_of(&s, &["list", "--fresh"]);
    assert!(
        fresh_list.contains("fzf") && !fresh_list.contains("jq"),
        "{fresh_list}"
    );

    let fresh_outdated = stdout_of(&s, &["outdated", "--fresh"]);
    assert!(fresh_outdated.contains("fzf"), "{fresh_outdated}");

    let fresh_status = stdout_of(&s, &["status", "--fresh"]);
    assert!(fresh_status.contains("brew:fzf"), "{fresh_status}");
}

// ---------- Brave & Edge extensions + manifest recording + block + ID validation ----------

#[test]
fn brave_and_edge_extensions_install_record_in_manifest_and_uninstall() {
    let s = sandbox();
    let brave_id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
    let edge_id = "odfafepnkmbhccpbejgmiehpchacaeak";
    // Create Brave first so Chrome Web Store URL targets Brave unambiguously.
    std::fs::create_dir_all(s.apps.join("Brave Browser.app")).unwrap();
    s.custom_stub(
        "curl",
        &format!(
            r#"case "$*" in
*chromewebstore.google.com/detail/{brave_id}*) echo '<title>uBlock Origin - Chrome Web Store</title>' ;;
*chromewebstore.google.com/detail/{edge_id}*) echo '<title>Dark Reader - Chrome Web Store</title>' ;;
esac"#
        ),
    );

    // Install into Brave via store URL.
    s.cmd()
        .args([
            "install",
            &format!("https://chromewebstore.google.com/detail/ublock/{brave_id}"),
            "-y",
        ])
        .assert()
        .success();
    let brave_ext = s
        .home
        .join(format!("Library/Application Support/BraveSoftware/Brave-Browser/External Extensions/{brave_id}.json"));
    assert!(brave_ext.exists(), "expected Brave external extension json");
    assert!(
        s.manifest().contains("source = \"brave\"") && s.manifest().contains("name = \"ublock\""),
        "{}",
        s.manifest()
    );

    // Simulate Brave & Edge having unpacked the extensions in their Default profiles.
    let brave_unpacked = s.home.join(format!(
        "Library/Application Support/BraveSoftware/Brave-Browser/Default/Extensions/{brave_id}/1.0"
    ));
    std::fs::create_dir_all(&brave_unpacked).unwrap();
    std::fs::write(
        brave_unpacked.join("manifest.json"),
        r#"{"name":"ublock","version":"1.0"}"#,
    )
    .unwrap();

    // Now add Edge with an external extension and unpacked manifest, then verify listing + uninstall removes both and cleans manifest.
    std::fs::create_dir_all(s.apps.join("Microsoft Edge.app")).unwrap();
    let edge_ext_dir = s
        .home
        .join("Library/Application Support/Microsoft Edge/External Extensions");
    std::fs::create_dir_all(&edge_ext_dir).unwrap();
    let edge_ext = edge_ext_dir.join(format!("{edge_id}.json"));
    std::fs::write(
        &edge_ext,
        r#"{"external_update_url":"https://clients2.google.com/service/update2/crx"}"#,
    )
    .unwrap();
    let edge_unpacked = s.home.join(format!(
        "Library/Application Support/Microsoft Edge/Default/Extensions/{edge_id}/2.0"
    ));
    std::fs::create_dir_all(&edge_unpacked).unwrap();
    std::fs::write(
        edge_unpacked.join("manifest.json"),
        r#"{"name":"Dark Reader","version":"2.0"}"#,
    )
    .unwrap();

    let list_out = stdout_of(&s, &["list"]);
    assert!(
        list_out.contains("brave") && list_out.contains("ublock"),
        "{list_out}"
    );
    assert!(
        list_out.contains("edge") && list_out.contains("Dark Reader"),
        "{list_out}"
    );

    s.cmd()
        .args(["uninstall", "brave:ublock", "-y"])
        .assert()
        .success();
    assert!(!brave_ext.exists());
    assert!(!s.manifest().contains("ublock"), "{}", s.manifest());

    s.cmd()
        .args(["uninstall", "edge:Dark Reader", "-y"])
        .assert()
        .success();
    assert!(!edge_ext.exists());
}

#[test]
fn blocked_browser_extension_is_refused_unless_forced() {
    let s = sandbox();
    let id = "cjpalhdlnbpafiamejdnhcphjbkeiagm";
    std::fs::create_dir_all(s.apps.join("Google Chrome.app")).unwrap();
    s.custom_stub(
        "curl",
        &format!(
            r#"case "$*" in *chromewebstore.google.com/detail/{id}*) echo '<title>uBlock Origin - Chrome Web Store</title>' ;; esac"#
        ),
    );
    s.cmd().args(["block", id]).assert().success();
    s.cmd()
        .args([
            "install",
            &format!("https://chromewebstore.google.com/detail/ublock/{id}"),
            "-y",
        ])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("blocked"));
}

#[test]
fn invalid_chromium_extension_id_in_store_url_is_rejected() {
    let s = sandbox();
    std::fs::create_dir_all(s.apps.join("Google Chrome.app")).unwrap();
    // Contains quote/uppercase/non-a..=p chars: must never be accepted as a Chrome extension ID.
    let bad = r#"https://chromewebstore.google.com/detail/x/aaaa"injectionaaaa12345678901234"#;
    s.cmd().args(["install", bad, "-n"]).assert().code(1);
    assert!(!s.calls().contains("osascript"), "{}", s.calls());
}

// ---------- --zap cleans extra macOS directories ----------

#[test]
fn zap_removes_application_support_httpstorages_webkit_and_containers() {
    let s = sandbox();
    fixture_recipe(&s, "");
    s.cmd()
        .args(["install", "direct:fixture", "-y"])
        .assert()
        .success();

    let id = "com.fixture.app";
    let dirs = [
        s.home.join("Library/Caches").join(id),
        s.home.join("Library/Application Support").join(id),
        s.home.join("Library/HTTPStorages").join(id),
        s.home.join("Library/WebKit").join(id),
        s.home.join("Library/Containers").join(id),
    ];
    for d in &dirs {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("data"), "x").unwrap();
    }

    s.cmd()
        .args(["uninstall", "fixture", "--zap", "-y"])
        .assert()
        .success();
    for d in &dirs {
        assert!(!d.exists(), "expected --zap to remove {}", d.display());
    }
}

// ---------- pip3 outdated & legacy pip3 (< 23) ----------

#[test]
fn pip_outdated_is_reported_and_legacy_pip_strips_break_system_packages() {
    let s = sandbox();
    s.reply("pip3 --version", "pip 22.3.1 from /usr/lib (python 3.10)\n")
        .reply(
            "pip3 list --not-required -v --format=json",
            r#"[{"name":"rich","version":"13.0","installer":"pip","location":"/opt/lib"}]"#,
        )
        .reply(
            "pip3 list --outdated --format=json",
            r#"[{"name":"rich","version":"13.0","latest_version":"13.7"}]"#,
        );

    let out = stdout_of(&s, &["outdated"]);
    assert!(out.contains("pip:rich") && out.contains("13.7"), "{out}");

    s.cmd()
        .args(["install", "pip:httpie", "-y"])
        .assert()
        .success();
    let calls = s.calls();
    assert!(calls.contains("pip3 install httpie"), "{calls}");
    assert!(!calls.contains("--break-system-packages"), "{calls}");
}

// ---------- upgrade --all: skip uv when 0 tools & hint running GUI apps ----------

#[test]
fn upgrade_all_skips_uv_when_empty_and_hints_running_gui_apps() {
    let s = sandbox();
    s.reply("brew list --cask --versions", "zen 1.0\n").reply(
        "brew outdated --cask --verbose --greedy-auto-updates",
        "zen (1.0) != 1.1\n",
    );
    s.custom_stub(
        "lsappinfo",
        r#"cat <<'EOF'
 1) "Zen" ASN:0x0-0x4004:
    bundleID="app.zen-browser.zen"
    bundle path="/Applications/Zen.app"
    pid = 2147483002 token=[sess=1] type="Foreground" flavor=3
EOF"#,
    );
    s.cmd()
        .args(["upgrade", "--all", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("kaika restart Zen"));
    let c = s.calls();
    assert!(!c.contains("uv tool upgrade --all"), "{c}");
}

// ---------- interactive TTY picker on ambiguous multi-source install ----------

#[test]
fn interactive_tty_picker_selects_numbered_candidate() {
    let s = sandbox();
    s.reply("brew search --formula foo", "foo\n")
        .reply("brew search --cask foo", "foo\n");

    s.cmd()
        .env("KAIKA_ASSUME_TTY", "1")
        .args(["install", "foo"])
        .write_stdin("2\ny\n")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("1) brew:foo")
                .and(predicate::str::contains("2) cask:foo"))
                .and(predicate::str::contains("brew install --cask foo")),
        );
    assert!(
        s.calls().contains("brew install --cask foo"),
        "{}",
        s.calls()
    );
}

// ---------- consistent --json and --verbose on stderr ----------

#[test]
fn json_is_valid_across_commands_and_verbose_writes_only_to_stderr() {
    let s = sandbox();
    s.reply("brew leaves", "jq\n")
        .reply("brew list --formula --versions", "jq 1.7\n");

    // `config --json`
    let cfg: serde_json::Value =
        serde_json::from_str(&stdout_of(&s, &["config", "--json"])).unwrap();
    assert!(cfg["order"].is_string(), "{cfg}");

    // `holds --json` (`pin --json`)
    s.cmd().args(["pin", "jq", "--json"]).assert().success();
    let pins: serde_json::Value = serde_json::from_str(&stdout_of(&s, &["pin", "--json"])).unwrap();
    assert_eq!(pins["pinned"][0], "jq", "{pins}");

    // `schedule --json`
    let sched: serde_json::Value =
        serde_json::from_str(&stdout_of(&s, &["schedule", "--json"])).unwrap();
    assert_eq!(sched["scheduled"], false, "{sched}");

    // `info <uninstalled> --json`
    s.reply("brew search --formula ripgrep", "ripgrep\n");
    let info: serde_json::Value =
        serde_json::from_str(&stdout_of(&s, &["info", "ripgrep", "--json"])).unwrap();
    assert!(info["installed"].as_array().unwrap().is_empty(), "{info}");
    assert_eq!(info["available"][0]["name"], "ripgrep", "{info}");

    // Mutating `-y --json` + `-v`: stdout is pure JSON, verbose goes to stderr.
    let out = s
        .cmd()
        .args(["install", "npm:cowsay", "-y", "--json", "-v"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(mut_json["ok"], true, "{mut_json}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("[kaika]"),
        "expected verbose stderr: {stderr}"
    );
}

// ---------- offline check fallback & KAIKA_OFFLINE_CHECK=off ----------

#[test]
fn offline_check_uses_fallback_probe_and_supports_disable_env() {
    let s = sandbox();
    s.reply("brew search --formula jq", "jq\n");
    // Primary probe fails, fallback succeeds -> online!
    s.reply_code(Sandbox::PROBE, 7);
    s.reply_code(Sandbox::PROBE_FALLBACK, 0);
    s.cmd().args(["search", "jq"]).assert().success();

    // Both probes fail, but KAIKA_OFFLINE_CHECK=off bypasses the check.
    s.stub("curl", 7, Match::Exact);
    s.cmd()
        .env("KAIKA_OFFLINE_CHECK", "off")
        .args(["search", "jq"])
        .assert()
        .success();
}
