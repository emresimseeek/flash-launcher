import FlashCore
import SwiftUI

/// The Files page: access, the index, the folders it covers and what it skips.
struct FilesPage: View {
    @Bindable var model: FilesSettingsModel

    var body: some View {
        SettingsPageLayout(title: "Files") {
            StitchSectionCard("Full Disk Access") {
                FilesAccessRow(model: model)
            }
            StitchSectionCard("File Search") {
                FilesIndexRow(model: model)
            }
            StitchSectionCard("Folders") {
                ForEach(model.roots) { root in
                    RootRow(root: root, onRemove: { model.removeRoot(root.raw) })
                }
                Button("+") { model.addRoot() }
            }
            .accessibilityIdentifier("flash.files.roots")
            StitchSectionCard("Skipped folder names") {
                ForEach(model.skip, id: \.self) { name in
                    SkipRow(name: name, onRemove: { model.removeSkip(name) })
                }
                HStack {
                    TextField("Folder name", text: $model.newSkip).onSubmit { model.addSkip() }
                    Button("Add") { model.addSkip() }
                }
                ControlNote(error: model.error, warning: nil)
            }
            .accessibilityIdentifier("flash.files.skip")
            StitchSectionCard("Excluded") {
                ForEach(model.exclude, id: \.self) { path in
                    SkipRow(name: path, onRemove: { model.removeExclude(path) })
                }
                Text("Flash skips these files and folders in search.").font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .accessibilityIdentifier("flash.files.exclude")
            StitchSectionCard {
                Toggle(
                    "Skip hidden folders",
                    isOn: Binding(get: { model.skipsHidden }, set: { model.setSkipHidden($0) })
                )
            }
        }
    }
}

private struct FilesAccessRow: View {
    let model: FilesSettingsModel

    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                Text("Files in protected folders")
                Spacer()
                Text(model.accessText).foregroundStyle(FlashStyle.textSecondary)
            }
            if !model.isAccessGranted {
                Button("Grant Access…") { model.onGrant?() }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.files.access")
    }
}

private struct FilesIndexRow: View {
    let model: FilesSettingsModel

    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                Text(model.indexText)
                Spacer()
                Button("Refresh Files") { model.rebuild() }
            }
            if model.isTruncated {
                Text(FilesLine.full.text(scanned: 0)).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.files.index")
    }
}

private struct RootRow: View {
    let root: FilesRoot
    let onRemove: () -> Void

    var body: some View {
        HStack {
            Text(root.label)
            if let note = root.note {
                Text(note).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer()
            Button("−", action: onRemove)
        }
    }
}

private struct SkipRow: View {
    let name: String
    let onRemove: () -> Void

    var body: some View {
        HStack {
            Text(name)
            Spacer()
            Button("−", action: onRemove)
        }
    }
}
