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

if failures > 0 { print("\(failures) failed"); exit(1) }
print("all passed")
