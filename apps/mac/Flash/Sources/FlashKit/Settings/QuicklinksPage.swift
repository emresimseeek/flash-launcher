import AppKit
import FlashCore
import SwiftUI

struct QuicklinksPage: View {
    @Bindable var model: SettingsModel
    @State private var editing: QuicklinkDraft?

    var body: some View {
        SettingsPageLayout(title: "Quicklinks") {
            StitchSectionCard("Your Quicklinks") {
                ForEach(model.quicklinks, id: \.id) { link in
                    QuicklinkRow(
                        link: link,
                        onEdit: {
                            editing = QuicklinkDraft(
                                id: link.id, name: link.name, url: link.urlTemplate,
                                openWith: link.openWith, tags: TagText.toDisplay(link.tags),
                                opensInFlash: link.opensInFlash, preferExistingTab: link.preferExistingTab)
                        },
                        onRemove: { model.removeQuicklink(id: link.id) })
                }
                Button("Add") {
                    editing = QuicklinkDraft(id: nil, name: "", url: "", openWith: "", tags: "")
                }
                .accessibilityIdentifier("flash.settings.quicklinks.add")
                ControlNote(error: model.errors[.quicklink], warning: nil)
            }
            StitchSectionCard("Icons & Arguments") {
                StitchMenuPicker(
                    "Website Icons", subtitle: "Off never contacts any server",
                    options: FaviconProvider.allCases.map { (value: $0, label: $0.title) },
                    selection: Binding(
                        get: { model.ergonomics.faviconProvider }, set: { model.ergonomics.setFaviconProvider($0) }),
                    identifier: "flash.settings.quicklinks.favicons"
                )
                StitchToggleRow(
                    "Pass Selected Text",
                    subtitle: "Fill an empty first argument with the selected text",
                    isOn: Binding(
                        get: { model.ergonomics.passSelectedText },
                        set: { model.ergonomics.setPassSelectedText($0) }),
                    identifier: "flash.settings.quicklinks.passSelected"
                )
                ControlNote(error: model.ergonomics.errorText, warning: nil)
            }
            StitchSectionCard("Presets") {
                ForEach(QuicklinkPreset.all) { preset in
                    let added = model.hasQuicklinkPreset(preset)
                    HStack {
                        VStack(alignment: .leading) {
                            Text(preset.name)
                            Text(preset.summary)
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                        Spacer()
                        Button(added ? "Added" : "Add Preset") {
                            model.addQuicklinkPreset(preset)
                        }
                        .disabled(added)
                        .accessibilityIdentifier("flash.settings.quicklinks.preset.\(preset.id)")
                    }
                }
            }
        }
        .onAppear {
            if let pending = model.takePendingQuicklinkDraft() {
                editing = pending
            }
        }
        .onChange(of: model.pendingQuicklinkDraft) {
            if let pending = model.takePendingQuicklinkDraft() {
                editing = pending
            }
        }
        .sheet(item: $editing) { draft in
            QuicklinkSheet(draft: draft, resolveApps: { link in model.openWithApps(for: link) }) { saved in
                model.putQuicklink(
                    id: saved.id, name: saved.name, link: saved.url, openWith: saved.openWith,
                    tags: saved.tags, opensInFlash: saved.opensInFlash, preferExistingTab: saved.preferExistingTab)
                editing = nil
            } cancel: {
                editing = nil
            }
        }
    }
}

private struct QuicklinkRow: View {
    let link: Quicklink
    let onEdit: () -> Void
    let onRemove: () -> Void

    var body: some View {
        HStack {
            VStack(alignment: .leading) {
                Text(link.name)
                Text(link.urlTemplate).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                if !link.tags.isEmpty {
                    Text(TagText.toDisplay(link.tags))
                        .font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Spacer()
            Button("Edit", action: onEdit)
            Button("Remove", action: onRemove)
        }
    }
}

/// One candidate app shown in the Quicklink "Open With" picker.
public struct OpenWithOption: Identifiable, Equatable, Sendable {
    public var id: String { stableID }
    public let stableID: String
    public let name: String

    public init(stableID: String, name: String) {
        self.stableID = stableID
        self.name = name
    }
}

/// A quicklink being added or edited.
public struct QuicklinkDraft: Identifiable, Equatable, Sendable {
    public var id: Int64?
    public var name: String
    public var url: String
    public var openWith: String
    public var tags: String
    public var opensInFlash: Bool
    public var preferExistingTab: Bool

    public init(
        id: Int64? = nil, name: String, url: String, openWith: String = "", tags: String = "",
        opensInFlash: Bool = false, preferExistingTab: Bool = false
    ) {
        self.id = id
        self.name = name
        self.url = url
        self.openWith = openWith
        self.tags = tags
        self.opensInFlash = opensInFlash
        self.preferExistingTab = preferExistingTab
    }
}

struct QuicklinkSheet: View {
    @State var draft: QuicklinkDraft
    let resolveApps: (String) -> [OpenWithOption]
    let save: (QuicklinkDraft) -> Void
    let cancel: () -> Void
    @State private var appOptions: [OpenWithOption] = []

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text(draft.id == nil ? "Add Quicklink" : "Edit Quicklink").font(FlashTextStyle.sheetTitle)
            TextField("Name", text: $draft.name)
                .accessibilityIdentifier("flash.settings.quicklink.name")
            TextField("Link", text: $draft.url)
                .accessibilityIdentifier("flash.settings.quicklink.url")
                .onChange(of: draft.url) { refreshApps() }
            Text("Use {query} or {argument name=\"...\"} where input goes; URLs or file paths are supported.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            TextField("Tags (comma-separated)", text: $draft.tags)
                .accessibilityIdentifier("flash.settings.quicklink.tags")
            Picker("Open With", selection: $draft.openWith) {
                Text("Default").tag("")
                ForEach(appOptions) { app in
                    Text(app.name).tag(app.stableID)
                }
                if !draft.openWith.isEmpty && !appOptions.contains(where: { $0.stableID == draft.openWith }) {
                    Text("\(draft.openWith) (Missing)").tag(draft.openWith)
                }
            }
            .onChange(of: draft.openWith) {
                if !draft.openWith.isEmpty {
                    draft.opensInFlash = false
                }
            }
            .accessibilityIdentifier("flash.settings.quicklink.openWith")
            Picker("Open in", selection: $draft.opensInFlash) {
                Text("Browser").tag(false)
                Text("Flash").tag(true)
            }
            .disabled(!draft.openWith.isEmpty)
            .onChange(of: draft.opensInFlash) {
                if draft.opensInFlash {
                    draft.preferExistingTab = false
                }
            }
            .accessibilityIdentifier("flash.settings.quicklink.opensIn")
            Toggle("Prefer Existing Tab", isOn: $draft.preferExistingTab)
                .disabled(draft.opensInFlash)
                .accessibilityIdentifier("flash.settings.quicklink.preferExistingTab")
            Text("Focuses an already-open matching tab via the Flash Browser Extension when connected.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { cancel() }
                Button("Save") { save(draft) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(draft.name.isEmpty || draft.url.isEmpty)
                    .accessibilityIdentifier("flash.settings.quicklink.save")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: SettingsMetrics.sheetWidth)
        .onAppear { refreshApps() }
    }

    private func refreshApps() {
        appOptions = resolveApps(draft.url)
    }
}
