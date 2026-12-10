import AppKit

/// Refined split Calculator & Currency Converter hero card (`Input → Result`) rendered above
/// rows when an instant calculation or currency conversion is active.
@MainActor
public final class CalcHeroView: NSView {
    private let card = NSView()
    private let glowLayer = CAGradientLayer()

    private let leftCategoryLabel = NSTextField(labelWithString: "EXPRESSION")
    private let leftValue = NSTextField(labelWithString: "")
    private let leftNoteLabel = NSTextField(labelWithString: "")

    private let arrowCircle = NSView()
    private let arrowLabel = NSTextField(labelWithString: "\u{2192}")

    private let rightDot = NSView()
    private let rightCategoryLabel = NSTextField(labelWithString: "RESULT")
    private let rightValue = NSTextField(labelWithString: "")
    private let rightHintLabel = NSTextField(labelWithString: "\u{21B5} Copy  \u{00B7}  \u{2318}\u{21B5} Paste")

    private var showsLiveDot = false

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setAccessibilityIdentifier("flash.calc.hero")
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        card.wantsLayer = true
        card.layer?.cornerRadius = StitchLookupCalcMetrics.cardRadius
        card.layer?.borderWidth = PanelMetrics.dividerWidth
        card.layer?.masksToBounds = true

        glowLayer.type = .radial
        glowLayer.startPoint = CGPoint(
            x: StitchLookupCalcMetrics.sapphireGlowStartX,
            y: StitchLookupCalcMetrics.sapphireGlowStartY
        )
        glowLayer.endPoint = CGPoint(
            x: StitchLookupCalcMetrics.sapphireGlowEndX,
            y: StitchLookupCalcMetrics.sapphireGlowEndY
        )
        card.layer?.addSublayer(glowLayer)

        leftCategoryLabel.font = FlashFont.stitchCalcMicroLabel
        leftCategoryLabel.textColor = FlashColor.textTertiary
        leftCategoryLabel.alignment = .center
        leftCategoryLabel.lineBreakMode = .byTruncatingTail

        leftValue.font = FlashFont.stitchCalcExprBig
        leftValue.textColor = FlashColor.textSecondary
        leftValue.alignment = .center
        leftValue.lineBreakMode = .byTruncatingTail

        leftNoteLabel.font = FlashFont.stitchCalcNote
        leftNoteLabel.textColor = FlashColor.textTertiary
        leftNoteLabel.alignment = .center
        leftNoteLabel.lineBreakMode = .byTruncatingTail

        arrowCircle.wantsLayer = true
        arrowCircle.layer?.cornerRadius = StitchLookupCalcMetrics.calcArrowRadius
        arrowCircle.layer?.borderWidth = PanelMetrics.dividerWidth
        arrowLabel.font = FlashFont.stitchButtonMedium
        arrowLabel.textColor = FlashColor.textTertiary
        arrowLabel.alignment = .center
        arrowCircle.addSubview(arrowLabel)

        rightDot.wantsLayer = true
        rightDot.layer?.cornerRadius = StitchLookupCalcMetrics.calcDotSize / StitchMonitorMetrics.halfDivisor
        rightDot.isHidden = true

        rightCategoryLabel.font = FlashFont.stitchCalcMicroLabel
        rightCategoryLabel.textColor = FlashColor.textTertiary
        rightCategoryLabel.alignment = .center
        rightCategoryLabel.lineBreakMode = .byTruncatingTail

        rightValue.font = FlashFont.stitchCalcHeroBig
        rightValue.textColor = FlashColor.textPrimary
        rightValue.alignment = .center
        rightValue.lineBreakMode = .byTruncatingTail
        rightValue.setAccessibilityIdentifier("flash.calc.hero.answer")

        rightHintLabel.font = FlashFont.stitchCalcNote
        rightHintLabel.textColor = FlashColor.textTertiary
        rightHintLabel.alignment = .center
        rightHintLabel.lineBreakMode = .byTruncatingTail

        for sub in [
            leftCategoryLabel, leftValue, leftNoteLabel,
            arrowCircle,
            rightDot, rightCategoryLabel, rightValue, rightHintLabel,
        ] {
            card.addSubview(sub)
        }
        addSubview(card)
        refreshTheme()
    }

    /// Splits a combined expression/note subtitle (e.g. `"100 usd to try · ECB reference rate via EUR"`)
    /// into a clean input expression and an optional secondary rate/source note.
    public static func splitExpressionAndNote(_ raw: String) -> (expression: String, note: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        for separator in [" \u{00B7} ", " \u{2022} "] {
            if let range = trimmed.range(of: separator) {
                let expr = String(trimmed[..<range.lowerBound]).trimmingCharacters(in: .whitespacesAndNewlines)
                let note = String(trimmed[range.upperBound...]).trimmingCharacters(in: .whitespacesAndNewlines)
                if !expr.isEmpty {
                    return (expr, note)
                }
            }
        }
        return (trimmed, "")
    }

    public func update(expression: String, answer: String, tag: String = "Calculator") {
        let parsed = Self.splitExpressionAndNote(expression)
        let displayExpr = parsed.expression.isEmpty ? answer : parsed.expression
        let lowerExpr = displayExpr.lowercased()
        let isConversion =
            !parsed.note.isEmpty
            || lowerExpr.contains(" to ")
            || lowerExpr.contains(" in ")
            || lowerExpr.contains(" as ")

        leftCategoryLabel.stringValue = isConversion ? "CONVERSION" : "EXPRESSION"
        leftValue.stringValue = displayExpr
        leftValue.font =
            displayExpr.count > StitchLookupCalcMetrics.calcExprCompactThreshold
            ? FlashFont.stitchCalcExprCompact
            : FlashFont.stitchCalcExprBig
        leftNoteLabel.stringValue = parsed.note
        leftNoteLabel.isHidden = parsed.note.isEmpty

        rightValue.stringValue = answer
        rightValue.font =
            answer.count > StitchLookupCalcMetrics.calcCompactThreshold
            ? FlashFont.stitchCalcHeroMedium
            : FlashFont.stitchCalcHeroBig

        let trimmedTag = tag.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasSpecificTag = !trimmedTag.isEmpty && trimmedTag.lowercased() != "calculator"
        showsLiveDot = hasSpecificTag && isConversion
        rightDot.isHidden = !showsLiveDot
        rightCategoryLabel.stringValue = hasSpecificTag ? trimmedTag.uppercased() : "RESULT"
        refreshTheme()
        needsLayout = true
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refreshTheme()
    }

    private func refreshTheme() {
        card.layer?.backgroundColor = FlashColor.stitchCardFill(for: self)
        card.layer?.borderColor = FlashColor.stitchHeroBorder(for: self)
        glowLayer.colors = FlashColor.stitchHeroSapphireColors(for: self)
        arrowCircle.layer?.backgroundColor = FlashColor.stitchPillCGColor(for: self)
        arrowCircle.layer?.borderColor = FlashColor.stitchCardBorder(for: self)
        let granted = FlashColor.stitchGrantedNSColor(for: self)
        rightDot.layer?.backgroundColor = granted.cgColor
        rightCategoryLabel.textColor = showsLiveDot ? granted : FlashColor.textTertiary
    }

    public override func layout() {
        super.layout()
        let side = PanelMetrics.listSidePadding
        let bottomGap = StitchLookupCalcMetrics.calcHeroBottomGap
        card.frame = NSRect(
            x: side,
            y: bottomGap,
            width: max(.zero, bounds.width - side * StitchMonitorMetrics.halfDivisor),
            height: max(.zero, bounds.height - bottomGap)
        )
        glowLayer.frame = card.bounds

        let pad = StitchLookupCalcMetrics.cardPad
        let gap = StitchLookupCalcMetrics.cardGap
        let arrowSize = StitchLookupCalcMetrics.calcArrowSize
        let innerW = max(.zero, card.bounds.width - pad * StitchMonitorMetrics.halfDivisor)
        let colW = max(
            .zero, (innerW - arrowSize - gap * StitchMonitorMetrics.halfDivisor) / StitchMonitorMetrics.halfDivisor)
        let midY = card.bounds.height / StitchMonitorMetrics.halfDivisor

        arrowCircle.frame = NSRect(
            x: pad + colW + gap,
            y: midY - arrowSize / StitchMonitorMetrics.halfDivisor,
            width: arrowSize,
            height: arrowSize
        )
        let arrowTextH = arrowLabel.fittingSize.height
        arrowLabel.frame = NSRect(
            x: .zero,
            y: (arrowSize - arrowTextH) / StitchMonitorMetrics.halfDivisor,
            width: arrowSize,
            height: arrowTextH
        )

        layoutColumn(
            x: pad,
            width: colW,
            cardHeight: card.bounds.height,
            topDot: nil,
            topLabel: leftCategoryLabel,
            valueLabel: leftValue,
            bottomLabel: leftNoteLabel
        )
        layoutColumn(
            x: pad + colW + gap + arrowSize + gap,
            width: colW,
            cardHeight: card.bounds.height,
            topDot: showsLiveDot ? rightDot : nil,
            topLabel: rightCategoryLabel,
            valueLabel: rightValue,
            bottomLabel: rightHintLabel
        )
    }

    private func layoutColumn(
        x: CGFloat,
        width: CGFloat,
        cardHeight: CGFloat,
        topDot: NSView?,
        topLabel: NSTextField,
        valueLabel: NSTextField,
        bottomLabel: NSTextField
    ) {
        let rowGap = StitchLookupCalcMetrics.calcRowGap
        let topH = topLabel.fittingSize.height
        let valH = valueLabel.fittingSize.height
        let hasBottom = !bottomLabel.isHidden && !bottomLabel.stringValue.isEmpty
        let botH = hasBottom ? bottomLabel.fittingSize.height : .zero
        let totalH = topH + rowGap + valH + (hasBottom ? rowGap + botH : .zero)
        let baseY = (cardHeight - totalH) / StitchMonitorMetrics.halfDivisor

        if hasBottom {
            bottomLabel.frame = NSRect(x: x, y: baseY, width: width, height: botH)
        } else {
            bottomLabel.frame = .zero
        }

        let valY = hasBottom ? baseY + botH + rowGap : baseY
        valueLabel.frame = NSRect(x: x, y: valY, width: width, height: valH)

        let topY = valY + valH + rowGap
        if let dot = topDot {
            let dotSize = StitchLookupCalcMetrics.calcDotSize
            let dotGap = StitchLookupCalcMetrics.calcDotGap
            let labelW = min(max(.zero, width - dotSize - dotGap), topLabel.fittingSize.width)
            let groupW = dotSize + dotGap + labelW
            let startX = x + (width - groupW) / StitchMonitorMetrics.halfDivisor
            dot.frame = NSRect(
                x: startX,
                y: topY + (topH - dotSize) / StitchMonitorMetrics.halfDivisor,
                width: dotSize,
                height: dotSize
            )
            topLabel.frame = NSRect(x: startX + dotSize + dotGap, y: topY, width: labelW, height: topH)
        } else {
            topLabel.frame = NSRect(x: x, y: topY, width: width, height: topH)
        }
    }
}
