// Deck ordering: pure logic, front card first. No AppKit, no Accessibility.

/// Drops closed cards, keeps the known order, and appends new cards at the back.
func merged<T: Equatable>(_ deck: [T], current: [T]) -> [T] {
    var out = deck.filter { current.contains($0) }
    for c in current where !out.contains(c) { out.append(c) }
    return out
}

func broughtToFront<T: Equatable>(_ deck: [T], _ card: T) -> [T] {
    guard deck.contains(card) else { return deck }
    return [card] + deck.filter { $0 != card }
}

/// Immediate 2-card swap: `A B C D → B A C D`.
func swapped<T>(_ deck: [T]) -> [T] {
    guard deck.count > 1 else { return deck }
    var d = deck
    d.swapAt(0, 1)
    return d
}

/// Flip forward: `A B C D → B C D A`.
func flipped<T>(_ deck: [T]) -> [T] {
    guard deck.count > 1 else { return deck }
    return Array(deck.dropFirst()) + [deck[0]]
}

/// Reverse-flip: `A B C D → D A B C`.
func reverseFlipped<T>(_ deck: [T]) -> [T] {
    guard deck.count > 1 else { return deck }
    return [deck[deck.count - 1]] + Array(deck.dropLast())
}

/// Hold-modifier MRU walk across the deck (e.g. hold `⌥`, tap `Tab` / `⇧Tab`).
/// Quick tap + release swaps the top two cards; holding walks through the snapshot and
/// commits only the landed card to the front of MRU when the modifier is released.
struct DeckCycle<T: Equatable> {
    private var snapshot: [T] = []
    private var index = 0

    var isActive: Bool { !snapshot.isEmpty }
    var current: T? { isActive && index < snapshot.count ? snapshot[index] : nil }

    mutating func step(forward: Bool, deck: [T]) -> T? {
        guard deck.count > 1 else {
            reset()
            return nil
        }
        if snapshot.isEmpty {
            snapshot = deck
            index = forward ? 1 : deck.count - 1
            return snapshot[index]
        }
        let prev = index < snapshot.count ? snapshot[index] : nil
        let updated = merged(snapshot, current: deck)
        guard updated.count > 1 else {
            reset()
            return nil
        }
        snapshot = updated
        if let prev = prev, let curIdx = updated.firstIndex(of: prev) {
            index = (curIdx + (forward ? 1 : -1) + updated.count) % updated.count
        } else {
            let clamped = min(index, updated.count - 1)
            index = forward ? clamped : (clamped - 1 + updated.count) % updated.count
        }
        return snapshot[index]
    }

    mutating func commit(into deck: [T]) -> [T] {
        guard let landed = current else {
            reset()
            return deck
        }
        reset()
        return deck.contains(landed) ? broughtToFront(deck, landed) : deck
    }

    mutating func reset() {
        snapshot = []
        index = 0
    }
}
