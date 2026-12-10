import FlashTestSupport
import Foundation
import Synchronization

typealias Scratch = FlashTestSupport.Scratch

extension Scratch {
    static let root: URL = URL(filePath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appending(path: ".build/test-tmp")

    convenience init(_ name: String) {
        self.init(name, root: Scratch.root)
    }
}

/// Folders of the older helpers that hand out a plain URL: each is a `Scratch` held until the test
/// process exits, then removed.
private let held = Mutex<[Scratch]>([])
private let exitHook: Void = {
    atexit {
        held.withLock { $0.removeAll() }
    }
}()

/// A fresh test folder that lives until the process ends.
func heldDirectory(_ name: String) -> URL {
    _ = exitHook
    let scratch = Scratch(name)
    held.withLock { $0.append(scratch) }
    return scratch.url
}
