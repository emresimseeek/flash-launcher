import CFlash
import Foundation

extension Core {
    /// Executes one JSON-encoded 30-Second Full Migrator command (`formats`, `preview`, or `apply`)
    /// and returns its UTF-8 JSON response.
    public func migratorCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        var copy = commandJSON
        try copy.withTypedUTF8 { buf throws(FlashError) in
            let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            try check { flash_migrator_command_json(handle, raw, &outJSON, $0) }
        }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }
}
