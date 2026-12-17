import CFlash
import Foundation

extension Core {
    /// Returns the redacted Flash Sparks (Agents) top-level state snapshot as UTF-8 JSON.
    /// Never contains API keys, raw external session tokens, or unredacted secrets.
    public func agentsStateJSON() throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        try check { flash_agents_state_json(handle, &outJSON, $0) }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }

    /// Executes one JSON-encoded Flash Sparks (Agents) command (`{"op": "..."}`) and returns its
    /// UTF-8 JSON reply.
    public func agentsCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        var copy = commandJSON
        try copy.withTypedUTF8 { buf throws(FlashError) in
            let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            try check { flash_agents_command_json(handle, raw, &outJSON, $0) }
        }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }
}
