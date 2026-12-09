import Foundation
import CoreGraphics

var failures = 0
func check(_ name: String, _ ok: Bool) {
    if !ok { failures += 1; FileHandle.standardError.write(Data("FAIL \(name)\n".utf8)) }
    else { print("ok   \(name)") }
}

check("swap", swapped(["A","B","C","D"]) == ["B","A","C","D"])
check("swap twice", swapped(swapped(["A","B","C"])) == ["A","B","C"])
check("flip", flipped(["A","B","C","D"]) == ["B","C","D","A"])
check("reverse flip", reverseFlipped(["A","B","C","D"]) == ["D","A","B","C"])
check("flip then reverse", reverseFlipped(flipped(["A","B","C","D"])) == ["A","B","C","D"])
check("one card", swapped(["A"]) == ["A"] && flipped(["A"]) == ["A"] && reverseFlipped(["A"]) == ["A"])
check("empty", flipped([String]()) == [] && reverseFlipped([String]()) == [] && swapped([String]()) == [])
check("closed window drops, new goes back", merged(["B","X","A"], current: ["A","B","C"]) == ["B","A","C"])
check("front", broughtToFront(["A","B","C"], "C") == ["C","A","B"])
check("front of unknown", broughtToFront(["A","B"], "Z") == ["A","B"])
let d = CGRect(x: 0, y: 0, width: 1710, height: 1112)
check("edge", clampLeftEdge(CGPoint(x: 0, y: 400), displays: [d], width: 4) == CGPoint(x: 4, y: 400))
check("inside", clampLeftEdge(CGPoint(x: 4, y: 400), displays: [d], width: 4) == nil)
check("neighbour left", clampLeftEdge(CGPoint(x: 1, y: 400), displays: [d, d.offsetBy(dx: -1710, dy: 0)], width: 4) == nil)
check("neighbour at other height still blocks edge", clampLeftEdge(CGPoint(x: 0, y: 400), displays: [d, d.offsetBy(dx: -1710, dy: 2000)], width: 4) == CGPoint(x: 4, y: 400))


// MARK: settings
let tdir = FileManager.default.temporaryDirectory.appendingPathComponent("fuda-tests-\(getpid())")
try? FileManager.default.removeItem(at: tdir)
try? FileManager.default.createDirectory(at: tdir, withIntermediateDirectories: true)
func tmp(_ n: String) -> URL { tdir.appendingPathComponent(n) }
func exists(_ n: String) -> Bool { FileManager.default.fileExists(atPath: tmp(n).path) }
var seq = 0
func load(_ json: String) -> Settings {
    seq += 1
    let u = tmp("settings.json")
    try? FileManager.default.removeItem(at: u)
    try? FileManager.default.removeItem(at: tmp("settings.json.bad"))
    try? json.write(to: u, atomically: true, encoding: .utf8)
    return Settings.load(from: u)
}
func roundtrip(_ s: Settings) -> Settings {
    let u = tmp("rt.json")
    try? s.save(to: u)
    return Settings.load(from: u)
}
check("missing file", Settings.load(from: tmp("none")) == .defaults)
check("partial file keeps value", load(#"{"marginScale":1.5}"#).marginScale == 1.5)
check("partial file fills rest", load(#"{"marginScale":1.5}"#).gap == 12)
check("corrupt", load("{nope") == .defaults && exists("settings.json.bad") && !exists("settings.json"))
check("one bad field falls back alone", { let s = load(#"{"marginScale":"x","gap":20}"#); return s.marginScale == 1.0 && s.gap == 20 }())
check("scale clamped", load(#"{"marginScale":9}"#).marginScale == 2.0)
check("shift cmd tab", action(for: Shortcut(keyCode: 48, command: true, shift: true), in: .defaults) == .swap)
check("cmd tab", action(for: Shortcut(keyCode: 48, command: true), in: .defaults) == .swap)
check("reverse flip default", action(for: Shortcut(keyCode: 126, command: true, control: true), in: .defaults) == .reverseFlip)
check("panic default", action(for: Shortcut(keyCode: 51, command: true, control: true, option: true), in: .defaults) == .panicReset)
check("unassigned passes", action(for: Shortcut(keyCode: 0, command: true), in: .defaults) == nil)
check("no default conflicts", conflicts(in: .defaults).isEmpty)
check("conflict found", { var s = Settings.defaults; s.shortcuts[.flip] = s.shortcuts[.swap]; return conflicts(in: s) == [[.flip, .swap]] }())
check("compact defaults", Settings.defaults.rules["com.mitchellh.ghostty"] == .compact)
check("atomic save roundtrip", roundtrip(Settings.defaults) == .defaults)
check("no temp left behind", (try? FileManager.default.contentsOfDirectory(atPath: tdir.path).allSatisfy { !$0.contains(".tmp.") }) == true)
check("cleared shortcut survives roundtrip", { var s = Settings.defaults; s.shortcuts[.reshape] = nil; return roundtrip(s).shortcuts[.reshape] == nil }())
check("custom value roundtrip", { var s = Settings.defaults; s.marginScale = 0.5; s.rules["x"] = .wide; return roundtrip(s) == s }())
try? FileManager.default.removeItem(at: tdir)

// MARK: geometry
let v = CGRect(x: 0, y: 38, width: 1710, height: 1074)
let base = Margins()
func size(_ r: Rule, _ sc: Double) -> CGSize { shapeFrame(r, visible: v, margins: base, scale: sc).size }
func near(_ s: CGSize, _ w: Double, _ h: Double) -> Bool { abs(s.width - w) <= 1 && abs(s.height - h) <= 1 }
check("wide 100", near(size(.wide, 1), 1594, 938)); check("wide 0", near(size(.wide, 0), 1710, 1074))
check("wide 200", near(size(.wide, 2), 1363, 802))
check("compact 100", near(size(.compact, 1), 1251, 938)); check("compact 0", near(size(.compact, 0), 1432, 1074))
check("compact 200", near(size(.compact, 2), 1069, 802))
check("origin", shapeFrame(.wide, visible: v, margins: base, scale: 1).origin == CGPoint(x: 58, y: 106))
let portrait = CGRect(x: 0, y: 38, width: 1000, height: 1400)
let pf = shapeFrame(.wide, visible: portrait, margins: base, scale: 1)
check("no margin overflow", pf.minX == 58 && pf.maxX == 942 && pf.width == 884)
let cramped = CGRect(x: 0, y: 38, width: 800, height: 600)
let cf = marginArea(visible: cramped, margins: Margins(left: 300, right: 300, top: 250, bottom: 250), scale: 1)
check("min floor", cf.width == 400 && cf.height == 300)
check("floor centered", cf.midX == cramped.midX && cf.midY == cramped.midY)
let tiny = CGRect(x: 0, y: 0, width: 300, height: 200)
check("floor clamped to tiny display", marginArea(visible: tiny, margins: base, scale: 1).size == CGSize(width: 300, height: 200))
check("refused size centered", centered(CGSize(width: 715, height: 938), in: CGRect(x: 58, y: 106, width: 1594, height: 938)).minX == 497.5)
let r = CGRect(x: 58, y: 106, width: 1594, height: 938)
check("moved", !isStillShaped(current: r.offsetBy(dx: 20, dy: 0), applied: r))
check("jitter", isStillShaped(current: r.offsetBy(dx: 2, dy: 0), applied: r))

// MARK: placement
let zen = WindowTraits(bundleID: "app.zen-browser.zen", standard: true, resizable: true, hasFullScreenButton: true, title: "Zen")
let dialog = WindowTraits(bundleID: "app.zen-browser.zen", standard: false, resizable: false, hasFullScreenButton: false, title: "Open")
let systemSettings = WindowTraits(bundleID: "com.apple.systempreferences", standard: true, resizable: true, hasFullScreenButton: false, title: "General")
var zenSettings = zen; zenSettings.title = "Settings"
check("old window left", placement(for: zen, newlyCreated: false, rules: [:]) == .leave)
check("new zen", placement(for: zen, newlyCreated: true, rules: [:]) == .wide)
check("dialog", placement(for: dialog, newlyCreated: true, rules: [:]) == .leave)
check("fixed size left", placement(for: WindowTraits(bundleID: "x", standard: true, resizable: false, hasFullScreenButton: true, title: "x"), newlyCreated: true, rules: [:]) == .leave)
check("system settings rule beats heuristic", placement(for: systemSettings, newlyCreated: true, rules: Settings.defaults.rules) == .compact)
check("app settings window", placement(for: zenSettings, newlyCreated: true, rules: [:]) == .leave)
check("leave rule", placement(for: zen, newlyCreated: true, rules: ["app.zen-browser.zen": .leave]) == .leave)
check("no fullscreen button left", placement(for: systemSettings, newlyCreated: true, rules: [:]) == .leave)

// MARK: window actions
let A = CGRect(x: 58, y: 106, width: 1594, height: 938)
check("left half", halfFrame(.leftHalf, area: A, gap: 12) == CGRect(x: 58, y: 106, width: 791, height: 938))
check("right half", halfFrame(.rightHalf, area: A, gap: 12) == CGRect(x: 861, y: 106, width: 791, height: 938))
check("not a half", halfFrame(.swap, area: A, gap: 12) == nil)
check("halves stay inside area", halfFrame(.rightHalf, area: A, gap: 12)!.maxX == A.maxX)

// MARK: swipe
func three(_ y: CGFloat, x: CGFloat = 0.5) -> [CGPoint] { [CGPoint(x: x - 0.1, y: y), CGPoint(x: x, y: y), CGPoint(x: x + 0.1, y: y)] }
var sw = SwipeRecognizer()
check("swipe start is quiet", sw.feed(three(0.7)) == nil)
check("swipe down fires", sw.feed(three(0.5)) == .down)
check("swipe does not refire", sw.feed(three(0.3)) == nil && sw.feed(three(0.1)) == nil)
check("lifting one finger does not rearm", sw.feed(Array(three(0.1).prefix(2))) == nil && sw.feed(three(0.7)) == nil && sw.feed(three(0.4)) == nil)
_ = sw.feed([])
check("rearms after lift", sw.feed(three(0.7)) == nil && sw.feed(three(0.5)) == .down)
_ = sw.feed([])
check("swipe up fires", sw.feed(three(0.3)) == nil && sw.feed(three(0.5)) == .up)
_ = sw.feed([])
check("sideways ignored", sw.feed(three(0.5, x: 0.2)) == nil && sw.feed(three(0.5, x: 0.7)) == nil)
_ = sw.feed([])
check("small move ignored", sw.feed(three(0.7)) == nil && sw.feed(three(0.6)) == nil)
_ = sw.feed([])
let two = { (y: CGFloat) in [CGPoint(x: 0.4, y: y), CGPoint(x: 0.6, y: y)] }
check("two fingers ignored", sw.feed(two(0.7)) == nil && sw.feed(two(0.4)) == nil)
_ = sw.feed([])
let four = { (y: CGFloat) in three(y) + [CGPoint(x: 0.8, y: y)] }
check("four fingers ignored", sw.feed(four(0.7)) == nil && sw.feed(four(0.4)) == nil)
_ = sw.feed([])
check("fourth finger spoils a three-finger swipe", sw.feed(three(0.7)) == nil && sw.feed(four(0.7)) == nil && sw.feed(three(0.4)) == nil)

if failures > 0 { print("\(failures) failed"); exit(1) }
print("all passed")
