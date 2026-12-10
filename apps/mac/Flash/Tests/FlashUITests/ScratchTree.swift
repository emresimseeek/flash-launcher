import Darwin
import Foundation

/// The scratch tree the file steps index: exactly `indexed` entries the walk lists, plus what its
/// rules leave out (a hidden folder, a skip-name folder, the inside of a package). It lives under
/// the temporary folder, spelled `/var/folders/...`, so the path rewrite runs on every event.
struct ScratchTree {
    let root: URL
    /// What the walk lists: every entry except the hidden folder, the skipped folder, their
    /// contents and the file inside the package.
    let indexed: Int

    var path: String { root.path(percentEncoded: false).trimmingSuffix("/") }

    /// `areas` of 100 entries each (a folder, 9 files, 9 sub-folders of 9 files), plus the named
    /// entries the steps search for.
    static func make(in folder: URL, areas: Int = 200) throws -> ScratchTree {
        let root = folder.appending(path: "tree")
        let fm = FileManager.default
        var count = 0
        func dir(_ url: URL, counted: Bool = true) throws {
            try fm.createDirectory(at: url, withIntermediateDirectories: false)
            if counted { count += 1 }
        }
        func touch(_ url: URL, counted: Bool = true) {
            fm.createFile(atPath: url.path(percentEncoded: false), contents: nil)
            if counted { count += 1 }
        }
        try fm.createDirectory(at: root, withIntermediateDirectories: true)
        for top in 0..<areas {
            let a = root.appending(path: "area-\(top)")
            try dir(a)
            for file in 0..<9 { touch(a.appending(path: "plan-\(top)-\(file).txt")) }
            for sub in 0..<9 {
                let b = a.appending(path: "part-\(sub)")
                try dir(b)
                for file in 0..<9 { touch(b.appending(path: "note-\(top)-\(sub)-\(file).md")) }
            }
        }
        touch(root.appending(path: "budget-2026.xlsx"))
        touch(root.appending(path: "flash-ui-note.txt"))
        try dir(root.appending(path: "flash-ui-folder"))
        let package = root.appending(path: "flash-ui.rtfd")
        try dir(package)
        touch(package.appending(path: "TXT.rtf"), counted: false)
        touch(root.appending(path: "Özet-flash.txt"))
        let hidden = root.appending(path: ".hidden-dir")
        try dir(hidden, counted: false)
        touch(hidden.appending(path: "flash-ui-secret.txt"), counted: false)
        let modules = root.appending(path: "node_modules")
        try dir(modules, counted: false)
        touch(modules.appending(path: "flash-ui-module.js"), counted: false)
        return ScratchTree(root: root, indexed: count)
    }

    /// Empty folders three levels deep (`top` x `mid` x `leaf` at the bottom), one `mkdir(2)` each.
    /// A walk reads every folder, so per entry it is far slower than a tree of files: the scan
    /// spans several progress intervals while the tree stays quick to make.
    static func makeFolders(in folder: URL, top: Int, mid: Int, leaf: Int) throws -> ScratchTree {
        let root = folder.appending(path: "tree").path(percentEncoded: false)
        try FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
        var count = 0
        func dir(_ path: String) throws {
            guard mkdir(path, 0o755) == 0 else { throw UIFailure("mkdir failed in the scratch tree: errno \(errno)") }
            count += 1
        }
        for a in 0..<top {
            let pa = root + "/t\(a)"
            try dir(pa)
            for b in 0..<mid {
                let pb = pa + "/m\(b)"
                try dir(pb)
                for c in 0..<leaf { try dir(pb + "/l\(c)") }
            }
        }
        return ScratchTree(root: URL(filePath: root, directoryHint: .isDirectory), indexed: count)
    }
}

extension String {
    func trimmingSuffix(_ suffix: String) -> String {
        var s = self
        while s.count > 1, s.hasSuffix(suffix) { s.removeLast(suffix.count) }
        return s
    }
}
