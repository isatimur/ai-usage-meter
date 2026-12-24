import Foundation

struct HookEvent: Equatable {
    static let quotaLow = "quota_low"
    static let quotaReset = "quota_reset"
    static let refreshFailed = "refresh_failed"
    static let names: Set<String> = [quotaLow, quotaReset, refreshFailed]

    let name: String
    let tool: String
    let window: String
    let level: String
    let percent: Int
    let resetsAtMs: Int64?

    var environment: [String: String] {
        var env = [
            "AIUM_EVENT": name,
            "AIUM_TOOL": tool,
            "AIUM_WINDOW": window,
            "AIUM_LEVEL": level,
            "AIUM_PERCENT": String(percent),
        ]
        if let resetsAtMs { env["AIUM_RESETS_AT"] = String(resetsAtMs / 1000) }
        return env
    }
}

struct HookCommand: Decodable, Equatable {
    let event: String
    let command: [String]

    var isRunnable: Bool {
        guard HookEvent.names.contains(event), let program = command.first, program.hasPrefix("/") else { return false }
        return FileManager.default.isExecutableFile(atPath: program)
    }
}

struct HookConfig: Decodable {
    let hooks: [HookCommand]
}

struct WindowMemory: Codable, Equatable {
    var resetsAtMs: Int64
    var percent: Double
}

struct HookState: Codable, Equatable {
    var sent: [String] = []
    var windows: [String: WindowMemory] = [:]
    var failing: [String] = []
}

enum HookPlanner {
    static let resetJitterMs: Int64 = 60_000
    static let sentLimit = 200

    static func plan(bundle: LimitsBundle, state: HookState, now: Date = Date()) -> (events: [HookEvent], state: HookState) {
        var events: [HookEvent] = []
        var next = state
        var failing = Set<String>()
        for (tool, limits) in [("Claude", bundle.claude), ("Codex", bundle.codex)] {
            guard let limits else { continue }
            if limits.windows == nil, limits.error != nil {
                failing.insert(tool)
                if !state.failing.contains(tool) {
                    events.append(HookEvent(
                        name: HookEvent.refreshFailed, tool: tool, window: "",
                        level: limits.kind ?? "error", percent: 0, resetsAtMs: nil))
                }
                continue
            }
            for w in limits.windows ?? [] {
                let key = "\(tool)|\(w.label)"
                let percent = Int(w.percent.rounded())
                if let before = state.windows[key], let resets = w.resetsAtMs,
                   resets > before.resetsAtMs + resetJitterMs, before.percent >= LimitAlerts.warnPercent {
                    events.append(HookEvent(
                        name: HookEvent.quotaReset, tool: tool, window: w.label,
                        level: "reset", percent: percent, resetsAtMs: resets))
                }
                var period = w.resetsAtMs ?? 0
                if let before = state.windows[key], abs(period - before.resetsAtMs) <= resetJitterMs {
                    period = before.resetsAtMs
                }
                if w.resetsAtMs != nil {
                    next.windows[key] = WindowMemory(resetsAtMs: period, percent: w.percent)
                }
                for (level, _) in LimitAlerts.levels(for: w, now: now) {
                    let sentKey = "\(key)|\(period)|\(level)"
                    guard !next.sent.contains(sentKey) else { continue }
                    next.sent.append(sentKey)
                    events.append(HookEvent(
                        name: HookEvent.quotaLow, tool: tool, window: w.label,
                        level: level, percent: percent, resetsAtMs: w.resetsAtMs))
                }
            }
        }
        next.failing = failing.sorted()
        next.sent = Array(next.sent.suffix(sentLimit))
        return (events, next)
    }
}

enum HookRunner {
    static let timeout: TimeInterval = 10
    static let stateKey = "hookState"

    static var configURL: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/ai-usage-meter/hooks.json")
    }

    static func parse(_ data: Data) -> [HookCommand] {
        guard let config = try? JSONDecoder().decode(HookConfig.self, from: data) else { return [] }
        return config.hooks.filter(\.isRunnable)
    }

    static func environment(for event: HookEvent) -> [String: String] {
        var env = ["PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": NSHomeDirectory()]
        env.merge(event.environment) { _, new in new }
        return env
    }

    @discardableResult
    static func execute(_ hook: HookCommand, event: HookEvent) -> Int32? {
        guard let program = hook.command.first else { return nil }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: program)
        process.arguments = Array(hook.command.dropFirst())
        process.environment = environment(for: event)
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        let finished = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in finished.signal() }
        guard (try? process.run()) != nil else { return nil }
        if finished.wait(timeout: .now() + timeout) == .timedOut {
            process.terminate()
            return nil
        }
        return process.terminationStatus
    }

    static func fire(_ events: [HookEvent], with hooks: [HookCommand]) {
        guard !events.isEmpty, !hooks.isEmpty else { return }
        DispatchQueue.global(qos: .utility).async {
            for event in events {
                for hook in hooks where hook.event == event.name {
                    execute(hook, event: event)
                }
            }
        }
    }

    static func process(_ bundle: LimitsBundle) {
        guard let data = try? Data(contentsOf: configURL) else { return }
        let hooks = parse(data)
        guard !hooks.isEmpty else { return }
        let stored = UserDefaults.standard.data(forKey: stateKey)
        let state = stored.flatMap { try? JSONDecoder().decode(HookState.self, from: $0) } ?? HookState()
        let (events, next) = HookPlanner.plan(bundle: bundle, state: state)
        if let encoded = try? JSONEncoder().encode(next) {
            UserDefaults.standard.set(encoded, forKey: stateKey)
        }
        fire(events, with: hooks)
    }
}
