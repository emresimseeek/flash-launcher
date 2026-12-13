import CFlash
import Foundation

extension Core {
    /// Returns the redacted Flash Browser Extension bridge state snapshot as UTF-8 JSON.
    /// Never contains authentication tokens, tab URLs, titles, or page content.
    public func browserStateJSON() throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        try check { flash_browser_state_json(handle, &outJSON, $0) }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }

    /// Executes one JSON-encoded Flash Browser Extension command and returns its UTF-8 JSON response.
    public func browserCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        var copy = commandJSON
        try copy.withTypedUTF8 { buf throws(FlashError) in
            let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            try check { flash_browser_command_json(handle, raw, &outJSON, $0) }
        }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }
}
