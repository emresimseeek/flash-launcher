import FlashCore
import SwiftUI

/// Modal sheet inside the Calendar window hosting a core-owned `native.calendar` form
/// (`Create Event`, `Edit Event`, `Edit This Event`, `Edit All Events`).
struct CalendarFormSheet: View {
    let formModel: PluginFormModel
    let onSubmit: () -> Void
    let onSuggest: (UInt32, String) -> Void
    let onCancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text(formModel.title.isEmpty ? "Event" : formModel.title)
                .font(FlashTextStyle.sheetTitle)
                .foregroundStyle(FlashStyle.textPrimary)

            PluginFormView(
                model: formModel,
                onSubmit: onSubmit,
                onSuggest: onSuggest,
                onPickFiles: { _ in }
            )

            HStack {
                Spacer(minLength: 0)
                Button("Cancel") {
                    onCancel()
                }
                .keyboardShortcut(.cancelAction)
                .accessibilityIdentifier("flash.calendar.form.cancel")

                Button(formModel.submitTitle) {
                    onSubmit()
                }
                .disabled(formModel.isSubmitting)
                .keyboardShortcut(.return, modifiers: .command)
                .buttonStyle(StitchPrimaryButtonStyle())
                .accessibilityIdentifier("flash.calendar.form.submit")
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(width: SettingsMetrics.sheetWidth)
        .frame(
            minHeight: SettingsMetrics.onboardingHeight,
            idealHeight: SettingsMetrics.height,
            maxHeight: SettingsMetrics.height
        )
    }
}
