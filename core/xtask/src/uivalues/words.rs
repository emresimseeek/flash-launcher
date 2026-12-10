//! The word lists the rules match against.

/// Floating-point conversions: `CGFloat(12)` is the number 12 written where a `CGFloat` goes.
pub(super) const CONVERSIONS: &[&str] = &["CGFloat", "Double", "Float"];

/// Argument labels whose value is a position, size, radius or spacing.
pub(super) const GEOMETRY_LABELS: &[&str] = &[
    "x",
    "y",
    "width",
    "height",
    "minWidth",
    "minHeight",
    "idealWidth",
    "idealHeight",
    "maxWidth",
    "maxHeight",
    "spacing",
    "cornerRadius",
    "radius",
    "xRadius",
    "yRadius",
    "size",
    "ofSize",
    "toSize",
    "pointSize",
    "kern",
    "minLength",
    "top",
    "left",
    "bottom",
    "right",
    "leading",
    "trailing",
    "lineWidth",
    "dx",
    "dy",
    "constant",
    "equalToConstant",
    "lessThanOrEqualToConstant",
    "greaterThanOrEqualToConstant",
];
/// Properties that hold a UI metric when assigned.
pub(super) const METRIC_PROPERTIES: &[&str] = &[
    "cornerRadius",
    "borderWidth",
    "rowHeight",
    "lineWidth",
    "alphaValue",
    "opacity",
    "shadowOpacity",
    "shadowRadius",
];
/// `SwiftUI` modifiers whose arguments are layout values, and `NSFont.withSize`, whose argument is
/// a font size.
pub(super) const LAYOUT_MODIFIERS: &[&str] = &[
    "padding",
    "frame",
    "offset",
    "opacity",
    "cornerRadius",
    "lineSpacing",
    "kerning",
    "tracking",
    "baselineOffset",
    "scaleEffect",
    "navigationSplitViewColumnWidth",
    "withSize",
];
/// `SwiftUI` modifiers that pick a size by the system's name for it, whatever the argument.
pub(super) const SYSTEM_SIZE_MODIFIERS: &[&str] = &["imageScale", "controlSize"];
/// `NSFont` fonts and sizes the system picks for a role or a weight; the tokens give both.
pub(super) const SYSTEM_FONTS: &[&str] = &[
    "boldSystemFont",
    "labelFont",
    "titleBarFont",
    "menuFont",
    "menuBarFont",
    "messageFont",
    "paletteFont",
    "toolTipsFont",
    "controlContentFont",
    "userFont",
    "userFixedPitchFont",
    "preferredFont",
    "systemFontSize",
    "smallSystemFontSize",
    "labelFontSize",
];
/// Calls whose unlabelled numbers are a size, position or inset.
pub(super) const LAYOUT_CALLS: &[&str] = &[
    "NSMakeSize",
    "NSMakePoint",
    "NSMakeRect",
    "NSEdgeInsetsMake",
    "CGSize",
    "CGPoint",
    "CGRect",
    "NSSize",
    "NSPoint",
    "NSRect",
    "NSEdgeInsets",
    "EdgeInsets",
    "setCustomSpacing",
];
/// A call on a type whose name ends in one of these is a layout helper (`RowLayout.centred`).
pub(super) const LAYOUT_RECEIVERS: &[&str] = &["Layout", "Metrics", "Frame"];
/// Calls whose argument list makes a text style a font choice: `.font(.system(.caption))`.
pub(super) const FONT_CALLS: &[&str] = &["font", "system", "preferredFont", "SymbolConfiguration"];
/// Named colours and semantic styles of `SwiftUI`; `AppKit` system colours are caught by name.
pub(super) const NAMED_STYLES: &[&str] = &[
    "primary",
    "secondary",
    "tertiary",
    "quaternary",
    "red",
    "orange",
    "yellow",
    "green",
    "mint",
    "teal",
    "cyan",
    "blue",
    "indigo",
    "purple",
    "pink",
    "brown",
    "white",
    "gray",
    "black",
    "accentColor",
    "tint",
    "separator",
    "placeholder",
    "link",
    "selection",
    "background",
    "foreground",
    "fill",
    "windowBackground",
];
/// `SwiftUI` calls whose argument is a colour or style; a named style elsewhere (an enum case
/// called `.primary`) is not a colour.
pub(super) const COLOR_CALLS: &[&str] = &[
    "foregroundStyle",
    "foregroundColor",
    "tint",
    "fill",
    "stroke",
    "strokeBorder",
    "background",
    "border",
    "listRowBackground",
    "shadow",
    "overlay",
    "backgroundStyle",
    "listRowSeparatorTint",
    "accentColor",
    "SymbolConfiguration",
    "Gradient",
    "LinearGradient",
    "RadialGradient",
    "AngularGradient",
    "NSGradient",
];
/// Names that end in `Color` but are not a colour value: attribute keys and conversions.
pub(super) const NOT_COLOURS: &[&str] = &[
    "foregroundColor",
    "backgroundColor",
    "strokeColor",
    "underlineColor",
    "strikethroughColor",
    "cgColor",
    "clearColor",
];
/// `SwiftUI` text styles: each is a font size the system picks, not the token's.
pub(super) const TEXT_STYLES: &[&str] = &[
    "caption",
    "caption2",
    "footnote",
    "headline",
    "subheadline",
    "body",
    "callout",
    "title",
    "title2",
    "title3",
    "largeTitle",
];
pub(super) const WEIGHTS: &[&str] = &[
    "ultraLight",
    "thin",
    "light",
    "regular",
    "medium",
    "semibold",
    "bold",
    "heavy",
    "black",
];

/// Words that make a name a UI metric: a value set to a number under such a name is a literal
/// size, whatever its type.
pub(super) const METRIC_WORDS: &[&str] = &[
    "height", "width", "size", "radius", "inset", "padding", "gap", "spacing", "margin", "offset",
    "indent",
];

/// The adapter's builders: outside it they turn any number into a font or a weight, so only the
/// named roles built from them may be used there.
pub(super) const ADAPTER_BUILDERS: &[(&str, &str)] = &[
    ("FlashFont", "font"),
    ("FlashFont", "nsWeight"),
    ("FlashFont", "swiftUIWeight"),
    ("FlashTextStyle", "make"),
];
/// The colour types: built in place they make a colour no token holds, and an alias of one hides
/// it from the colour rules.
pub(super) const COLOR_TYPES: &[&str] = &["NSColor", "CGColor", "CIColor", "Color"];
/// The font types an alias could rename past the font rules.
pub(super) const FONT_TYPES: &[&str] = &["NSFont", "Font"];
/// The symbol sizes `NSImage.SymbolConfiguration(scale:)` picks by name.
pub(super) const SYMBOL_SCALES: &[&str] = &["small", "medium", "large"];
