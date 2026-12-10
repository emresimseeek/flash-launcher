import Foundation

/// Pure formatter turning Accessibility menu item shortcut attributes (`kAXMenuItemCmdCharAttribute`,
/// `kAXMenuItemCmdGlyphAttribute`, `kAXMenuItemCmdModifiersAttribute`) into display text in macOS
/// menu order (`⌃⌥⇧⌘`).
public enum MenuShortcutText {
    /// `kAXMenuItemModifierShift` (1 << 0).
    public static let modifierShift: UInt32 = 1 << 0
    /// `kAXMenuItemModifierOption` (1 << 1).
    public static let modifierOption: UInt32 = 1 << 1
    /// `kAXMenuItemModifierControl` (1 << 2).
    public static let modifierControl: UInt32 = 1 << 2
    /// `kAXMenuItemModifierNoCommand` (1 << 3).
    public static let modifierNoCommand: UInt32 = 1 << 3

    /// Formats the shortcut display text, or returns `""` when the item has no recognized key.
    public static func format(cmdChar: String?, glyph: Int?, modifiers: UInt32?) -> String {
        guard let key = keyText(cmdChar: cmdChar, glyph: glyph) else {
            return ""
        }
        let mods = modifiers ?? 0
        var out = ""
        if mods & modifierControl != 0 {
            out.append("\u{2303}")
        }
        if mods & modifierOption != 0 {
            out.append("\u{2325}")
        }
        if mods & modifierShift != 0 {
            out.append("\u{21E7}")
        }
        if mods & modifierNoCommand == 0 {
            out.append("\u{2318}")
        }
        out.append(key)
        return out
    }

    private static func keyText(cmdChar: String?, glyph: Int?) -> String? {
        if let cmdChar, !cmdChar.isEmpty {
            return cmdChar.uppercased()
        }
        guard let glyph else { return nil }
        return glyphText(glyph)
    }

    /// Maps Carbon `HIToolbox/Menus.h` menu glyph codes to display strings; unknown codes return nil.
    public static func glyphText(_ code: Int) -> String? {
        switch code {
        case 0x02: return "\u{21E5}"  // kMenuTabRightGlyph
        case 0x03: return "\u{21E4}"  // kMenuTabLeftGlyph
        case 0x04: return "\u{2324}"  // kMenuEnterGlyph
        case 0x09: return "Space"  // kMenuSpaceGlyph
        case 0x0A: return "\u{2326}"  // kMenuDeleteRightGlyph
        case 0x0B: return "\u{21A9}"  // kMenuReturnGlyph
        case 0x17: return "\u{232B}"  // kMenuDeleteLeftGlyph
        case 0x1B: return "\u{238B}"  // kMenuEscapeGlyph
        case 0x1C: return "\u{2327}"  // kMenuClearGlyph
        case 0x62: return "\u{21DE}"  // kMenuPageUpGlyph
        case 0x64: return "\u{2190}"  // kMenuLeftArrowGlyph
        case 0x65: return "\u{2192}"  // kMenuRightArrowGlyph
        case 0x66: return "\u{2196}"  // kMenuNorthwestArrowGlyph
        case 0x67: return "Help"  // kMenuHelpGlyph
        case 0x68: return "\u{2191}"  // kMenuUpArrowGlyph
        case 0x69: return "\u{2198}"  // kMenuSoutheastArrowGlyph
        case 0x6A: return "\u{2193}"  // kMenuDownArrowGlyph
        case 0x6B: return "\u{21DF}"  // kMenuPageDownGlyph
        case 0x6F...0x7A: return "F\(code - 0x6F + 1)"  // kMenuF1Glyph..kMenuF12Glyph
        case 0x87...0x89: return "F\(code - 0x87 + 13)"  // kMenuF13Glyph..kMenuF15Glyph
        case 0x8C: return "\u{23CF}"  // kMenuEjectGlyph
        case 0x8F...0x92: return "F\(code - 0x8F + 16)"  // kMenuF16Glyph..kMenuF19Glyph
        default: return nil
        }
    }
}
