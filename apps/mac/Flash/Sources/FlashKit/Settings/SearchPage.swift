import FlashCore
import Foundation
import Observation
import SwiftUI

/// Model for Settings > Search: root source toggles, root sensitivity and the disabled items list.
@MainActor
@Observable
public final class SearchSettingsModel {
    @ObservationIgnored private var core: CoreClient

    public var sources: [RootSource] = []
    public var sensitivity = "low"
    public var disabledItems: [DisabledItem] = []
    public var sourcesError: String?
    public var sensitivityError: String?
    public var disabledError: String?

    public init(core: CoreClient) {
        self.core = core
        reload()
    }

    public func reload() {
        sources = (try? core.rootSources()) ?? []
        sensitivity = core.stringSetting("root.sensitivity") ?? "low"
        disabledItems = (try? core.disabledItems()) ?? []
    }

    /// Toggles `name` in `[root] sources_off`, keeping every other entry (including unregistered
    /// sources) in one typed write.
    public func setSource(_ name: String, enabled: Bool) {
        let current = (try? core.setting("root.sources_off")).flatMap(TomlList.decode) ?? []
        var next = current.filter { $0 != name }
        if !enabled {
            next.append(name)
        }
        do {
            try core.setSetting("root.sources_off", TomlList.encode(next))
            sourcesError = nil
        } catch {
            sourcesError = LauncherController.text(for: error)
        }
        reload()
    }

    public func setSensitivity(_ value: String) {
        sensitivity = value
        do {
            try core.setSetting("root.sensitivity", SettingsModel.tomlString(value))
            sensitivityError = nil
        } catch {
            sensitivityError = LauncherController.text(for: error)
        }
        reload()
    }

    public func enableItem(_ itemKey: String) {
        do {
            try core.enableItem(itemKey)
            disabledError = nil
        } catch {
            disabledError = LauncherController.text(for: error)
        }
        reload()
    }

    public func detach() {
        core = UnavailableCore()
    }
}

struct SearchPage: View {
    @Bindable var model: SearchSettingsModel

    var body: some View {
        SettingsPageLayout(title: "Search") {
            StitchSectionCard("Show in root search") {
                ForEach(model.sources) { source in
                    Toggle(
                        source.title,
                        isOn: Binding(
                            get: { !source.isOff },
                            set: { model.setSource(source.name, enabled: $0) }
                        )
                    )
                    .accessibilityIdentifier("flash.settings.search.source.\(source.name)")
                }
                ControlNote(error: model.sourcesError, warning: nil)
            }
            StitchSectionCard("Root search sensitivity") {
                StitchMenuPicker(
                    "Matching",
                    options: [
                        ("low", "Low (more results)"),
                        ("high", "High (letters in a row)"),
                    ],
                    selection: Binding(
                        get: { model.sensitivity },
                        set: { model.setSensitivity($0) }
                    ),
                    identifier: "flash.settings.search.sensitivity"
                )
                ControlNote(error: model.sensitivityError, warning: nil)
            }
            StitchSectionCard("Disabled") {
                if model.disabledItems.isEmpty {
                    Text("Disable items from their ⌘K menu.")
                        .foregroundStyle(FlashStyle.textSecondary)
                } else {
                    ForEach(model.disabledItems) { item in
                        DisabledItemRow(item: item) {
                            model.enableItem(item.itemKey)
                        }
                    }
                }
                ControlNote(error: model.disabledError, warning: nil)
            }
        }
    }
}

private struct DisabledItemRow: View {
    let item: DisabledItem
    let onEnable: () -> Void

    var body: some View {
        HStack {
            Text(item.isMissing ? "\(item.itemKey) (missing)" : item.title)
                .foregroundStyle(item.isMissing ? FlashStyle.textSecondary : FlashStyle.textPrimary)
            Spacer()
            Button("Enable", action: onEnable)
                .accessibilityIdentifier("flash.settings.search.enable.\(item.itemKey)")
        }
    }
}
