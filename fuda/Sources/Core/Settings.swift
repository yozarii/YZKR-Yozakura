import Foundation

enum Action: String, Codable, CaseIterable {
    case swap, flip, reverseFlip, leftHalf, rightHalf, reshape, toggleShape, panicReset
}

struct Shortcut: Codable, Equatable {
    var keyCode: Int
    var command = false, control = false, option = false, shift = false

    static let cmdTab = Shortcut(keyCode: 48, command: true)
}

enum Rule: String, Codable { case wide, compact, leave }

struct Settings: Equatable {
    var marginScale = 1.0
    var margins = Margins()
    var gap = 12.0
    var rules: [String: Rule] = [
        "com.apple.Terminal": .compact, "com.mitchellh.ghostty": .compact,
        "com.apple.systempreferences": .compact, "com.apple.finder": .compact,
    ]
    var shortcuts: [Action: Shortcut] = Settings.defaultShortcuts
    var replaceCmdTab = true
    var swipeEnabled = true
    var swipeUpReverse = true
    var edgeBlock = true
    var edgeWidth = 4.0

    static let defaults = Settings()

    static let defaultShortcuts: [Action: Shortcut] = {
        let co = { (k: Int) in Shortcut(keyCode: k, control: true, option: true) }
        return [
            .swap: .cmdTab,
            .flip: Shortcut(keyCode: 125, command: true, control: true),
            .reverseFlip: Shortcut(keyCode: 126, command: true, control: true),
            .leftHalf: co(123), .rightHalf: co(124), .reshape: co(36), .toggleShape: co(1),
            .panicReset: Shortcut(keyCode: 51, command: true, control: true, option: true),
        ]
    }()

    /// True when layout-affecting fields (margins, scale, or app rules) differ from `other`.
    func layoutChanged(from other: Settings) -> Bool {
        marginScale != other.marginScale || margins != other.margins || rules != other.rules
    }
}

// MARK: lookup and conflicts

func action(for s: Shortcut, in settings: Settings) -> Action? {
    for a in Action.allCases {
        guard let sc = settings.shortcuts[a], sc == s else { continue }
        if a == .swap, sc == .cmdTab, !settings.replaceCmdTab { continue }
        return a
    }
    // ⇧⌘Tab goes backwards in macOS; the deck treats it as the same swap.
    if settings.replaceCmdTab, s.keyCode == 48, s.command, s.shift {
        var plain = s; plain.shift = false
        if let sw = settings.shortcuts[.swap], sw == plain { return .swap }
    }
    return nil
}

/// Groups of actions that share one shortcut (each group has two or more).
func conflicts(in settings: Settings) -> [[Action]] {
    var by: [String: [Action]] = [:]
    for a in Action.allCases {
        guard let s = settings.shortcuts[a] else { continue }
        by["\(s.keyCode)-\(s.command)-\(s.control)-\(s.option)-\(s.shift)", default: []].append(a)
    }
    return by.values.filter { $0.count > 1 }.map { $0.sorted { $0.rawValue < $1.rawValue } }
}

// MARK: persistence (field-by-field decoding, atomic saves)

extension Settings: Codable {
    private enum K: String, CodingKey {
        case marginScale, margins, gap, rules, shortcuts, replaceCmdTab, swipeEnabled, swipeUpReverse, edgeBlock, edgeWidth
    }

    /// Every field decodes alone: one bad or missing field falls back to its default.
    init(from decoder: Decoder) throws {
        self.init()
        let c = try decoder.container(keyedBy: K.self)
        if let v = try? c.decode(Double.self, forKey: .marginScale), v.isFinite { marginScale = min(max(v, 0), 2) }
        if let v = try? c.decode(Margins.self, forKey: .margins) { margins = v }
        if let v = try? c.decode(Double.self, forKey: .gap), v.isFinite { gap = min(max(v, 0), 400) }
        if let rawRules = try? c.decode([String: String].self, forKey: .rules) {
            var parsed: [String: Rule] = [:]
            for (bundle, val) in rawRules {
                if let r = Rule(rawValue: val) { parsed[bundle] = r }
            }
            rules = parsed
        }
        if let v = try? c.decode([String: Shortcut?].self, forKey: .shortcuts) {
            // File entries overlay the defaults; null clears one shortcut.
            for (name, sc) in v {
                guard let a = Action(rawValue: name) else { continue }
                shortcuts[a] = sc
            }
        }
        if let v = try? c.decode(Bool.self, forKey: .replaceCmdTab) { replaceCmdTab = v }
        if let v = try? c.decode(Bool.self, forKey: .swipeEnabled) { swipeEnabled = v }
        if let v = try? c.decode(Bool.self, forKey: .swipeUpReverse) { swipeUpReverse = v }
        if let v = try? c.decode(Bool.self, forKey: .edgeBlock) { edgeBlock = v }
        if let v = try? c.decode(Double.self, forKey: .edgeWidth) { edgeWidth = min(max(v, 1), 20) }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: K.self)
        try c.encode(marginScale, forKey: .marginScale)
        try c.encode(margins, forKey: .margins)
        try c.encode(gap, forKey: .gap)
        try c.encode(rules, forKey: .rules)
        var sc: [String: Shortcut?] = [:]
        for a in Action.allCases { sc[a.rawValue] = shortcuts[a] }
        try c.encode(sc, forKey: .shortcuts)
        try c.encode(replaceCmdTab, forKey: .replaceCmdTab)
        try c.encode(swipeEnabled, forKey: .swipeEnabled)
        try c.encode(swipeUpReverse, forKey: .swipeUpReverse)
        try c.encode(edgeBlock, forKey: .edgeBlock)
        try c.encode(edgeWidth, forKey: .edgeWidth)
    }

    /// `~/Library/Application Support/fuda/settings.json`
    static var defaultURL: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("fuda/settings.json")
    }

    /// Missing file: defaults. Corrupt file: defaults, and the bad file is kept as `settings.json.bad`.
    static func load(from url: URL) -> Settings {
        guard let data = try? Data(contentsOf: url) else { return .defaults }
        if let s = try? JSONDecoder().decode(Settings.self, from: data) { return s }
        let bad = url.appendingPathExtension("bad")
        try? FileManager.default.removeItem(at: bad)
        try? FileManager.default.moveItem(at: url, to: bad)
        return .defaults
    }

    /// Writes a unique sibling temp file, fsyncs it, then atomically renames it over the target.
    func save(to url: URL) throws {
        let dir = url.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let enc = JSONEncoder()
        enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try enc.encode(self)
        let tmp = dir.appendingPathComponent("\(url.lastPathComponent).tmp.\(getpid()).\(UUID().uuidString)")
        let fd = open(tmp.path, O_WRONLY | O_CREAT | O_TRUNC, 0o644)
        guard fd >= 0 else { throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno)) }
        do {
            try data.withUnsafeBytes { buf in
                guard let base = buf.baseAddress else { return }
                var remaining = buf.count
                var offset = 0
                while remaining > 0 {
                    let written = write(fd, base.advanced(by: offset), remaining)
                    if written < 0 {
                        if errno == EINTR { continue }
                        throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno))
                    }
                    remaining -= written
                    offset += written
                }
            }
            _ = fsync(fd)
            close(fd)
        } catch {
            close(fd)
            try? FileManager.default.removeItem(at: tmp)
            throw error
        }
        guard rename(tmp.path, url.path) == 0 else {
            let e = errno
            try? FileManager.default.removeItem(at: tmp)
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(e))
        }
    }
}
