import CFlash
import Foundation

extension Core {
    /// Returns the Flash MCP Hub state snapshot (gateway mode, servers, clients, counts) as UTF-8
    /// JSON. Never contains bearer tokens, env values, headers, or OAuth secrets.
    public func mcpStateJSON() throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        try check { flash_mcp_state_json(handle, &outJSON, $0) }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }

    /// Executes one JSON-encoded Flash MCP Hub command and returns its UTF-8 JSON response.
    public func mcpCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        var outJSON = FlashStr(ptr: nil, len: 0)
        var copy = commandJSON
        try copy.withTypedUTF8 { buf throws(FlashError) in
            let raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            try check { flash_mcp_command_json(handle, raw, &outJSON, $0) }
        }
        defer { flash_string_free(outJSON) }
        return string(outJSON)
    }
}
