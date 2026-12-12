import AppKit
import FlashCore
import SwiftUI

/// The menu bar item's native pull-down menu (`MenuBarExtra` with the `.menu` style), so AppKit
/// draws every row, check mark, submenu and key equivalent the way system menus look.
public struct MenuContent: View {
    let model: AppModel
    let actions: MenuActions

    public init(model: AppModel, actions: MenuActions) {
        self.model = model
        self.actions = actions
    }

    public var body: some View {
        // macOS menus show a `Label` as its title alone unless this style asks for the icon too.
        Group {
            launchSection
            Divider()
            scopesSection
            Divider()
            communitySection
            Divider()
            appSection
            Divider()
            Button {
                actions.openLogFolder()
            } label: {
                Label("Reveal Logs", systemImage: "folder")
            }
            Button {
                actions.quit()
            } label: {
                Label("Quit Flash", systemImage: "power")
            }
            .keyboardShortcut("q", modifiers: .command)
        }
        .labelStyle(.titleAndIcon)
    }

    // MARK: Launch, status and alerts

    @ViewBuilder
    private var launchSection: some View {
        // The launcher hotkey is global and user-chosen, so it goes in the title rather than a key
        // equivalent, which would claim a second, menu-local binding.
        Button {
            actions.open()
        } label: {
            Label(model.hotkeyDisplay.map { "Open Flash (\($0))" } ?? "Open Flash", systemImage: "bolt.fill")
        }
        if model.releaseChannel.isNightly {
            Text(nightlyLine)
        }
        if let ready = model.updateState.readyUpdate {
            Button {
                actions.installUpdate()
            } label: {
                Label("Install Update & Restart (\(ready.shortLabel))", systemImage: "arrow.down.circle.fill")
            }
            if !ready.releaseNotes.isEmpty {
                Button {
                    actions.openUpdateNotes()
                } label: {
                    Label("View Update Notes", systemImage: "doc.text")
                }
            }
        }
        focusSection
        if let timer = model.activeTimer {
            Text("\(timer.title) \u{00B7} \(timer.remainingText)")
            Button {
                actions.toggleActiveTimer(timer.id)
            } label: {
                Label("\(timer.primaryVerb) Timer", systemImage: timer.isRunning ? "pause.fill" : "play.fill")
            }
        }
        ForEach(Array(alertItems.enumerated()), id: \.offset) { _, item in
            alertRow(item)
        }
    }

    /// The running Focus session: its countdown line and the controls the status item also has.
    @ViewBuilder
    private var focusSection: some View {
        if let focus = model.focusMenu {
            Text(focus.line)
            Button {
                actions.focusPauseResume()
            } label: {
                Label(
                    focus.isPaused ? "Resume Focus" : "Pause Focus",
                    systemImage: focus.isPaused ? "play.fill" : "pause.fill")
            }
            if focus.status == .active, !focus.snoozeMinutes.isEmpty {
                Menu {
                    ForEach(focus.snoozeMinutes, id: \.self) { minutes in
                        Button("\(minutes) min") { actions.focusSnooze(minutes) }
                    }
                } label: {
                    Label("Snooze Focus", systemImage: "moon.zzz")
                }
            }
            Button {
                actions.focusComplete()
            } label: {
                Label("Complete Focus", systemImage: "checkmark.circle")
            }
        }
    }

    private var nightlyLine: String {
        let commit = model.buildCommit.map { " (\($0))" } ?? ""
        return "Flash Nightly\(commit) \u{00B7} Pre-release"
    }

    /// The model's attention lines; plugin management lives under Tools instead.
    private var alertItems: [MenuItem] {
        model.menuItems.filter { item in
            switch item {
            case .permission, .filesAccess, .automation, .accountAttention, .status, .note:
                return true
            case .open, .expandSnippets, .welcome, .settings, .localPlugins, .openLogFolder, .quit:
                return false
            }
        }
    }

    @ViewBuilder
    private func alertRow(_ item: MenuItem) -> some View {
        switch item {
        // Short titles keep the menu narrow; the pane each one opens explains the problem.
        case .permission:
            alertButton("Grant Snippet Permissions\u{2026}", action: actions.permission)
        case .filesAccess:
            alertButton("Allow Full Disk Access\u{2026}", action: actions.filesSettings)
        case .automation:
            alertButton("Allow Automation\u{2026}", action: actions.appActionsSettings)
        case .accountAttention:
            alertButton(item.title, action: actions.accountSettings)
        case .status(let text), .note(let text):
            Text(text)
        default:
            EmptyView()
        }
    }

    private func alertButton(_ text: String, action: @escaping @MainActor () -> Void) -> some View {
        Button(action: action) {
            Label(text, systemImage: "exclamationmark.triangle.fill")
        }
    }

    // MARK: Scopes and tools

    @ViewBuilder
    private var scopesSection: some View {
        scopeButton("Clipboard History", systemImage: "doc.on.clipboard", scope: "clipboard")
        scopeButton("Search Files", systemImage: "magnifyingglass", scope: "files")
        scopeButton("Quicklinks", systemImage: "link", scope: "quicklinks")
        if let clip = model.latestClipboardText, !clip.isEmpty {
            Button {
                actions.copyLatestClipboard(clip)
            } label: {
                Label("Copy \u{201C}\(Self.singleLinePreview(clip))\u{201D}", systemImage: "doc.on.doc")
            }
        }
        // Top level because it is a core launcher switch, and the real-app UI suite presses it
        // from the menu's first level through AX.
        Toggle(isOn: Binding(get: { model.isExpandOn }, set: { actions.setExpand($0) })) {
            Label("Expand Snippets", systemImage: "text.insert")
        }
        toolsMenu
    }

    private func scopeButton(_ title: String, systemImage: String, scope: String) -> some View {
        Button {
            actions.openScope(scope)
        } label: {
            Label(title, systemImage: systemImage)
        }
    }

    // MARK: Community, app and updates

    @ViewBuilder
    private var communitySection: some View {
        Button {
            FlashProject.openRepository()
        } label: {
            Label("Star on GitHub", systemImage: "star.fill")
        }
        .accessibilityIdentifier("flash.menu.github-star")
        Button {
            FlashProject.openDocumentation()
        } label: {
            Label("Documentation", systemImage: "book")
        }
        Button {
            FlashProject.openIssues()
        } label: {
            Label("Report an Issue…", systemImage: "exclamationmark.bubble")
        }
    }

    @ViewBuilder
    private var appSection: some View {
        Button {
            actions.openWhatsNew()
        } label: {
            Label("What's New in Flash", systemImage: "sparkles")
        }
        if model.updateState.readyUpdate == nil {
            Button {
                actions.checkForUpdates()
            } label: {
                Label(updateMenuTitle, systemImage: "arrow.triangle.2.circlepath")
            }
        }
        Button {
            actions.welcome()
        } label: {
            Label("Welcome to Flash…", systemImage: "hand.wave")
        }
        Button {
            actions.settings()
        } label: {
            Label("Settings…", systemImage: "gearshape")
        }
        .keyboardShortcut(",", modifiers: .command)
    }

    private var updateMenuTitle: String {
        switch model.updateState {
        case .checking: "Checking for Updates\u{2026}"
        case .downloading(let version): "Downloading \(version)\u{2026}"
        case .ready(let update): "Update Ready (\(update.shortLabel))"
        case .installing: "Installing Update\u{2026}"
        case .upToDate: "Up to Date \u{2014} Check Again"
        case .failed: "Update Check Failed \u{2014} Retry"
        case .idle: "Check for Updates\u{2026}"
        }
    }

    /// Characters of the latest clip shown in the native menu item title.
    static let previewMaxChars: Int = 40

    static func singleLinePreview(_ text: String) -> String {
        let compact = text.split(whereSeparator: \.isNewline).joined(separator: " ")
        if compact.count <= previewMaxChars {
            return compact
        }
        return String(compact.prefix(previewMaxChars)) + "\u{2026}"
    }

    /// Plugins that can be removed from the menu: excludes loading entries (empty id) and
    /// duplicates, so `ForEach` never sees duplicate ids.
    static func removablePlugins(_ plugins: [InstalledPlugin]) -> [InstalledPlugin] {
        plugins.filter { !$0.id.isEmpty && $0.state != .duplicate }
    }
}
