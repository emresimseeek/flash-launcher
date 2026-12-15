import SwiftUI

/// The AI Commands picker inside Quick AI: search, an optional argument, then run.
struct AiCommandsView: View {
    @Bindable var model: QuickAiModel
    var focus: FocusState<QuickAiView.Field?>.Binding

    var body: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            HStack(spacing: AiMetrics.spaceSmall) {
                Image(systemName: "magnifyingglass").foregroundStyle(FlashStyle.textTertiary)
                TextField("Search AI Commands", text: $model.commandQuery)
                    .textFieldStyle(.plain)
                    .font(FlashTextStyle.body)
                    .focused(focus, equals: .commandSearch)
                    .onSubmit { submit() }
                    .onKeyPress(.downArrow) {
                        model.moveCommandSelection(1)
                        return .handled
                    }
                    .onKeyPress(.upArrow) {
                        model.moveCommandSelection(-1)
                        return .handled
                    }
                    .accessibilityIdentifier("flash.ai.commands.search")
            }
            .padding(.horizontal, AiMetrics.spaceSmall)
            .frame(height: AiMetrics.searchFieldHeight)
            .background(
                RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous).fill(FlashStyle.fillField))
            ScrollView {
                VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                    ForEach(model.filteredCommands) { command in
                        row(command)
                    }
                    if model.filteredCommands.isEmpty {
                        Text("No AI Command matches").font(FlashTextStyle.note).foregroundStyle(FlashStyle.textTertiary)
                    }
                }
            }
            if model.selectedCommand?.takesArgument == true {
                TextField("Argument, e.g. a language", text: $model.commandArgument)
                    .textFieldStyle(StitchInputFieldStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                    .focused(focus, equals: .commandArgument)
                    .onSubmit { model.runSelectedCommand() }
                    .accessibilityIdentifier("flash.ai.commands.argument")
            }
        }
        .padding(AiMetrics.spaceMedium)
        .accessibilityIdentifier("flash.ai.commands")
    }

    private func submit() {
        if model.selectedCommand?.takesArgument == true, model.commandArgument.isEmpty {
            focus.wrappedValue = .commandArgument
            return
        }
        model.runSelectedCommand()
    }

    private func row(_ command: AiCommand) -> some View {
        let selected = model.selectedCommand?.id == command.id
        return Button {
            model.selectedCommandID = command.id
            submit()
        } label: {
            HStack(spacing: AiMetrics.spaceSmall) {
                Image(systemName: CommandSymbols.byIconKey[command.icon] ?? "wand.and.sparkles")
                    .foregroundStyle(FlashStyle.accentText)
                VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                    Text(command.title).font(FlashTextStyle.body)
                    Text(command.isBuiltin ? "Built-in" : "Custom")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                Spacer(minLength: 0)
                if command.takesArgument {
                    Text("Takes input")
                        .font(AiMetrics.microPillFont)
                        .foregroundStyle(FlashStyle.accentText)
                        .padding(.horizontal, AiMetrics.microPillPadH)
                        .padding(.vertical, AiMetrics.microPillPadV)
                        .background(
                            Capsule().fill(AiMetrics.accentBadgeFill(dark: FlashThemeStore.shared.isDarkTheme))
                        )
                }
            }
            .padding(AiMetrics.spaceSmall)
            .background(
                RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
                    .fill(selected ? FlashStyle.fillSelected : FlashStyle.clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.ai.commands.row.\(command.id)")
    }
}
