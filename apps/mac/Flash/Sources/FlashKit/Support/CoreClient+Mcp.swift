import FlashCore
import Foundation

/// Default stubs on `CoreClient` for Flash MCP Hub so lightweight test fakes do not have to
/// implement the MCP bridge unless they exercise it; live `Core` conforms via `FlashCore/Mcp.swift`.
extension CoreClient {
    public func mcpStateJSON() throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash MCP Hub is not available on this core")
    }

    public func mcpCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash MCP Hub is not available on this core")
    }
}
