import Foundation
import os
import Security

enum Credentials {
    enum ClaudeAccess {
        case token(String)
        case denied
        case missing
    }

    private static let trace = Logger(subsystem: "app.aiusagemeter.AIUsageMeter", category: "keychain")

    private static let lock = NSLock()
    private static var cache = TokenCache()
    private static var deniedUntil: Date?
    private static let backoff: TimeInterval = 60 * 60
    private static let accountKey = "claudeKeychainAccount"

    struct TokenCache {
        private(set) var token: String?
        private var expiredAt: Date?
        private var storedAt: Date?
        static let holdOff: TimeInterval = 30 * 60

        var isExpired: Bool { token != nil && expiredAt != nil }

        func usable(now: Date, keychainModified: Date? = nil) -> String? {
            guard let token else { return nil }
            if keychainChanged(keychainModified) { return nil }
            if let expiredAt, now >= expiredAt.addingTimeInterval(Self.holdOff) { return nil }
            return token
        }

        func keychainChanged(_ keychainModified: Date?) -> Bool {
            guard expiredAt != nil, let keychainModified, let storedAt else { return false }
            return keychainModified > storedAt
        }

        mutating func noteRead(now: Date) {
            storedAt = now
        }

        mutating func store(_ new: String, now: Date) {
            storedAt = now
            if new == token, expiredAt != nil {
                expiredAt = now
            } else {
                token = new
                expiredAt = nil
            }
        }

        mutating func markExpired(now: Date) {
            if token != nil, expiredAt == nil { expiredAt = now }
        }
    }

    static func claudeAccess() -> ClaudeAccess {
        lock.lock()
        defer { lock.unlock() }
        let changed = cache.isExpired ? newestKeychainChange() : nil
        if let t = cache.usable(now: Date(), keychainModified: changed) {
            trace.debug("claude token served from memory, no keychain read")
            return .token(t)
        }
        if cache.keychainChanged(changed) {
            trace.info("keychain item changed since the token was stored: reading the new login")
        }
        if let until = deniedUntil, until > Date() {
            trace.info("keychain read skipped: access was denied, waiting")
            return .denied
        }
        cache.noteRead(now: Date())

        let list: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecReturnAttributes as String: true,
            kSecMatchLimit as String: kSecMatchLimitAll,
        ]
        var listed: CFTypeRef?
        let listStatus = SecItemCopyMatching(list as CFDictionary, &listed)
        if listStatus == errSecItemNotFound { return .missing }
        guard listStatus == errSecSuccess, let rows = listed as? [[String: Any]] else {
            deniedUntil = Date().addingTimeInterval(backoff)
            return .denied
        }
        let items = rows.compactMap { r -> KeychainItem? in
            guard let account = r[kSecAttrAccount as String] as? String else { return nil }
            return KeychainItem(account: account, modified: r[kSecAttrModificationDate as String] as? Date ?? .distantPast)
        }
        var denied = false
        let preferred = UserDefaults.standard.string(forKey: accountKey)
        trace.info("keychain read starts: \(items.count) matching items, preferred account known: \(preferred != nil)")
        let found = pickClaudeLogin(items, preferred: preferred) { item in
            switch readWithSecurityTool(account: item.account) {
            case .data(let data):
                trace.info("keychain item read through the security tool")
                return data
            case .notFound:
                trace.info("security tool: item not found")
                return nil
            case .refused:
                trace.info("security tool: access refused")
                denied = true
                return nil
            case .failed:
                break
            }
            trace.info("keychain item read (may show a macOS prompt)")
            let q: [String: Any] = [
                kSecClass as String: kSecClassGenericPassword,
                kSecAttrService as String: service,
                kSecAttrAccount as String: item.account,
                kSecReturnData as String: true,
                kSecMatchLimit as String: kSecMatchLimitOne,
            ]
            var out: CFTypeRef?
            let status = SecItemCopyMatching(q as CFDictionary, &out)
            if status == errSecSuccess { return out as? Data }
            trace.info("keychain item read failed, status \(status)")
            if status != errSecItemNotFound { denied = true }
            return nil
        }
        if let found {
            cache.store(found.token, now: Date())
            UserDefaults.standard.set(found.account, forKey: accountKey)
            return .token(found.token)
        }
        if denied {
            deniedUntil = Date().addingTimeInterval(backoff)
            return .denied
        }
        return .missing
    }

    private static let service = "Claude Code-credentials"

    enum ToolRead: Equatable {
        case data(Data)
        case notFound
        case refused
        case failed
    }

    static func readWithSecurityTool(account: String, timeout: TimeInterval = 90) -> ToolRead {
        guard let r = runTool(URL(fileURLWithPath: "/usr/bin/security"),
                              ["find-generic-password", "-s", service, "-a", account, "-w"],
                              timeout: timeout) else { return .failed }
        return classifyToolRead(status: r.status, output: r.output)
    }

    static func classifyToolRead(status: Int32, output: Data) -> ToolRead {
        switch status {
        case 0:
            guard let d = securityToolData(output) else { return .failed }
            return .data(d)
        case 44: return .notFound
        case 128, 51, 36: return .refused
        default: return .failed
        }
    }

    static func securityToolData(_ raw: Data) -> Data? {
        var d = raw
        while let last = d.last, last == 0x0A || last == 0x0D { d.removeLast() }
        if d.isEmpty { return nil }
        if d.first != 0x7B, d.count % 2 == 0, let decoded = decodeHex(d) { return decoded }
        return d
    }

    private static func decodeHex(_ d: Data) -> Data? {
        var out = Data(capacity: d.count / 2)
        var high: UInt8?
        for c in d {
            let v: UInt8
            switch c {
            case 0x30...0x39: v = c - 0x30
            case 0x61...0x66: v = c - 0x61 + 10
            case 0x41...0x46: v = c - 0x41 + 10
            default: return nil
            }
            if let h = high { out.append(h << 4 | v); high = nil } else { high = v }
        }
        return out
    }

    private final class Capture: @unchecked Sendable { var data = Data() }

    static func runTool(_ exe: URL, _ args: [String], timeout: TimeInterval) -> (status: Int32, output: Data)? {
        let p = Process()
        p.executableURL = exe
        p.arguments = args
        let out = Pipe()
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        p.standardInput = FileHandle.nullDevice
        let done = DispatchSemaphore(value: 0)
        p.terminationHandler = { _ in done.signal() }
        do { try p.run() } catch { return nil }
        let capture = Capture()
        let readDone = DispatchSemaphore(value: 0)
        DispatchQueue.global().async {
            capture.data = out.fileHandleForReading.readDataToEndOfFile()
            readDone.signal()
        }
        if done.wait(timeout: .now() + timeout) == .timedOut {
            p.terminate()
            if done.wait(timeout: .now() + 2) == .timedOut { kill(p.processIdentifier, SIGKILL) }
            return nil
        }
        if readDone.wait(timeout: .now() + 5) == .timedOut { return nil }
        return (p.terminationStatus, capture.data)
    }

    private static func newestKeychainChange() -> Date? {
        let list: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecReturnAttributes as String: true,
            kSecMatchLimit as String: kSecMatchLimitAll,
        ]
        var listed: CFTypeRef?
        guard SecItemCopyMatching(list as CFDictionary, &listed) == errSecSuccess,
              let rows = listed as? [[String: Any]] else { return nil }
        return rows.compactMap { $0[kSecAttrModificationDate as String] as? Date }.max()
    }

    struct KeychainItem: Equatable {
        let account: String
        let modified: Date
    }

    static func claudeToken(in data: Data) -> String? {
        guard let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let oauth = obj["claudeAiOauth"] as? [String: Any],
              let token = oauth["accessToken"] as? String, !token.isEmpty
        else { return nil }
        return token
    }

    static func newestFirst(_ items: [KeychainItem]) -> [KeychainItem] {
        items.sorted { $0.modified > $1.modified }
    }

    static func pickClaudeToken(_ items: [KeychainItem], read: (KeychainItem) -> Data?) -> String? {
        pickClaudeLogin(items, preferred: nil, read: read)?.token
    }

    static func pickClaudeLogin(_ items: [KeychainItem], preferred: String?,
                                read: (KeychainItem) -> Data?) -> (token: String, account: String)? {
        var ordered = newestFirst(items)
        if let preferred, let i = ordered.firstIndex(where: { $0.account == preferred }) {
            ordered.insert(ordered.remove(at: i), at: 0)
        }
        for item in ordered {
            if let data = read(item), let token = claudeToken(in: data) { return (token, item.account) }
        }
        return nil
    }

    static func markClaudeTokenExpired() {
        trace.info("claude token expired: next keychain read is allowed after the wait")
        lock.lock()
        cache.markExpired(now: Date())
        lock.unlock()
    }

    static func resetBackoff() {
        lock.lock()
        deniedUntil = nil
        lock.unlock()
    }

    static func codexAuth() -> (token: String, account: String)? {
        let url = URL(fileURLWithPath: NSHomeDirectory() + "/.codex/auth.json")
        guard let data = try? Data(contentsOf: url),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let tokens = obj["tokens"] as? [String: Any],
              let token = tokens["access_token"] as? String, !token.isEmpty
        else { return nil }
        return (token, tokens["account_id"] as? String ?? "")
    }
}
