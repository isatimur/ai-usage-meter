import Foundation
import os
import Security

/// Reads the logins that Claude Code and Codex already keep on this Mac.
/// The tokens go to Rust for one request each. They are never written to disk or logged here.
enum Credentials {
    enum ClaudeAccess {
        case token(String)
        /// The user closed or denied the macOS prompt. We stop asking for a while.
        case denied
        case missing
    }

    /// Every Keychain read can raise a macOS prompt, so each one leaves a line here.
    /// No token and no account name is ever logged. Read it with:
    /// /usr/bin/log show --last 1h --predicate 'subsystem == "app.aiusagemeter.AIUsageMeter"'
    private static let trace = Logger(subsystem: "app.aiusagemeter.AIUsageMeter", category: "keychain")

    private static let lock = NSLock()
    private static var cache = TokenCache()         // in memory only, gone when the app quits
    private static var deniedUntil: Date?
    private static let backoff: TimeInterval = 60 * 60
    /// The account that held the login last time. The name is not a secret. Reading only
    /// this item means one macOS prompt, not one per item.
    private static let accountKey = "claudeKeychainAccount"

    /// The Claude token, held in memory. When the API says it expired, we keep serving it for
    /// a while instead of reading the Keychain again: Claude Code refreshes the item only
    /// while it runs, so an early re-read finds the same expired token and shows a prompt for nothing.
    /// The wait ends when the time is up, or sooner when Claude Code changes the Keychain item.
    struct TokenCache {
        private(set) var token: String?
        private var expiredAt: Date?
        private var storedAt: Date?
        static let holdOff: TimeInterval = 30 * 60

        /// True while the API has rejected the token and we wait before reading the Keychain again.
        var isExpired: Bool { token != nil && expiredAt != nil }

        /// The token to use now, or nil when the Keychain must be read.
        /// `keychainModified` is when the Keychain item last changed. Listing it raises no prompt.
        /// If Claude Code changed the item after we stored the token, the wait is over:
        /// the item holds a newer token.
        func usable(now: Date, keychainModified: Date? = nil) -> String? {
            guard let token else { return nil }
            if keychainChanged(keychainModified) { return nil }
            if let expiredAt, now >= expiredAt.addingTimeInterval(Self.holdOff) { return nil }
            return token
        }

        /// True when the token is marked expired and the item changed after we last read it.
        func keychainChanged(_ keychainModified: Date?) -> Bool {
            guard expiredAt != nil, let keychainModified, let storedAt else { return false }
            return keychainModified > storedAt
        }

        /// A read found no login (or was denied). Count it as the last look at the item, so the same
        /// change does not trigger a read on every poll.
        mutating func noteRead(now: Date) {
            storedAt = now
        }

        mutating func store(_ new: String, now: Date) {
            storedAt = now
            if new == token, expiredAt != nil {
                expiredAt = now           // same expired token again: wait again
            } else {
                token = new
                expiredAt = nil
            }
        }

        mutating func markExpired(now: Date) {
            if token != nil, expiredAt == nil { expiredAt = now }
        }
    }

    /// Claude Code keeps its login in the Keychain. macOS asks for the login password.
    /// The token stays in memory, so macOS is asked once per launch, not on every poll.
    /// This call can block on the prompt, so call it off the main thread.
    static func claudeAccess() -> ClaudeAccess {
        lock.lock()
        defer { lock.unlock() }
        // While the token is marked expired, look at the item's change date (no prompt).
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
        // From here on we look at the item again. Remember when, even if no login turns up.
        cache.noteRead(now: Date())

        // Listing attributes never asks for a password.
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
            // Claude Code writes the item with /usr/bin/security, so that tool is on the item's
            // access list and reads it without a password. This also holds after Claude Code
            // rewrites the item, which resets any "Always Allow" given to this app.
            switch readWithSecurityTool(account: item.account) {
            case .data(let data):
                trace.info("keychain item read through the security tool")
                return data
            case .notFound:
                trace.info("security tool: item not found")
                return nil
            case .refused:
                // The user said no, or the keychain is locked. Do not show a second dialog.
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
            // Denied, cancelled, or the keychain is locked. The code is not a secret.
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
            // Do not ask again right away.
            deniedUntil = Date().addingTimeInterval(backoff)
            return .denied
        }
        return .missing
    }

    private static let service = "Claude Code-credentials"

    /// What reading the item through `/usr/bin/security` gave.
    enum ToolRead: Equatable {
        case data(Data)   // the item's data
        case notFound     // no such item: do not ask again
        case refused      // the user said no, or the keychain is locked: do not ask again
        case failed       // anything else (no tool, timeout, odd exit): the direct read may still work
    }

    /// Reads one item through `/usr/bin/security`. Arguments go straight to the process, never
    /// through a shell. The output is not logged. The wait is long because the tool shows a
    /// dialog when it lacks access, and the user needs time to answer it.
    static func readWithSecurityTool(account: String, timeout: TimeInterval = 90) -> ToolRead {
        guard let r = runTool(URL(fileURLWithPath: "/usr/bin/security"),
                              ["find-generic-password", "-s", service, "-a", account, "-w"],
                              timeout: timeout) else { return .failed }
        return classifyToolRead(status: r.status, output: r.output)
    }

    /// Exit codes of `security` are the low byte of the OSStatus: 44 not found,
    /// 128 cancelled by the user, 51 authorization failed, 36 interaction not allowed (locked).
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

    /// `security -w` ends its output with a newline, and prints hex instead of text when the
    /// data holds a non-ASCII or control byte. An empty answer is no answer.
    static func securityToolData(_ raw: Data) -> Data? {
        var d = raw
        while let last = d.last, last == 0x0A || last == 0x0D { d.removeLast() }
        if d.isEmpty { return nil }
        // JSON starts with "{". Only an all-hex answer of even length is decoded.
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

    /// Runs a program and returns its exit status and standard output. Nil when it cannot start
    /// or does not finish within `timeout` seconds (it is stopped then).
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
        // A child of the tool could keep the pipe open. Do not wait for it for long.
        if readDone.wait(timeout: .now() + 5) == .timedOut { return nil }
        return (p.terminationStatus, capture.data)
    }

    /// When any Claude Code item last changed. Listing attributes never raises a prompt.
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

    /// One keychain item: its account name and when it last changed.
    struct KeychainItem: Equatable {
        let account: String
        let modified: Date
    }

    /// The access token inside one item's data, or nil when the item holds no Claude login
    /// (it can hold other logins only).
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

    /// Claude Code can leave more than one item under the same service name. Try the newest
    /// first and use the first one that holds a Claude login.
    static func pickClaudeToken(_ items: [KeychainItem], read: (KeychainItem) -> Data?) -> String? {
        pickClaudeLogin(items, preferred: nil, read: read)?.token
    }

    /// Same, but reads the item of the `preferred` account first, and returns which account held the login.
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

    /// The API said the token expired. Keep it for a while and read the Keychain again later.
    static func markClaudeTokenExpired() {
        trace.info("claude token expired: next keychain read is allowed after the wait")
        lock.lock()
        cache.markExpired(now: Date())
        lock.unlock()
    }

    /// The user asked again (switch toggled, Refresh pressed): allow a new prompt.
    static func resetBackoff() {
        lock.lock()
        deniedUntil = nil
        lock.unlock()
    }

    /// Codex keeps its login in `~/.codex/auth.json`.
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
