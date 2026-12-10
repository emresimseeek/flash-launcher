import FlashTestSupport
import Foundation

typealias Scratch = FlashTestSupport.Scratch

extension Scratch {
    /// Lives in the user's temporary folder, not `.build`: this repo sits under `~/Desktop`, which
    /// is TCC-protected, and Flash launched through LaunchServices has no grant for it.
    static let prefix = "flash-ui-"

    convenience init(_ name: String) {
        self.init(name, prefix: Scratch.prefix, root: FileManager.default.temporaryDirectory)
    }
}
