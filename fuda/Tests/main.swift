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

if failures > 0 { print("\(failures) failed"); exit(1) }
print("all passed")
