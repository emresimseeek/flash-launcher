import FlashTestSupport
import Foundation

typealias Scratch = FlashTestSupport.Scratch

extension Scratch {
    static let root: URL = URL(filePath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appending(path: ".build/test-tmp")

    convenience init(_ name: String) {
        self.init(name, prefix: "kit-", root: Scratch.root)
    }
}
