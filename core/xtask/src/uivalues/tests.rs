use super::*;

fn flagged(line: &str) -> bool {
    !scan(line).is_empty()
}

/// What `scan` reports for a one-line text, in report order.
fn findings(whats: &[&str]) -> Vec<Finding> {
    whats
        .iter()
        .map(|what| Finding {
            line: 1,
            what: (*what).to_owned(),
        })
        .collect()
}

/// Hard-coded UI values, each with what the scan reports for it.
const HARD_CODED: &[(&str, &[&str])] = &[
    (
        "label.font = .systemFont(ofSize: 12)",
        &["a size or position as a number; use a token"],
    ),
    (
        "label.font = .systemFont(ofSize: FlashFont.size, weight: .semibold)",
        &["a font weight by name; use a token weight"],
    ),
    (
        "label.textColor = .secondaryLabelColor",
        &[
            "textColor set to a system colour; use a token colour",
            "the system colour .secondaryLabelColor; use a token colour",
        ],
    ),
    (
        "layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor",
        &["a colour built in place (NSColor); use the token adapter"],
    ),
    (
        "let c = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1)",
        &["a colour built in place (NSColor); use the token adapter"],
    ),
    (
        "bar = labelColor.withAlphaComponent(0.03)",
        &["a colour with its own alpha; use a token colour"],
    ),
    (
        ".fill(Color.blue)",
        &["a colour built in place (Color); use the token adapter"],
    ),
    (
        "shape.fill(.gray)",
        &["the system colour .gray; use a token colour"],
    ),
    (
        "Text(x).foregroundStyle(.secondary)",
        &["the system colour .secondary; use a token colour"],
    ),
    (
        "Text(x).foregroundStyle(pin.missing ? .secondary : .primary)",
        &[
            "the system colour .secondary; use a token colour",
            "the system colour .primary; use a token colour",
        ],
    ),
    (
        "Text(x).font(.caption)",
        &["the text style .caption; use a token font"],
    ),
    (
        "Text(x).font(.system(size: 17, weight: .semibold))",
        &[
            "a size or position as a number; use a token",
            "a font weight by name; use a token weight",
        ],
    ),
    ("view.padding(20)", &[".padding with a number; use a token"]),
    (
        "view.padding(.horizontal, 20)",
        &[".padding with a number; use a token"],
    ),
    (
        "Spacer().frame(height: 4)",
        &[
            ".frame with a number; use a token",
            "a size or position as a number; use a token",
        ],
    ),
    (
        "VStack(alignment: .leading, spacing: 6) {",
        &["a size or position as a number; use a token"],
    ),
    (
        "layer?.cornerRadius = 5",
        &["cornerRadius set to a number; use a token"],
    ),
    (
        "table.rowHeight = 30",
        &["rowHeight set to a number; use a token"],
    ),
    (
        "footerMark.frame = NSRect(x: 16, y: mid - 7, width: 14, height: 14)",
        &[
            "a size or position as a number; use a token",
            "an offset as a number; use a token",
        ],
    ),
    (
        "label.frame = NSRect(x: side, y: top, width: bounds.width - 20, height: h)",
        &[
            "a size or position as a number; use a token",
            "an offset as a number; use a token",
        ],
    ),
    (
        "public static let width: CGFloat = 320",
        &[
            "width set to a number; use a token",
            "a CGFloat constant; use a token",
        ],
    ),
    (
        "let fieldHeight: CGFloat = 24",
        &[
            "fieldHeight set to a number; use a token",
            "a CGFloat constant; use a token",
        ],
    ),
    (
        "NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill()",
        &["a size or position as a number; use a token"],
    ),
    (
        "image.capInsets = NSEdgeInsets(top: 4, left: r, bottom: r, right: r)",
        &["a size or position as a number; use a token"],
    ),
    (
        "label.textColor = .systemRed",
        &["textColor set to a system colour; use a token colour"],
    ),
    (
        "layer?.backgroundColor = .black",
        &["backgroundColor set to a system colour; use a token colour"],
    ),
    (
        "Text(x).fontWeight(.bold)",
        &[".fontWeight() sets a weight by name; use a token font"],
    ),
    (
        "Text(x).bold()",
        &[".bold() sets a weight by name; use a token font"],
    ),
    (
        "frame.size.height += 28",
        &["a metric as a number in arithmetic; use a token"],
    ),
    (
        "listBody = visible * 40",
        &["a metric as a number in arithmetic; use a token"],
    ),
    (
        "let fieldHeight = 24.0",
        &[
            "a floating-point constant; use a token",
            "fieldHeight set to a number; use a token",
        ],
    ),
    ("let gap = -6", &["gap set to a number; use a token"]),
    (
        "view.tint(.systemOrange)",
        &["the system colour .systemOrange; use a token colour"],
    ),
    // A number wrapped in a conversion stands where the bare number would.
    (
        "table.rowHeight = CGFloat(30)",
        &["rowHeight set to a number; use a token"],
    ),
    (
        "layer?.cornerRadius = CGFloat(8)",
        &["cornerRadius set to a number; use a token"],
    ),
    (
        "let rowHeight = CGFloat(38)",
        &[
            "a floating-point constant; use a token",
            "rowHeight set to a number; use a token",
        ],
    ),
    (
        "let side = CGFloat(12)",
        &["a floating-point constant; use a token"],
    ),
    (
        "label.font = .systemFont(ofSize: CGFloat(12))",
        &["a size or position as a number; use a token"],
    ),
    (
        "frame = NSRect(x: CGFloat(16), y: 0, width: CGFloat(300), height: CGFloat(40))",
        &["a size or position as a number; use a token"],
    ),
    (
        "NSSize(width: Double(300), height: Double(200))",
        &["a size or position as a number; use a token"],
    ),
    // Text styles and weights chosen any other way than `.font(.x)` and `weight: .x`.
    (
        "Text(x).font(.system(.caption))",
        &["the text style .caption; use a token font"],
    ),
    (
        ".font(.system(.title))",
        &["the text style .title; use a token font"],
    ),
    (
        "Text(x).font(Font.headline)",
        &["a text style by name; use a token font"],
    ),
    (
        ".font(Font.title)",
        &["a text style by name; use a token font"],
    ),
    (
        "Text(x).font(.body.weight(.bold))",
        &[
            "the text style .body; use a token font",
            "the font weight .bold; use a token weight",
        ],
    ),
    (
        "label.font = .systemFont(ofSize: FlashFont.size, weight: NSFont.Weight.bold)",
        &["a font weight by name; use a token weight"],
    ),
    (
        "label.font = NSFont.boldSystemFont(ofSize: FlashFont.size)",
        &["the system font or size .boldSystemFont; use a token font"],
    ),
    (
        ".boldSystemFont(ofSize: FlashFont.size)",
        &["the system font or size .boldSystemFont; use a token font"],
    ),
    (
        "label.font = .systemFont(ofSize: NSFont.smallSystemFontSize)",
        &["the system font or size .smallSystemFontSize; use a token font"],
    ),
    (
        "label.font = .systemFont(ofSize: NSFont.systemFontSize(for: .small))",
        &["the system font or size .systemFontSize; use a token font"],
    ),
    (
        "label.font = .preferredFont(forTextStyle: .body)",
        &[
            "the system font or size .preferredFont; use a token font",
            "the text style .body; use a token font",
        ],
    ),
    (
        ".preferredFont(forTextStyle: .headline)",
        &[
            "the system font or size .preferredFont; use a token font",
            "the text style .headline; use a token font",
        ],
    ),
    (
        "label.font = .messageFont(ofSize: 0)",
        &[
            "the system font or size .messageFont; use a token font",
            "the system font size (ofSize: 0); use a token font",
        ],
    ),
    // Positions, offsets and constants.
    ("frame.origin.x = 16", &[".x set to a number; use a token"]),
    (
        "label.frame.origin.y = 12",
        &[".y set to a number; use a token"],
    ),
    (
        "let y = RowLayout.centred(24, in: row)",
        &["a size or position as a number; use a token"],
    ),
    (
        "let size = NSMakeSize(300, 200)",
        &[
            "size set to a number; use a token",
            "a size or position as a number; use a token",
        ],
    ),
    (
        "let w = 10 + bounds.width",
        &["an offset as a number; use a token"],
    ),
    (
        "let side = 12.0",
        &["a floating-point constant; use a token"],
    ),
    (
        "widthAnchor.constraint(equalToConstant: 300)",
        &["a size or position as a number; use a token"],
    ),
    (
        "constraint(equalTo: a, constant: 12)",
        &["a size or position as a number; use a token"],
    ),
    (
        "bounds.insetBy(dx: 8, dy: 4)",
        &["a size or position as a number; use a token"],
    ),
    // Metric modifiers and layer properties.
    (
        "Text(x).lineSpacing(4)",
        &[".lineSpacing with a number; use a token"],
    ),
    (
        "view.navigationSplitViewColumnWidth(210)",
        &[".navigationSplitViewColumnWidth with a number; use a token"],
    ),
    (
        "layer?.shadowOpacity = 0.3",
        &["shadowOpacity set to a number; use a token"],
    ),
    (
        "layer?.opacity = 0.5",
        &["opacity set to a number; use a token"],
    ),
    // System styles and sizes by name.
    (
        "Text(x).foregroundStyle(.tint)",
        &["the system colour .tint; use a token colour"],
    ),
    (
        "Image(systemName: x).imageScale(.large)",
        &[".imageScale() picks a system size; use a token size"],
    ),
    (
        "view.controlSize(.small)",
        &[".controlSize() picks a system size; use a token size"],
    ),
    (
        "var rowHeight: CGFloat { 38 }",
        &["a CGFloat that returns a number; use a token"],
    ),
    (
        "rowHeight = compact ? 40 : 58",
        &["rowHeight set to a number; use a token"],
    ),
    (
        "label.frame = NSRect(x: 0, y: 0, width: w, height: fallback ?? 24)",
        &["a size or position as a number; use a token"],
    ),
    (
        "Text(x).overlay(.red)",
        &["the system colour .red; use a token colour"],
    ),
];

#[test]
fn hard_coded_ui_values_are_found() {
    for &(line, expected) in HARD_CODED {
        assert_eq!(scan(line), findings(expected), "{line}");
    }
}

/// The adapter's builders and other spellings of a value, each with what the scan reports.
const OTHER_SPELLINGS: &[(&str, &[&str])] = &[
    (
        "let c = FlashThemedColor(light: 0x112233, dark: 0x445566).nsColor",
        &["the token colour type outside the adapter; use a FlashColor or FlashStyle role"],
    ),
    (
        "let c: FlashThemedColor = .init(light: 0x112233, dark: 0x445566)",
        &[
            "FlashThemedColor set to a system colour; use a token colour",
            "the token colour type outside the adapter; use a FlashColor or FlashStyle role",
        ],
    ),
    (
        "label.font = FlashFont.font(13, 500)",
        &["FlashFont builder used outside the adapter; use a named role"],
    ),
    (
        "label.font = FlashFont.font(FlashTokens.Font.Size.body, 700)",
        &["FlashFont builder used outside the adapter; use a named role"],
    ),
    (
        "Text(x).font(FlashTextStyle.make(13, 600))",
        &["FlashTextStyle builder used outside the adapter; use a named role"],
    ),
    (
        "label.font = .systemFont(ofSize: size, weight: FlashFont.nsWeight(700))",
        &["FlashFont builder used outside the adapter; use a named role"],
    ),
    (
        "Text(x).fontWeight(FlashFont.swiftUIWeight(700))",
        &[
            ".fontWeight() sets a weight by name; use a token font",
            "FlashFont builder used outside the adapter; use a named role",
        ],
    ),
    (
        "label.textColor = #colorLiteral(red: 0.5, green: 0.5, blue: 0.5, alpha: 1)",
        &["a colour literal; use a token colour"],
    ),
    (
        "let config = NSImage.SymbolConfiguration(pointSize: 14)",
        &["a size or position as a number; use a token"],
    ),
    (
        "NSImage.SymbolConfiguration(pointSize: 14, weight: FlashFont.w)",
        &["a size or position as a number; use a token"],
    ),
    (
        "label.font = FlashFont.body.withSize(14)",
        &[".withSize with a number; use a token"],
    ),
    (
        "label.font = NSFontManager.shared.convert(font, toSize: 14)",
        &["a size or position as a number; use a token"],
    ),
    (
        "button.controlSize = .small",
        &["controlSize set picks a system size; use a token size"],
    ),
    (
        "label.font = .systemFont(ofSize: 0, weight: weight)",
        &["the system font size (ofSize: 0); use a token font"],
    ),
    (
        "label.font = .systemFont(ofSize: size, weight: NSFont.Weight(rawValue: 0.3))",
        &["a font weight from a number; use a token weight"],
    ),
    (
        "Text(x).font(.system(size: size, weight: Font.Weight(rawValue: 0.3)))",
        &["a font weight from a number; use a token weight"],
    ),
    (
        "typealias Paint = NSColor",
        &["an alias of a colour or font type hides it from this scan; use the type's name"],
    ),
    (
        "let mixed = base.blended(withFraction: 0.3, of: other)",
        &["a colour mixed in place; use a token colour"],
    ),
    (
        "let attributes: [NSAttributedString.Key: Any] = [.kern: 1.5]",
        &["a size or position as a number; use a token"],
    ),
    (
        "style.headIndent = 12",
        &["headIndent set to a number; use a token"],
    ),
    (
        "let c = CIColor(red: 1, green: 0, blue: 0)",
        &["a colour built in place (CIColor); use the token adapter"],
    ),
    (
        "NSImage.SymbolConfiguration(textStyle: .body)",
        &["the text style .body; use a token font"],
    ),
    (
        "NSImage.SymbolConfiguration(scale: .large)",
        &["the symbol scale .large; use a token size"],
    ),
    (
        "NSImage.SymbolConfiguration(paletteColors: [.red])",
        &["the system colour .red; use a token colour"],
    ),
    (
        "NSImage.SymbolConfiguration(hierarchicalColor: .systemBlue)",
        &["the system colour .systemBlue; use a token colour"],
    ),
    (
        "Gradient(colors: [.red, .blue])",
        &[
            "the system colour .red; use a token colour",
            "the system colour .blue; use a token colour",
        ],
    ),
    (
        "label.font = NSFont.systemFont(ofSize: s, weight: .init(rawValue: 0.3))",
        &["a font weight by name; use a token weight"],
    ),
    (
        "Text(x).font(.system(size: s, design: .monospaced))",
        &["a font design by name; the tokens' family is the system font"],
    ),
    (
        "stack.setCustomSpacing(12, after: view)",
        &["a size or position as a number; use a token"],
    ),
    (
        "scroll.contentInsets.top = 8",
        &[".top set to a number; use a token"],
    ),
    (
        "Spacer(minLength: 12)",
        &["a size or position as a number; use a token"],
    ),
];

/// The adapter's own builders reached from outside it, and other spellings of a colour, size
/// or weight that is a number however it is written.
#[test]
fn builders_and_other_spellings_are_found() {
    for &(line, expected) in OTHER_SPELLINGS {
        assert_eq!(scan(line), findings(expected), "{line}");
    }
}

#[test]
fn tokens_non_ui_numbers_comments_and_strings_pass() {
    for line in [
        "field.textColor = FlashColor.textPrimary",
        "layer.borderColor = FlashColor.strokeOverlay.cgColor",
        "label.font = FlashFont.body",
        "window.backgroundColor = .clear",
        "let combo = \"ctrl+alt+shift+cmd+F17 - 30 width: 12\"",
        "let raw = #\"width: 12 \"quoted\" - 40\"#",
        "// layer.cornerRadius = 5, NSColor.red, .font(.caption)",
        "/* nested /* .padding(20) */ still a comment: x: 16 */ let a = b",
        "scheduler.schedule(after: .milliseconds(500)) { }",
        "var buffer = [CChar](repeating: 0, count: 256)",
        "let next = index + 1",
        "let half = (height - size) / 2",
        "frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: 0)",
        "_ = try event.sendEvent(options: .noReply, timeout: 30)",
        "guard let value = optional?.value else { return }",
        "let style = section == .pinned ? .header : .row",
        "case .heading(let text): break",
        "let probe = text.split(separator: \"@\", maxSplits: 1)",
        "session.activate(pick: .primary)",
        "let event = NSAppleEventDescriptor(target: .systemProcess)",
        "label.font = .systemFont(ofSize: FlashFont.size)",
        "let total = count * 2",
        "let rowSize = PanelMetrics.rowHeight",
        "private var pendingPick: Pick = .primary",
        "let attributes = [.font: font, .foregroundColor: FlashColor.textPrimary]",
        "Text(x).foregroundStyle(FlashStyle.textSecondary)",
        "frame.origin.y = top - frame.height",
        "index = arguments.index(index, offsetBy: taken == nil ? 1 : 2)",
        "let ratio = CGFloat(count) / CGFloat(total)",
        "let side = RowLayout.centred(height, in: box)",
        "public var suggestionCount = 6",
        "let titleFont = FlashFont.title",
        "case .body(let text): break",
        "static let leading = CGFloat(FlashTokens.Launcher.contentInset) - inset",
        "var height: CGFloat { 2 * padding + rows }",
        "width: max(width - 2 * inset, 0), height: headerLine)",
        "let clamped = min(max(count, 1), 12)",
        "if button.controlSize == .small { }",
        "let points = FlashFont.body.pointSize",
        "label.font = FlashFont.body.withSize(FlashFont.footer.pointSize)",
        "Text(x).font(FlashTextStyle.body)",
        "label.font = FlashFont.footerMedium",
        "let theme = FlashColor.textPrimary",
    ] {
        assert!(!flagged(line), "flagged: {line} -> {:?}", scan(line));
    }
}

/// What the scan cannot see, kept here so a stricter rule shows up as a failing line: a number
/// is judged by where it stands, so an integer under a name that is not a metric word, and a
/// share or scale of a size, pass.
#[test]
fn known_gaps_pass() {
    for line in [
        "let side = 12",
        "return 38",
        "let w = max(bounds.width, 300)",
        "let actionWidth = min(RowLayout.textWidth(footerAction), width / 3)",
        "Text(x).font(.system(size: base * 1.2))",
    ] {
        assert!(
            !flagged(line),
            "now flagged, move it to the must-fail list: {line}"
        );
    }
}

#[test]
fn a_multi_line_string_hides_its_numbers_and_keeps_line_numbers() {
    let text = "let a = \"\"\"\n  width: 12\n  x - 40\n  \"\"\"\nlayer.cornerRadius = 9\n";
    assert_eq!(
        scan(text).iter().map(|f| f.line).collect::<Vec<_>>(),
        vec![5]
    );
}

const PANEL: &str = "apps/mac/Flash/Sources/FlashKit/Launcher/Panel.swift";
const ICONS: &str = "apps/mac/Flash/Sources/FlashKit/Icons/IconCache.swift";

#[test]
fn the_adapter_folder_is_exempt() {
    let files = vec![(
        format!("{ADAPTER_DIR}Theme.swift"),
        "let fill = NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1)".to_owned(),
    )];
    assert_eq!(check(&files, &[]), Vec::<String>::new());
}

#[test]
fn an_allowed_literal_is_not_reported() {
    let files = vec![(
        ICONS.to_owned(),
        "rep.size = NSSize(width: 32, height: 32)\nlet a = b".to_owned(),
    )];
    let allowed = [(ICONS, "NSSize(width: 32, height: 32)", "raster")];
    assert_eq!(check(&files, &allowed), Vec::<String>::new());
}

#[test]
fn a_literal_outside_the_adapter_is_reported_with_its_line() {
    let files = vec![(
        PANEL.to_owned(),
        "let a = b\nlabel.font = .systemFont(ofSize: 12)\n".to_owned(),
    )];
    assert_eq!(
        check(&files, &[]),
        vec![format!(
            "{PANEL}:2: a size or position as a number; use a token"
        )]
    );
}

#[test]
fn a_stale_allow_entry_fails() {
    let files = vec![(PANEL.to_owned(), "let a = b\n".to_owned())];
    let allowed = [("apps/mac/Flash/Sources/FlashKit/Gone.swift", "x: 3", "gone")];
    assert_eq!(
        check(&files, &allowed),
        vec![
            "apps/mac/Flash/Sources/FlashKit/Gone.swift: the allowed literal `x: 3` is gone; drop it from the allow list"
                .to_owned()
        ]
    );
}
