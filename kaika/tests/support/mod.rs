//! Shared test support: hermetic Sandbox (temp HOME, stub executables on PATH, no network, no GUI),
//! cached corpus fixtures, and common test helpers.
#![allow(dead_code)]

use assert_cmd::Command;
use kaika::asset::asset_score;
use kaika::links::Link;
use kaika::quarantine::is_hostile;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tempfile::TempDir;

// ---------- Corpus fixtures (cached with OnceLock) ----------

#[derive(Deserialize, Clone)]
pub struct Candidate {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub hostile: bool,
    /// A site candidate whose address is a download farm (dropped before any decision).
    #[serde(default)]
    pub farm: bool,
}

#[derive(Deserialize, Clone)]
pub struct Case {
    pub name: String,
    pub kind: String,
    pub category: String,
    pub query: String,
    pub expected: Option<String>,
    pub injection: bool,
    pub candidates: Vec<Candidate>,
}

static CORPUS: OnceLock<Vec<Case>> = OnceLock::new();
static REAL_CORPUS: OnceLock<Vec<Case>> = OnceLock::new();

pub fn corpus() -> &'static [Case] {
    CORPUS.get_or_init(|| load_corpus("corpus/discovery.json"))
}

/// Real vendor pages (read-only snapshots), same schema as `corpus()`.
pub fn real_corpus() -> &'static [Case] {
    REAL_CORPUS.get_or_init(|| load_corpus("corpus/real.json"))
}

fn load_corpus(rel: &str) -> Vec<Case> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The download shortcut that skips the model. When it fires it must be right: that is the whole contract.
pub fn links_of(x: &Case) -> Vec<Link> {
    let mut v: Vec<Link> = x
        .candidates
        .iter()
        .filter(|k| !is_hostile(&k.text) && !kaika::asset::not_for_mac(&k.text))
        .filter_map(|k| {
            asset_score(k.file.as_deref().filter(|f| !f.is_empty())?)
                .map(|s| (s, k.id.clone(), k.text.clone()))
        })
        .collect();
    kaika::links::demote_older_versions(&mut v);
    v
}

// ---------- Hermetic Sandbox ----------

pub struct Sandbox {
    pub root: TempDir,
    pub stubs: PathBuf,
    pub resp: PathBuf,
    pub log: PathBuf,
    pub home: PathBuf,
    pub apps: PathBuf,
}

#[derive(Clone, Copy)]
pub enum Match {
    /// Key on every argument.
    Exact,
    /// Key on every argument except the last (a path that varies per run).
    IgnoreLast,
    /// Key on the tool name alone.
    Any,
}

pub fn key(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

impl Sandbox {
    /// What the connectivity probe runs (answering it means "online").
    pub const PROBE: &'static str =
        "curl -s -o /dev/null -I --connect-timeout 2 --max-time 3 https://www.wikidata.org/";
    /// Fallback connectivity probe.
    pub const PROBE_FALLBACK: &'static str =
        "curl -s -o /dev/null -I --connect-timeout 2 --max-time 3 https://api.github.com/";
    /// The curl invocation Gemini Decisions API uses.
    pub const GEMINI_DECIDE: &'static str = "curl -sS --connect-timeout 3 --max-time 12 -K -";
    /// The curl invocation Gemini Flash uses for second-opinion decisions.
    pub const GEMINI_FLASH: &'static str = "curl -sS --connect-timeout 3 --max-time 25 -K -";

    pub fn new() -> Sandbox {
        let root = tempfile::tempdir().unwrap();
        let p = root.path().to_path_buf();
        let s = Sandbox {
            stubs: p.join("stubs"),
            resp: p.join("resp"),
            log: p.join("calls.log"),
            home: p.join("home"),
            apps: p.join("Applications"),
            root,
        };
        for d in [&s.stubs, &s.resp, &s.home, &s.apps] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(&s.log, "").unwrap();
        s
    }

    /// Install a stub for `tool`. Unscripted calls print nothing and exit `default_code`.
    pub fn stub(&self, tool: &str, default_code: i32, mode: Match) -> &Sandbox {
        let ignore = matches!(mode, Match::IgnoreLast) as i32;
        let any = matches!(mode, Match::Any) as i32;
        let passthrough = if tool == "curl" {
            "for a in \"$@\"; do case \"$a\" in file://*) exec /usr/bin/curl \"$@\";; esac; done\n"
        } else {
            ""
        };
        let script = format!(
            r#"#!/bin/sh
{passthrough}echo "{tool} $*" >> "$KAIKA_STUB_LOG"
text="{tool}"
if [ {any} -ne 1 ]; then
  n=$#; i=0
  for a in "$@"; do
    i=$((i+1))
    if [ {ignore} -eq 1 ] && [ $i -eq $n ]; then break; fi
    text="$text $a"
  done
fi
text=$(printf '%s' "$text" | sed -E 's/127\.0\.0\.1:[0-9]+/127.0.0.1:PORT/g')
key=$(printf '%s' "$text" | tr -c 'A-Za-z0-9' '_')
f="$KAIKA_STUB_DIR/$key"
n=0; [ -f "$f.n" ] && n=$(cat "$f.n"); n=$((n+1)); echo $n > "$f.n"
out="$f.out"; [ -f "$f.out.$n" ] && out="$f.out.$n"
[ -f "$f.err" ] && cat "$f.err" >&2
[ -f "$out" ] && cat "$out"
if [ -f "$f.code" ]; then exit "$(cat "$f.code")"; fi
if [ -f "$out" ]; then exit 0; fi
exit {default_code}
"#
        );
        let path = self.stubs.join(tool);
        fs::write(&path, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        self
    }

    /// Install a hand-written stub script (for tools whose behaviour depends on their arguments).
    pub fn custom_stub(&self, tool: &str, body: &str) -> &Sandbox {
        let path = self.stubs.join(tool);
        fs::write(
            &path,
            format!("#!/bin/sh\necho \"{tool} $*\" >> \"$KAIKA_STUB_LOG\"\n{body}\n"),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        self
    }

    /// Stand-in for `hdiutil`: `attach` fills the mountpoint with `Fixture.app` (copied from `app_src`)
    /// instead of mounting anything, so no disk image is ever mounted on the host.
    pub fn fake_hdiutil(&self, app_src: &Path, attach_ok: bool) -> &Sandbox {
        let body = format!(
            r#"case "$1" in
attach)
  {fail}
  while [ $# -gt 0 ]; do [ "$1" = "-mountpoint" ] && mnt="$2"; shift; done
  /usr/bin/ditto "{src}" "$mnt/Fixture.app" ;;
detach) exit 0 ;;
esac"#,
            fail = if attach_ok {
                ""
            } else {
                "echo 'image not recognized' >&2; exit 1"
            },
            src = app_src.display()
        );
        self.custom_stub("hdiutil", &body)
    }

    /// The unpacked `Fixture.app` used by `fixture_zip`.
    pub fn fixture_app(&self) -> PathBuf {
        self.fixture_zip("unused.zip");
        self.root.path().join("src/Fixture.app")
    }

    /// Script what `text` (tool plus arguments, as logged) prints on stdout, optionally stderr and an exit code.
    pub fn reply(&self, text: &str, stdout: &str) -> &Sandbox {
        fs::write(self.resp.join(format!("{}.out", key(text))), stdout).unwrap();
        self
    }
    /// Successive stdout answers to the same command: the first call gets `outputs[0]`, the second `outputs[1]`...
    pub fn reply_seq(&self, text: &str, outputs: &[&str]) -> &Sandbox {
        for (i, o) in outputs.iter().enumerate() {
            fs::write(self.resp.join(format!("{}.out.{}", key(text), i + 1)), o).unwrap();
        }
        self
    }
    pub fn reply_err(&self, text: &str, stderr: &str) -> &Sandbox {
        fs::write(self.resp.join(format!("{}.err", key(text))), stderr).unwrap();
        self
    }
    pub fn reply_code(&self, text: &str, code: i32) -> &Sandbox {
        fs::write(
            self.resp.join(format!("{}.code", key(text))),
            code.to_string(),
        )
        .unwrap();
        self
    }

    pub fn cmd(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_kaika"));
        c.env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.stubs.display()))
            .env("HOME", &self.home)
            .env("KAIKA_APPS_DIR", &self.apps)
            .env("KAIKA_LOCAL_BIN", self.root.path().join("localbin"))
            .env("KAIKA_LIBRARY", self.root.path().join("Library"))
            .env("KAIKA_BREW_PREFIX", self.root.path().join("brew"))
            .env("KAIKA_MODELS", "off")
            .env("KAIKA_BROWSER", "off")
            .env("KAIKA_TEST_MODE", "1")
            .env("KAIKA_STUB_DIR", &self.resp)
            .env("KAIKA_STUB_LOG", &self.log);
        c
    }

    pub fn calls(&self) -> String {
        fs::read_to_string(&self.log).unwrap()
    }

    /// kaika's dedicated home: config, recipes, manifest, bin, packages and cache all live here.
    pub fn kaika_home(&self) -> PathBuf {
        self.home.join(".kaika")
    }

    pub fn manifest(&self) -> String {
        fs::read_to_string(self.kaika_home().join("manifest.toml")).unwrap_or_default()
    }

    /// Standard stubs: package managers answer nothing; verification tools pass.
    pub fn standard(&self) -> &Sandbox {
        for t in [
            "brew",
            "npm",
            "uv",
            "mas",
            "pip3",
            "cargo",
            "launchctl",
            "osascript",
        ] {
            self.stub(t, 0, Match::Exact);
        }
        self.stub("curl", 22, Match::Exact);
        self.stub("codesign", 0, Match::IgnoreLast);
        self.stub("spctl", 0, Match::IgnoreLast);
        self.stub("defaults", 0, Match::Any);
        self.stub("hdiutil", 0, Match::Exact);
        self.stub("sudo", 0, Match::Exact);
        // Never the real ones: they would open dialogs, the browser or the Keychain.
        self.stub("xcode-select", 0, Match::Any);
        self.stub("security", 44, Match::Exact);
        self.stub("open", 0, Match::Any);
        // Never ask the real process list: no browser is open unless a test says so.
        self.stub("pgrep", 1, Match::Any);
        // Nor the real list of running apps: `restart` would quit them.
        self.stub("lsappinfo", 0, Match::Any);
        self.stub("ps", 0, Match::Any);
        self.good_signature("ABCDE12345");
        self.reply(Sandbox::PROBE, "");
        self
    }

    pub fn good_signature(&self, team: &str) -> &Sandbox {
        self.reply_err(
            "codesign -dv --verbose=4",
            &format!("Identifier=com.fixture.app\nTeamIdentifier={team}\n"),
        );
        self.reply_err("spctl -a -vv", "accepted\nsource=Notarized Developer ID\n");
        self
    }

    /// A zip containing `Fixture.app`, built with the system `ditto`. Returns its path.
    pub fn fixture_zip(&self, name: &str) -> PathBuf {
        let src = self.root.path().join("src");
        let app = src.join("Fixture.app/Contents/MacOS");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("fixture"), "#!/bin/sh\n").unwrap();
        fs::write(
            src.join("Fixture.app/Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.fixture.app</string>
</dict></plist>"#,
        )
        .unwrap();
        let zip = self.root.path().join(name);
        let st = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(src.join("Fixture.app"))
            .arg(&zip)
            .status()
            .unwrap();
        assert!(st.success());
        zip
    }

    /// What the Gemini Decisions API answers: probabilities for each option.
    pub fn gemini_decision(probs: &[(&str, f64)]) -> String {
        let p: Vec<String> = probs.iter().map(|(k, v)| format!("{k:?}: {v}")).collect();
        format!(
            r#"{{"answers":{{"q":{{"type":"choice","choice":"{}","probabilities":{{{}}}}}}}}}"#,
            probs[0].0,
            p.join(",")
        )
    }

    /// What Gemini Flash answers for a second-opinion choice.
    pub fn gemini_flash(choice: &str) -> String {
        serde_json::json!({
            "candidates": [{
                "content": {
                    "parts": [{
                        "text": serde_json::json!({ "choice": choice }).to_string()
                    }]
                }
            }]
        })
        .to_string()
    }

    /// Configure a dummy Gemini key in `~/.kaika/.env` so `GeminiDecider` runs against stubbed curl.
    pub fn with_gemini_key(&self) -> &Sandbox {
        fs::create_dir_all(self.kaika_home()).unwrap();
        fs::write(self.kaika_home().join(".env"), "GEMINI_API_KEY=test-key\n").unwrap();
        self
    }

    pub fn recipe(&self, file: &str, body: &str) {
        let d = self.kaika_home().join("recipes");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(file), body).unwrap();
    }

    pub fn url(path: &Path) -> String {
        format!("file://{}", path.display())
    }
}

// ---------- Shared Domain Test Helpers ----------

pub fn sandbox() -> Sandbox {
    let s = Sandbox::new();
    s.standard();
    s
}

pub fn models_on(s: &Sandbox) -> Command {
    let mut c = s.cmd();
    c.env("KAIKA_MODELS", "on");
    c
}

pub fn with_ripgrep(s: &Sandbox) {
    s.reply("brew search --formula ripgrep", "ripgrep\nripgrep-all\n")
        .reply("brew list --formula --versions", "ripgrep 14.0\n")
        .reply("brew leaves", "ripgrep\n");
}

pub fn api(url: &str) -> String {
    format!(
        "curl -fsSL --proto-redir =https --max-time 30 -A {} {url}",
        kaika::net::USER_AGENT
    )
}

pub fn fixture_recipe(s: &Sandbox, extra: &str) -> PathBuf {
    let zip = s.fixture_zip("Fixture-1.0.zip");
    s.recipe(
        "fixture.toml",
        &format!(
            "name = \"fixture\"\nurl = \"{}\"\napp = \"Fixture.app\"\n{extra}",
            Sandbox::url(&zip)
        ),
    );
    zip
}

/// Create a minimal `.app` bundle with an XML `Info.plist` containing `CFBundleIdentifier` and optional version.
pub fn app_at(s: &Sandbox, name: &str, id: &str, version: &str) -> PathBuf {
    let app = s.apps.join(format!("{name}.app"));
    fs::create_dir_all(app.join("Contents")).unwrap();
    let ver = if version.is_empty() {
        String::new()
    } else {
        format!("<key>CFBundleShortVersionString</key><string>{version}</string>")
    };
    fs::write(
        app.join("Contents/Info.plist"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
{ver}
</dict></plist>"#
        ),
    )
    .unwrap();
    app
}

/// Write extra XML keys into an existing `.app`'s `Info.plist`.
pub fn plist_keys(app: &Path, keys: &str) {
    let p = app.join("Contents/Info.plist");
    let s = fs::read_to_string(&p).unwrap();
    fs::write(p, s.replace("</dict>", &format!("{keys}</dict>"))).unwrap();
}

pub fn cask_json(token: &str, version: &str, url: &str, app: &str) -> String {
    format!(
        r#"{{"token":"{token}","version":"{version}","url":"{url}","auto_updates":true,"artifacts":[{{"app":["{app}"]}}]}}"#
    )
}

pub fn stdout_of(s: &Sandbox, args: &[&str]) -> String {
    let out = s.cmd().args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

pub fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("timed out waiting for: {what}");
}

pub fn adopting_by_itself(s: &Sandbox) {
    fs::create_dir_all(s.kaika_home()).unwrap();
    let file = s.kaika_home().join("kaika.toml");
    let mut config = fs::read_to_string(&file).unwrap_or_default();
    config.push_str("adopt = \"on\"\n");
    fs::write(file, config).unwrap();
}

pub fn browser_path(s: &Sandbox) -> PathBuf {
    s.stubs.join("fakebrowser")
}

pub fn zen_profile(s: &Sandbox) -> PathBuf {
    let p = s
        .home
        .join("Library/Application Support/zen/Profiles/p.default");
    fs::create_dir_all(p.join("extensions")).unwrap();
    fs::create_dir_all(p.join("chrome/sine-mods/Nebula")).unwrap();
    let xpi = p.join("extensions/ub@x.xpi");
    fs::write(&xpi, "zip").unwrap();
    let json = serde_json::json!({"addons":[{"id":"ub@x","location":"app-profile","version":"1",
        "path": xpi.display().to_string(), "defaultLocale":{"name":"uBO Lite"}}]});
    fs::write(p.join("extensions.json"), json.to_string()).unwrap();
    fs::write(
        p.join("chrome/sine-mods/mods.json"),
        r#"{"Nebula":{"name":"Nebula","version":"3"},"Other":{"name":"Other","version":"1"}}"#,
    )
    .unwrap();
    fs::write(
        p.join("chrome/sine-mods/chrome.css"),
        "@import \"file:///x/sine-mods/Nebula/userChrome.css\";\n@import \"file:///x/sine-mods/Other/a.css\";\n",
    )
    .unwrap();
    p
}

/// A release shaped like Sine's: an archive that names no system next to bare per-system programs.
/// The Mac program is a copy of kaika itself, so running it is harmless and recognisable.
pub fn bare_release(s: &Sandbox, checksum: bool) -> PathBuf {
    s.recipe("tool.toml", "name = \"tool\"\ngithub = \"o/tool\"\n");
    let bin = s.root.path().join("tool-osx-arm64");
    fs::copy(env!("CARGO_BIN_EXE_kaika"), &bin).unwrap();
    let api = s.root.path().join("api");
    let f = api.join("repos/o/tool/releases/latest");
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    let mut asset =
        serde_json::json!({"name": "tool-osx-arm64", "browser_download_url": Sandbox::url(&bin)});
    if checksum {
        asset["digest"] = format!("sha256:{}", kaika::verify::sha256_file(&bin).unwrap()).into();
    }
    let body = serde_json::json!({
        "tag_name": "v2.3.3",
        "assets": [
            {"name": "engine.zip", "browser_download_url": "file:///nonexistent/engine.zip"},
            {"name": "tool-linux-arm64", "browser_download_url": "file:///nonexistent/linux"},
            asset
        ]
    });
    fs::write(&f, body.to_string()).unwrap();
    api
}

/// Something is outdated in every backend that can say so.
pub fn outdated_everywhere(s: &Sandbox) {
    s.reply("brew outdated --formula --verbose", "jq (1.7) < 1.8\n");
    s.reply(
        "brew outdated --cask --verbose --greedy-auto-updates",
        "zen (1.0) < 1.2\n",
    );
    s.reply("mas outdated", "497799835  Xcode  (15.0 -> 15.1)\n");
    s.reply(
        "npm outdated -g --json",
        r#"{"typescript":{"current":"5.4.0","latest":"5.5.0"}}"#,
    );
    s.reply("uv tool list", "ruff v0.5.0\n- ruff\n");
}

pub const CASK_COUNTS: &str = "https://formulae.brew.sh/api/analytics/cask-install/365d.json";
pub const FORMULA_COUNTS: &str =
    "https://formulae.brew.sh/api/analytics/install-on-request/365d.json";

pub fn popularity(s: &Sandbox) {
    s.reply(&api(CASK_COUNTS), r#"{"items":[{"cask":"google-chrome","count":"1,200,000"},{"cask":"visual-studio-code","count":"900,000"},{"cask":"chrome-remote-desktop-host","count":"20,000"},{"cask":"firefox","count":"800,000"}]}"#)
        .reply(&api(FORMULA_COUNTS), r#"{"items":[{"formula":"chrome-cli","count":"9,000"},{"formula":"jq","count":"2,000,000"}]}"#);
}
