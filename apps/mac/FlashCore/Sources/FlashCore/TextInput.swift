import CFlash

/// Where the held text input came from; same numbers as `FlashTextSource`.
public enum TextSource: UInt32, Sendable {
    /// Text the app read from the front app's selection.
    case selection = 1
    /// The core takes its newest text clip; the caller passes an empty string.
    case clipboardHistory = 2
}

/// Flags passed to `Core.setTextInput(_:source:flags:)`.
public struct TextInputFlags: OptionSet, Sendable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }

    /// Include the Turkish case rows.
    public static let turkish = TextInputFlags(rawValue: UInt32(FLASH_TEXT_INPUT_FLAG_TURKISH))
    /// The selection cannot take a paste, so a transform's Primary action copies.
    public static let notEditable = TextInputFlags(
        rawValue: UInt32(FLASH_TEXT_INPUT_FLAG_NOT_EDITABLE)
    )
}

extension Core {
    /// Sets the RAM-only text input for `.text` scope and posts `.resultsStale`.
    public func setTextInput(
        _ text: String,
        source: TextSource,
        flags: TextInputFlags = []
    ) throws(FlashError) {
        var text = text
        try text.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_text_input_set(
                    handle,
                    bytes.isEmpty ? nil : bytes.baseAddress,
                    bytes.count,
                    source.rawValue,
                    flags.rawValue,
                    $0
                )
            }
        }
    }

    /// Drops the held text input immediately and bumps its generation.
    public func clearTextInput() throws(FlashError) {
        try check { flash_text_input_clear(handle, $0) }
    }
}
