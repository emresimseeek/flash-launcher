import AppKit
import Foundation

/// Clean, native, zero-slop onboarding surface for OAuth / token plugins (e.g. Notion):
/// transparent over Flash's smoked glass, 1-click browser OAuth (`↵`), plus an inline
/// unified token capsule (`Tab`) right inside the launcher.
@MainActor
public final class PluginConnectSurfaceView: NSView {
    public var onSignIn: (@MainActor () -> Void)?
    public var onSaveToken: (@MainActor (String) -> Void)?
    public var onOpenPortal: (@MainActor () -> Void)?
    public var onOpenSettings: (@MainActor () -> Void)?
    public var onRequestFocusSearchField: (@MainActor () -> Void)?

    private let iconBox = NSView()
    private let monogramLabel = NSTextField(labelWithString: "N")
    private let titleLabel = NSTextField(labelWithString: "Connect Notion")
    private let subtitleLabel = NSTextField(
        wrappingLabelWithString: "Search pages, preview blocks, and quick-capture.")
    private let signInButton = NSButton()
    private let statusLabel = NSTextField(wrappingLabelWithString: "")
    private let tokenContainer = NSView()
    public let tokenField = NSSecureTextField()
    private let saveTokenButton = NSButton()
    private let portalButton = NSButton()
    private let linkSepLabel = NSTextField(labelWithString: "·")
    private let settingsLinkButton = NSButton()

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        setAccessibilityIdentifier("flash.plugin.connect")

        iconBox.wantsLayer = true
        iconBox.layer?.cornerRadius = SurfaceCraftMetrics.connectIconBoxRadius
        iconBox.layer?.borderWidth = PanelMetrics.dividerWidth
        iconBox.translatesAutoresizingMaskIntoConstraints = false

        monogramLabel.font = SurfaceCraftMetrics.connectMonogramFont
        monogramLabel.textColor = FlashColor.textPrimary
        monogramLabel.alignment = .center
        monogramLabel.translatesAutoresizingMaskIntoConstraints = false
        iconBox.addSubview(monogramLabel)

        titleLabel.font = SurfaceCraftMetrics.connectTitleFont
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.alignment = .center
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        subtitleLabel.font = SurfaceCraftMetrics.connectSubtitleFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.alignment = .center
        subtitleLabel.translatesAutoresizingMaskIntoConstraints = false

        let headerStack = NSStackView(views: [titleLabel, subtitleLabel])
        headerStack.orientation = .vertical
        headerStack.alignment = .centerX
        headerStack.spacing = SurfaceCraftMetrics.connectHeaderGap
        headerStack.translatesAutoresizingMaskIntoConstraints = false

        signInButton.title = "Sign in with Notion  ↵"
        signInButton.isBordered = false
        signInButton.wantsLayer = true
        signInButton.layer?.cornerRadius = SurfaceCraftMetrics.connectButtonRadius
        signInButton.refusesFirstResponder = true
        signInButton.target = self
        signInButton.action = #selector(signInClicked)
        signInButton.setAccessibilityIdentifier("flash.connect.signIn")
        signInButton.translatesAutoresizingMaskIntoConstraints = false

        statusLabel.font = SurfaceCraftMetrics.connectCaptionFont
        statusLabel.textColor = FlashColor.statusWarning
        statusLabel.alignment = .center
        statusLabel.isHidden = true
        statusLabel.translatesAutoresizingMaskIntoConstraints = false

        tokenContainer.wantsLayer = true
        tokenContainer.layer?.cornerRadius = SurfaceCraftMetrics.connectFieldRadius
        tokenContainer.layer?.borderWidth = PanelMetrics.dividerWidth
        tokenContainer.translatesAutoresizingMaskIntoConstraints = false

        tokenField.isBordered = false
        tokenField.isBezeled = false
        tokenField.drawsBackground = false
        tokenField.focusRingType = .none
        tokenField.font = SurfaceCraftMetrics.pdfToolbarFont
        tokenField.textColor = FlashColor.textPrimary
        tokenField.placeholderString = "Or paste ntn_… token  (Tab)"
        tokenField.delegate = self
        tokenField.setAccessibilityIdentifier("flash.connect.tokenField")
        tokenField.translatesAutoresizingMaskIntoConstraints = false
        tokenContainer.addSubview(tokenField)

        saveTokenButton.title = "Save"
        saveTokenButton.isBordered = false
        saveTokenButton.wantsLayer = true
        saveTokenButton.layer?.cornerRadius = SurfaceCraftMetrics.connectInlineBtnRadius
        saveTokenButton.layer?.borderWidth = PanelMetrics.dividerWidth
        saveTokenButton.font = SurfaceCraftMetrics.connectInlineBtnFont
        saveTokenButton.contentTintColor = FlashColor.textPrimary
        saveTokenButton.refusesFirstResponder = true
        saveTokenButton.target = self
        saveTokenButton.action = #selector(saveTokenClicked)
        saveTokenButton.setAccessibilityIdentifier("flash.connect.saveToken")
        saveTokenButton.translatesAutoresizingMaskIntoConstraints = false
        tokenContainer.addSubview(saveTokenButton)

        portalButton.title = "Get token ↗"
        portalButton.isBordered = false
        portalButton.font = SurfaceCraftMetrics.connectCaptionFont
        portalButton.contentTintColor = FlashColor.textSecondary
        portalButton.refusesFirstResponder = true
        portalButton.target = self
        portalButton.action = #selector(portalClicked)
        portalButton.translatesAutoresizingMaskIntoConstraints = false

        linkSepLabel.font = SurfaceCraftMetrics.connectCaptionFont
        linkSepLabel.textColor = FlashColor.textTertiary
        linkSepLabel.translatesAutoresizingMaskIntoConstraints = false

        settingsLinkButton.title = "Notion Settings"
        settingsLinkButton.isBordered = false
        settingsLinkButton.font = SurfaceCraftMetrics.connectCaptionFont
        settingsLinkButton.contentTintColor = FlashColor.textSecondary
        settingsLinkButton.refusesFirstResponder = true
        settingsLinkButton.target = self
        settingsLinkButton.action = #selector(settingsClicked)
        settingsLinkButton.translatesAutoresizingMaskIntoConstraints = false

        let linksRow = NSStackView(views: [portalButton, linkSepLabel, settingsLinkButton])
        linksRow.orientation = .horizontal
        linksRow.alignment = .centerY
        linksRow.spacing = SurfaceCraftMetrics.connectLinksGap
        linksRow.translatesAutoresizingMaskIntoConstraints = false

        let centerStack = NSStackView(views: [
            iconBox,
            headerStack,
            signInButton,
            statusLabel,
            tokenContainer,
            linksRow,
        ])
        centerStack.orientation = .vertical
        centerStack.alignment = .centerX
        centerStack.spacing = SurfaceCraftMetrics.connectStackGap
        centerStack.setCustomSpacing(SurfaceCraftMetrics.connectSectionGap, after: headerStack)
        centerStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(centerStack)

        NSLayoutConstraint.activate([
            iconBox.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.connectIconBoxSize),
            iconBox.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.connectIconBoxSize),
            monogramLabel.centerXAnchor.constraint(equalTo: iconBox.centerXAnchor),
            monogramLabel.centerYAnchor.constraint(equalTo: iconBox.centerYAnchor),

            centerStack.centerXAnchor.constraint(equalTo: centerXAnchor),
            centerStack.centerYAnchor.constraint(equalTo: centerYAnchor),
            centerStack.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.connectMaxWidth),

            headerStack.widthAnchor.constraint(equalTo: centerStack.widthAnchor),
            subtitleLabel.widthAnchor.constraint(equalTo: centerStack.widthAnchor),
            signInButton.widthAnchor.constraint(equalTo: centerStack.widthAnchor),
            signInButton.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.connectButtonHeight),
            statusLabel.widthAnchor.constraint(equalTo: centerStack.widthAnchor),

            tokenContainer.widthAnchor.constraint(equalTo: centerStack.widthAnchor),
            tokenContainer.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.connectFieldHeight),

            saveTokenButton.trailingAnchor.constraint(
                equalTo: tokenContainer.trailingAnchor, constant: -SurfaceCraftMetrics.connectInlineBtnInset),
            saveTokenButton.centerYAnchor.constraint(equalTo: tokenContainer.centerYAnchor),
            saveTokenButton.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.connectInlineBtnWidth),
            saveTokenButton.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.connectInlineBtnHeight),

            tokenField.leadingAnchor.constraint(
                equalTo: tokenContainer.leadingAnchor, constant: SurfaceCraftMetrics.connectFieldPadH),
            tokenField.trailingAnchor.constraint(
                equalTo: saveTokenButton.leadingAnchor, constant: -SurfaceCraftMetrics.connectFieldPadH),
            tokenField.centerYAnchor.constraint(equalTo: tokenContainer.centerYAnchor),
        ])

        applyPalette()
    }

    public func configure(pluginName: String, statusNote: String? = nil) {
        let initial = pluginName.trimmingCharacters(in: .whitespacesAndNewlines).first.map { String($0).uppercased() }
        monogramLabel.stringValue = initial ?? "N"
        titleLabel.stringValue = "Connect \(pluginName)"
        signInButton.title = "Sign in with \(pluginName)  ↵"
        if let note = statusNote, !note.isEmpty {
            statusLabel.stringValue = note
            statusLabel.isHidden = false
        } else {
            statusLabel.isHidden = true
        }
        applyPalette()
    }

    public func showStatus(_ note: String?) {
        let trimmed = note?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        statusLabel.stringValue = trimmed
        statusLabel.isHidden = trimmed.isEmpty
    }

    public func focusTokenField() {
        window?.makeFirstResponder(tokenField)
    }

    private func applyPalette() {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = FlashColor.clearCGColor
        let border = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        let tileBg = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
        let activeBg = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: true).cgColor

        iconBox.layer?.backgroundColor = tileBg
        iconBox.layer?.borderColor = border
        tokenContainer.layer?.backgroundColor = tileBg
        tokenContainer.layer?.borderColor = border
        saveTokenButton.layer?.backgroundColor = activeBg
        saveTokenButton.layer?.borderColor = border

        let primaryFill = SurfaceCraftMetrics.mediaPlayFill(dark: dark).cgColor
        let primaryInk = SurfaceCraftMetrics.pdfPrimaryBtnText(dark: dark)
        signInButton.layer?.backgroundColor = primaryFill
        signInButton.attributedTitle = NSAttributedString(
            string: signInButton.title,
            attributes: [.font: SurfaceCraftMetrics.connectButtonFont, .foregroundColor: primaryInk]
        )
    }

    @objc private func signInClicked() { onSignIn?() }
    @objc private func portalClicked() { onOpenPortal?() }
    @objc private func settingsClicked() { onOpenSettings?() }

    @objc private func saveTokenClicked() {
        let token = tokenField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !token.isEmpty else {
            showStatus("Paste your Notion integration token first.")
            focusTokenField()
            return
        }
        tokenField.stringValue = ""
        onSaveToken?(token)
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyPalette()
    }
}

extension PluginConnectSurfaceView: NSTextFieldDelegate {
    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard control === tokenField else { return false }
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)):
            saveTokenClicked()
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            onRequestFocusSearchField?()
            return true
        default:
            return false
        }
    }
}
