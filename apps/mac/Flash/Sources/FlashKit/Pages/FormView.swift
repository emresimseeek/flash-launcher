import AppKit
import FlashCore
import SwiftUI

/// Stitch borderless SwiftUI form view hosted in the launcher's list area via `NSHostingView`.
public struct PluginFormView: View {
    @Bindable private var model: PluginFormModel
    @Environment(\.colorScheme) private var colorScheme
    @FocusState private var focusedField: UInt32?
    private let onSubmit: () -> Void
    private let onSuggest: (UInt32, String) -> Void
    private let onPickFiles: (UInt32) -> Void
    private let onCancel: (() -> Void)?
    private let showSubmitBar: Bool

    public init(
        model: PluginFormModel,
        onSubmit: @escaping () -> Void,
        onSuggest: @escaping (UInt32, String) -> Void,
        onPickFiles: @escaping (UInt32) -> Void,
        onCancel: (() -> Void)? = nil,
        showSubmitBar: Bool = false
    ) {
        self.model = model
        self.onSubmit = onSubmit
        self.onSuggest = onSuggest
        self.onPickFiles = onPickFiles
        self.onCancel = onCancel
        self.showSubmitBar = showSubmitBar
    }

    private var isDark: Bool {
        FlashThemeStore.shared.theme.isDark(appearanceIsDark: colorScheme == .dark)
    }

    public var body: some View {
        rootContent.flashThemed()
    }

    /// The view itself; `body` adds the active theme (`FlashThemedRoot`).
    @ViewBuilder private var rootContent: some View {
        VStack(spacing: .zero) {
            ScrollView {
                VStack(alignment: .leading, spacing: StitchPagesMetrics.formFieldGap) {
                    if let formError = model.formError {
                        Text(formError)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.stitchDangerHover(dark: isDark))
                    }
                    ForEach(model.fields) { field in
                        fieldSection(field)
                    }
                }
                .padding(.horizontal, StitchPagesMetrics.formPad)
                .padding(.top, StitchPagesMetrics.formPad)
                .padding(.bottom, showSubmitBar ? StitchPagesMetrics.formPad : StitchPagesMetrics.formBottomClearance)
                .disabled(model.isSubmitting)
                .background {
                    Button(model.submitTitle) { onSubmit() }
                        .keyboardShortcut(.return, modifiers: .command)
                        .hidden()
                }
            }
            if showSubmitBar {
                Rectangle()
                    .fill(FlashStyle.stitchHairline(dark: isDark))
                    .frame(height: PageMetrics.dividerWidth)
                HStack(spacing: PageMetrics.spaceSmall) {
                    Spacer(minLength: .zero)
                    if let onCancel {
                        Button("Cancel") {
                            onCancel()
                        }
                        .buttonStyle(StitchSecondaryButtonStyle(isDark: isDark))
                        .accessibilityIdentifier("flash.form.cancel")
                    }
                    Button {
                        onSubmit()
                    } label: {
                        let shape = RoundedRectangle(
                            cornerRadius: StitchPagesMetrics.formInputRadius,
                            style: .continuous
                        )
                        Text(model.submitTitle)
                            .font(FlashTextStyle.onboardingCaptionMedium)
                            .foregroundStyle(FlashStyle.stitchPrimaryInk(dark: isDark))
                            .padding(.horizontal, StitchPagesMetrics.formSubmitPadH)
                            .padding(.vertical, StitchPagesMetrics.formSubmitPadV)
                            .background(shape.fill(FlashStyle.stitchPrimaryFill(dark: isDark)))
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .disabled(model.isSubmitting)
                    .accessibilityIdentifier("flash.form.submit")
                }
                .padding(.horizontal, StitchPagesMetrics.formPad)
                .padding(.vertical, PageMetrics.spaceSmall)
            }
        }
        .onExitCommand {
            onCancel?()
        }
        .onAppear {
            focusedField = editableFieldNumbers.first
        }
    }

    private var editableFieldNumbers: [UInt32] {
        model.fields
            .filter { $0.kind == .text || $0.kind == .number || $0.kind == .textArea || $0.kind == .password }
            .map(\.fieldNo)
    }

    private func advanceFocus(after fieldNo: UInt32) {
        let editable = editableFieldNumbers
        if let idx = editable.firstIndex(of: fieldNo), idx + 1 < editable.count {
            focusedField = editable[idx + 1]
        } else {
            onSubmit()
        }
    }

    @ViewBuilder
    private func fieldSection(_ field: PluginFormModel.FieldItem) -> some View {
        VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
            fieldControl(field)
            if !field.info.isEmpty {
                Text(field.info)
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            if let error = model.errors[field.fieldNo] {
                Text(error)
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.stitchDangerHover(dark: isDark))
            }
        }
    }

    @ViewBuilder
    private func fieldControl(_ field: PluginFormModel.FieldItem) -> some View {
        let boxShape = RoundedRectangle(cornerRadius: StitchPagesMetrics.formInputRadius, style: .continuous)
        switch field.kind {
        case .text, .number:
            VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
                Text(field.title)
                    .font(FlashTextStyle.onboardingLabel)
                    .foregroundStyle(FlashStyle.textSecondary)
                TextField(field.placeholder, text: textBinding(field.fieldNo))
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .focused($focusedField, equals: field.fieldNo)
                    .onSubmit { advanceFocus(after: field.fieldNo) }
            }
        case .password:
            VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
                Text(field.title)
                    .font(FlashTextStyle.onboardingLabel)
                    .foregroundStyle(FlashStyle.textSecondary)
                SecureField(field.placeholder, text: textBinding(field.fieldNo))
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .focused($focusedField, equals: field.fieldNo)
                    .onSubmit { advanceFocus(after: field.fieldNo) }
            }
        case .textArea:
            VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
                Text(field.title)
                    .font(FlashTextStyle.onboardingLabel)
                    .foregroundStyle(FlashStyle.textSecondary)
                TextEditor(text: textBinding(field.fieldNo))
                    .font(FlashTextStyle.onboardingBody)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .scrollContentBackground(.hidden)
                    .focused($focusedField, equals: field.fieldNo)
                    .padding(StitchPagesMetrics.formTextEditorPad)
                    .frame(height: PageMetrics.formTextAreaHeight)
                    .background(boxShape.fill(FlashStyle.stitchCardFill(dark: isDark)))
                    .overlay(
                        boxShape.strokeBorder(
                            FlashStyle.stitchBorder(dark: isDark),
                            lineWidth: PageMetrics.dividerWidth
                        )
                    )
            }
        case .toggle:
            Toggle(field.placeholder.isEmpty ? field.title : field.placeholder, isOn: boolBinding(field.fieldNo))
                .toggleStyle(StitchToggleStyle(isDark: isDark))
        case .choice:
            VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
                Text(field.title)
                    .font(FlashTextStyle.onboardingLabel)
                    .foregroundStyle(FlashStyle.textSecondary)
                Menu {
                    ForEach(field.options, id: \.value) { opt in
                        Button(opt.title) {
                            model.textValues[field.fieldNo] = opt.value
                            model.isDirty = true
                        }
                    }
                } label: {
                    let current = model.textValues[field.fieldNo] ?? ""
                    let selectedTitle =
                        field.options.first(where: { $0.value == current })?.title ?? field.options.first?.title ?? ""
                    StitchMenuPillLabel(title: selectedTitle, isDark: isDark)
                }
                .menuStyle(.borderlessButton)
            }
        case .tags:
            VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
                Text(field.title)
                    .font(FlashTextStyle.onboardingLabel)
                    .foregroundStyle(FlashStyle.textSecondary)
                Menu {
                    ForEach(field.options, id: \.value) { opt in
                        Button {
                            toggleTag(field.fieldNo, value: opt.value)
                        } label: {
                            let picked = model.tagValues[field.fieldNo]?.contains(opt.value) == true
                            Text(picked ? "\u{2713} \(opt.title)" : opt.title)
                        }
                    }
                } label: {
                    StitchMenuPillLabel(title: tagsLabel(field), isDark: isDark)
                }
                .menuStyle(.borderlessButton)
            }
        case .date:
            HStack {
                Text(field.title)
                    .font(FlashTextStyle.onboardingLabel)
                    .foregroundStyle(FlashStyle.textSecondary)
                Spacer(minLength: PageMetrics.spaceSmall)
                DatePicker(
                    field.title,
                    selection: dateBinding(field.fieldNo),
                    displayedComponents: field.withTime ? [.date, .hourAndMinute] : [.date]
                )
                .labelsHidden()
            }
        case .recipients:
            VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
                Text(field.title)
                    .font(FlashTextStyle.onboardingLabel)
                    .foregroundStyle(FlashStyle.textSecondary)
                RecipientsTokenField(
                    tokens: recipientsBinding(field.fieldNo),
                    onEditingChanged: { text in
                        if field.supportsSuggest {
                            onSuggest(field.fieldNo, text)
                        }
                    }
                )
                .frame(minHeight: PageMetrics.formTokenHeight)
                .padding(PageMetrics.spaceExtraSmall)
                .background(boxShape.fill(FlashStyle.stitchCardFill(dark: isDark)))
                .overlay(
                    boxShape.strokeBorder(
                        FlashStyle.stitchBorder(dark: isDark),
                        lineWidth: PageMetrics.dividerWidth
                    )
                )
                if let items = model.suggestions[field.fieldNo], !items.isEmpty {
                    ForEach(Array(items.prefix(PageMetrics.formSuggestionRows).enumerated()), id: \.offset) { _, item in
                        Button(item.title) {
                            var list = model.recipientValues[field.fieldNo] ?? []
                            list.append(item.value)
                            model.recipientValues[field.fieldNo] = list
                            model.suggestions[field.fieldNo] = []
                            model.isDirty = true
                        }
                        .buttonStyle(StitchSecondaryButtonStyle(isDark: isDark))
                    }
                }
            }
        case .attachments, .filePicker:
            VStack(alignment: .leading, spacing: StitchPagesMetrics.formLabelGap) {
                HStack {
                    Text(field.title)
                        .font(FlashTextStyle.onboardingLabel)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Spacer()
                    let buttonLabel =
                        field.kind == .filePicker
                        ? (field.canChooseDirectories && !field.canChooseFiles ? "Choose Folder…" : "Choose File…")
                        : "+ Attach File"
                    Button(buttonLabel) {
                        onPickFiles(field.fieldNo)
                    }
                    .buttonStyle(StitchSecondaryButtonStyle(isDark: isDark))
                }
                ForEach(model.attachmentPaths[field.fieldNo] ?? [], id: \.self) { path in
                    HStack {
                        Text(URL(fileURLWithPath: path).lastPathComponent)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textPrimary)
                        Spacer()
                        Button("Remove") {
                            model.attachmentPaths[field.fieldNo]?.removeAll { $0 == path }
                            model.isDirty = true
                        }
                        .buttonStyle(StitchPlainButtonStyle())
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.stitchDangerHover(dark: isDark))
                    }
                    .padding(.horizontal, StitchPagesMetrics.formTextEditorPad)
                    .padding(.vertical, StitchPagesMetrics.formLabelGap)
                    .background(boxShape.fill(FlashStyle.stitchCardFill(dark: isDark)))
                    .overlay(
                        boxShape.strokeBorder(
                            FlashStyle.stitchHairline(dark: isDark),
                            lineWidth: PageMetrics.dividerWidth
                        )
                    )
                }
            }
        case .description:
            Text(field.title)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
        }
    }

    private func textBinding(_ fieldNo: UInt32) -> Binding<String> {
        Binding(
            get: { model.textValues[fieldNo] ?? "" },
            set: {
                model.textValues[fieldNo] = $0
                model.isDirty = true
            }
        )
    }

    private func boolBinding(_ fieldNo: UInt32) -> Binding<Bool> {
        Binding(
            get: { model.boolValues[fieldNo] ?? false },
            set: {
                model.boolValues[fieldNo] = $0
                model.isDirty = true
            }
        )
    }

    private func dateBinding(_ fieldNo: UInt32) -> Binding<Date> {
        Binding(
            get: { model.dateValues[fieldNo] ?? Date() },
            set: {
                model.dateValues[fieldNo] = $0
                model.dateEnabled[fieldNo] = true
                model.isDirty = true
            }
        )
    }

    private func recipientsBinding(_ fieldNo: UInt32) -> Binding<[String]> {
        Binding(
            get: { model.recipientValues[fieldNo] ?? [] },
            set: {
                model.recipientValues[fieldNo] = $0
                model.isDirty = true
            }
        )
    }

    private func tagsLabel(_ field: PluginFormModel.FieldItem) -> String {
        let picked = model.tagValues[field.fieldNo] ?? []
        let titles = field.options.filter { picked.contains($0.value) }.map(\.title)
        return titles.isEmpty ? field.title : "\(field.title): \(titles.joined(separator: ", "))"
    }

    private func toggleTag(_ fieldNo: UInt32, value: String) {
        var set = model.tagValues[fieldNo] ?? []
        if set.contains(value) {
            set.remove(value)
        } else {
            set.insert(value)
        }
        model.tagValues[fieldNo] = set
        model.isDirty = true
    }
}

/// AppKit `NSTokenField` wrapped for SwiftUI, tokenizing on comma, semicolon, and Return.
public struct RecipientsTokenField: NSViewRepresentable {
    @Binding public var tokens: [String]
    public var onEditingChanged: (String) -> Void

    public init(tokens: Binding<[String]>, onEditingChanged: @escaping (String) -> Void) {
        self._tokens = tokens
        self.onEditingChanged = onEditingChanged
    }

    public func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    public func makeNSView(context: Context) -> NSTokenField {
        let field = NSTokenField()
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.delegate = context.coordinator
        field.tokenizingCharacterSet = CharacterSet(charactersIn: ",;\n")
        field.objectValue = tokens
        return field
    }

    public func updateNSView(_ nsView: NSTokenField, context: Context) {
        let current = (nsView.objectValue as? [String]) ?? []
        if current != tokens {
            nsView.objectValue = tokens
        }
    }

    public final class Coordinator: NSObject, NSTokenFieldDelegate {
        private let parent: RecipientsTokenField
        init(_ parent: RecipientsTokenField) { self.parent = parent }

        public func controlTextDidChange(_ obj: Notification) {
            guard let field = obj.object as? NSTokenField else { return }
            let raw = field.stringValue
            let lastPart = raw.split(whereSeparator: { $0 == "," || $0 == ";" }).last.map(String.init) ?? ""
            parent.onEditingChanged(lastPart.trimmingCharacters(in: .whitespaces))
        }

        public func controlTextDidEndEditing(_ obj: Notification) {
            guard let field = obj.object as? NSTokenField else { return }
            parent.tokens = (field.objectValue as? [String]) ?? []
        }
    }
}
