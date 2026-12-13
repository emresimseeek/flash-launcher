import CFlash
import Foundation

extension Core {
    /// Returns the redacted M7 Studio state snapshot (`themes`, `widgets`, `backup`, `byo_sync`,
    /// `cloud_e2ee`) as UTF-8 JSON. Never contains passphrases, recovery keys, or private bodies.
    public func studioStateJSON() throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        try check { flash_studio_state_json(handle, &outJSON, $0) }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }

    /// Executes one JSON-encoded M7 Studio command (`{"op": "..."}`) and returns its UTF-8 JSON response.
    public func studioCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        var copy = commandJSON
        try copy.withTypedUTF8 { buf throws(FlashError) in
            let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            try check { flash_studio_command_json(handle, raw, &outJSON, $0) }
        }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }
}
