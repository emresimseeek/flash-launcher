import FlashCore
import Foundation

/// Default stubs on `CoreClient` for Flash Sparks (Agents) so lightweight test fakes do not have
/// to implement the Agents bridge unless they exercise it; live `Core` conforms via `FlashCore/Agents.swift`.
extension CoreClient {
    public func agentsStateJSON() throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash Sparks is not available on this core")
    }

    public func agentsCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash Sparks is not available on this core")
    }
}
