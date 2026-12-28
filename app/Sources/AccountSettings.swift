import AppKit
import SwiftUI

@MainActor
final class AccountEditor: ObservableObject {
    static let tools = ["Claude", "Codex"]

    @Published private(set) var accounts: [UsageAccount] = []
    @Published private(set) var error: String?
    @Published var newTool = "Claude"
    @Published var newName = ""
    @Published var newFolder = ""

    private let home: String
    private let onChange: () -> Void

    init(home: String = NSHomeDirectory(), onChange: @escaping () -> Void) {
        self.home = home
        self.onChange = onChange
    }

    var canAdd: Bool {
        ![newName, newFolder].contains { $0.trimmingCharacters(in: .whitespaces).isEmpty }
    }

    func load() {
        apply { try CoreBridge.accounts(home: home) }
    }

    func add() {
        let changed = change {
            try CoreBridge.addAccount(home: home, tool: newTool, name: newName, folder: newFolder)
        }
        if changed {
            newName = ""
            newFolder = ""
        }
    }

    func rename(_ account: UsageAccount, to name: String) {
        guard name.trimmingCharacters(in: .whitespaces) != account.name else { return }
        change {
            try CoreBridge.addAccount(home: home, tool: account.tool, name: name, folder: account.folder)
        }
    }

    func remove(_ account: UsageAccount) {
        change { try CoreBridge.removeAccount(home: home, tool: account.tool, folder: account.folder) }
    }

    @discardableResult
    private func change(_ action: () throws -> UsageAccountList) -> Bool {
        let changed = apply(action)
        if changed { onChange() }
        return changed
    }

    @discardableResult
    private func apply(_ action: () throws -> UsageAccountList) -> Bool {
        do {
            let list = try action()
            accounts = list.accounts
            error = list.fileProblems.isEmpty ? nil : list.fileProblems.joined(separator: "\n")
            return true
        } catch {
            self.error = error.localizedDescription
            return false
        }
    }
}

struct AccountRow: View {
    let account: UsageAccount
    @ObservedObject var editor: AccountEditor
    @State private var name: String

    init(account: UsageAccount, editor: AccountEditor) {
        self.account = account
        self.editor = editor
        _name = State(initialValue: account.name)
    }

    private var isEdited: Bool {
        name.trimmingCharacters(in: .whitespaces) != account.name
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(account.tool).frame(width: 50, alignment: .leading)
                TextField("Name", text: $name)
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { editor.rename(account, to: name) }
                if isEdited {
                    Button("Rename") { editor.rename(account, to: name) }
                }
                if !account.isDefault {
                    Button("Remove") { editor.remove(account) }
                }
            }
            if let problem = account.problem {
                Text(problem).font(.caption).foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                Text(account.shortFolder + (account.found ? "" : " (no usage here yet)"))
                    .font(.caption).foregroundStyle(.secondary)
                    .lineLimit(1).truncationMode(.middle)
            }
        }
    }
}

struct AccountRows: View {
    @ObservedObject var editor: AccountEditor

    var body: some View {
        ForEach(editor.accounts) { AccountRow(account: $0, editor: editor) }
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Picker("Tool", selection: $editor.newTool) {
                    ForEach(AccountEditor.tools, id: \.self) { Text($0) }
                }
                .labelsHidden().fixedSize()
                TextField("Name", text: $editor.newName, prompt: Text("Name, for example Work"))
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
            }
            HStack {
                TextField("Folder", text: $editor.newFolder, prompt: Text("~/.claude-work"))
                    .labelsHidden()
                    .textFieldStyle(.roundedBorder)
                Button("Choose…", action: chooseFolder)
                Button("Add") { editor.add() }.disabled(!editor.canAdd)
            }
        }
        if let e = editor.error {
            Text(e).font(.caption).foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
        }
        Text("Do you use a second login with its own folder (CLAUDE_CONFIG_DIR or CODEX_HOME)? Add that folder to see the cost of each account. The app reads only the usage files in it. Totals and the budget cover all accounts. Subscription limits are not split by account. If you remove an account, its counted usage stays, under the path of its folder.")
            .font(.caption).foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func chooseFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.showsHiddenFiles = true
        panel.directoryURL = URL(fileURLWithPath: NSHomeDirectory())
        panel.prompt = "Choose"
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let url = panel.url else { return }
        editor.newFolder = url.path
    }
}
