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
