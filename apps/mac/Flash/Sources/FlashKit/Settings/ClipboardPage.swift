import FlashCore
import SwiftUI

/// The Clipboard page: whether history records, Clear, and the apps whose copies are never kept.
struct ClipboardPage: View {
    @Bindable var model: ClipboardSettingsModel

    var body: some View {
        SettingsPageLayout(title: "Clipboard") {
            StitchSectionCard("History") {
                HistoryStatusRow(model: model)
                HStack {
                    Text("Clear clipboard history")
                    Spacer()
                    Button("Clear…") { model.isAskingToClear = true }.accessibilityIdentifier("flash.clipboard.clear")
                }
                Text(ClipboardSettingsModel.clearPinnedNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                if let cleared = model.clearedText {
                    Text(cleared).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
            }
            StitchSectionCard("Never record copies from") {
                ForEach(model.ignored) { app in
                    IgnoredAppRow(app: app, onRemove: { model.remove(app.bundleID) })
                }
                Button("+") { model.addFromPicker() }.accessibilityIdentifier("flash.clipboard.ignored.add")
                ControlNote(error: model.error, warning: nil)
                Text(ClipboardSettingsModel.markerNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .accessibilityIdentifier("flash.clipboard.ignored")
            StitchSectionCard("Selected Text") {
                Toggle(
                    "Copy the selection when an app does not share it",
                    isOn: Binding(
                        get: { model.copyFallback },
                        set: { model.setCopyFallback($0) }
                    )
                )
                .accessibilityIdentifier("flash.clipboard.copyFallback")
                Text(ClipboardSettingsModel.copyFallbackNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            StitchSectionCard("Text in Images") {
                Toggle(
                    "Read text in copied images and screenshots",
                    isOn: Binding(
                        get: { model.textInImages },
                        set: { model.setTextInImages($0) }
                    )
                )
                .accessibilityIdentifier("flash.clipboard.textInImages")
                Text(ClipboardSettingsModel.textInImagesNote).font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .confirmationDialog(ClipboardSettingsModel.clearQuestion, isPresented: $model.isAskingToClear) {
            Button("Delete All", role: .destructive) { model.confirmClear() }
            Button("Cancel", role: .cancel) {}
        }
    }
}

private struct HistoryStatusRow: View {
    let model: ClipboardSettingsModel

    var body: some View {
        VStack(alignment: .leading) {
            HStack {
                Text("Clipboard history")
                Spacer()
                Text(model.statusText).foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.clipboard.status")
            }
            if model.offersPane {
                HStack {
                    Button("Open System Settings…") { model.onOpenPasteboardPane?() }
                    Text("then quit and reopen Flash").font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
        }
    }
}

private struct IgnoredAppRow: View {
    let app: IgnoredApp
    let onRemove: () -> Void

    var body: some View {
        HStack {
            Text(app.name ?? app.bundleID)
            if app.name != nil {
                Text(app.bundleID).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
            Spacer()
            Button("−", action: onRemove)
        }
    }
}
