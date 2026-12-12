import CFlash
import Foundation

extension Core {
    /// Returns the active/paused/snoozed/idle Flash Focus session state as UTF-8 JSON.
    public func focusStateJSON() throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        try check { flash_focus_state_json(handle, &outJSON, $0) }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }

    /// Executes one JSON-encoded Flash Focus command and returns its UTF-8 JSON response.
    public func focusCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        var copy = commandJSON
        try copy.withTypedUTF8 { buf throws(FlashError) in
            let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            try check { flash_focus_command_json(handle, raw, &outJSON, $0) }
        }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }

    /// Executes one JSON-encoded offline Dictation command and returns its UTF-8 JSON response.
    public func dictationCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        var copy = commandJSON
        try copy.withTypedUTF8 { buf throws(FlashError) in
            let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            try check { flash_dictation_command_json(handle, raw, &outJSON, $0) }
        }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }
}
