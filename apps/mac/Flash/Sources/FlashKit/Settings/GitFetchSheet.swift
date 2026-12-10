import SwiftUI

/// Sheet for entering an `https://` Git repository URL to fetch and review as a plugin.
struct GitFetchSheet: View {
    @Bindable var plugins: PluginsSettingsModel

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Install Plugin from Git")
                .font(FlashTextStyle.sheetTitle)
            Text(
                "Enter an https:// Git repository URL. Flash will clone it into a staging folder and show you its permissions before installing."
            )
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textSecondary)
            TextField("https://github.com/owner/plugin.git", text: $plugins.gitURL)
                .textFieldStyle(.roundedBorder)
                .disabled(plugins.isGitFetching)
                .accessibilityIdentifier("flash.plugins.git.url")
                .onSubmit { plugins.fetchGitRepository() }
            if plugins.isGitFetching {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    ProgressView()
                    Text("Fetching repository…")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            ControlNote(error: plugins.gitError, warning: plugins.gitNote)
            HStack {
                Spacer()
                Button("Cancel") { plugins.isGitFetchOpen = false }
                    .keyboardShortcut(.cancelAction)
                Button("Fetch & Review") { plugins.fetchGitRepository() }
                    .disabled(
                        plugins.isGitFetching || plugins.gitURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    )
                    .accessibilityIdentifier("flash.plugins.git.fetch")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: SettingsMetrics.sheetWidth)
        .accessibilityIdentifier("flash.plugins.git")
    }
}
