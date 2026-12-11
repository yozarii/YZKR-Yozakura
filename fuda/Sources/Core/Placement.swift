/// What the placement heuristics need to know about a window. `title` is used in memory only, never logged.
struct WindowTraits {
    var bundleID: String
    var standard: Bool
    var resizable: Bool
    var hasFullScreenButton: Bool
    var title: String
}

/// Which shape a window gets. `.leave` means hands off.
func placement(for t: WindowTraits, newlyCreated: Bool, rules: [String: Rule]) -> Rule {
    guard newlyCreated, t.standard, t.resizable else { return .leave }
    if let r = rules[t.bundleID] { return r }
    let isSettingsTitle = t.title == "Settings" || t.title == "Preferences"
        || t.title.hasSuffix(" Settings") || t.title.hasSuffix(" Preferences")
    if isSettingsTitle || !t.hasFullScreenButton { return .leave }
    return .wide
}
