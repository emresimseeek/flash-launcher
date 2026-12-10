import Foundation

/// Paths compare as one folder whatever their case, as APFS compares names by default and as the
/// core compares roots; the spelling itself is always kept.
func folderKey(_ path: String) -> String {
    path.lowercased()
}

/// True when `path` is `folder` or lies below it, by the folded comparison.
func isAtOrBelow(_ path: String, _ folder: String) -> Bool {
    let p = folderKey(path)
    let f = folderKey(trimmedPath(folder))
    if p == f { return true }
    if f == "/" { return p.hasPrefix("/") }
    return p.hasPrefix(f + "/")
}

/// The path without trailing separators; "/" stays itself.
func trimmedPath(_ path: String) -> String {
    var p = Substring(path)
    while p.count > 1, p.hasSuffix("/") { p = p.dropLast() }
    return String(p)
}

/// The configured `[files] roots`, expanded exactly as the core expands them, and the other
/// spellings the file system may report for each.
public struct RootSpelling: Sendable, Equatable {
    public struct Root: Sendable, Equatable {
        /// The spelling the core matches records against.
        public var configured: String
        /// Where the root really is (`/var` is a link to `/private/var`); nil when it is the same.
        public var real: String?
    }

    public let roots: [Root]

    /// The roots of `raw` with `~` expanded against `home`, `.`, `..` and empty components resolved
    /// on the text, trailing separators trimmed, and duplicates and roots inside another root
    /// dropped with the folded comparison.
    public static func expand(_ raw: [String], home: String) -> [String] {
        var expanded: [String] = []
        for root in raw {
            let path: String
            if root == "~" {
                path = home
            } else if root.hasPrefix("~/") {
                path = trimmedPath(home) + "/" + root.dropFirst(2)
            } else {
                path = root
            }
            // Folded on the text as the core folds it, so `~/x/../Documents` meets the blocked
            // `~/Documents` and a non-local root reaches the core in a spelling it takes.
            let trimmed = trimmedPath(path.hasPrefix("/") ? BlockedList.textual(path) : path)
            guard !trimmed.isEmpty, !expanded.contains(where: { folderKey($0) == folderKey(trimmed) }) else {
                continue
            }
            expanded.append(trimmed)
        }
        // A root inside another would index the same files twice.
        return expanded.filter { root in
            !expanded.contains { other in other != root && isAtOrBelow(root, other) }
        }
    }

    /// `realpath` turns a configured root into the spelling events may carry; nil leaves none.
    public init(roots: [String], realpath: (String) -> String? = RootSpelling.systemRealpath) {
        self.roots = roots.map { configured in
            let real = realpath(configured).flatMap { $0 == configured ? nil : $0 }
            return Root(configured: configured, real: real)
        }
    }

    /// `realpath(3)`: resolves the links on the way to a root, never inside it.
    public static func systemRealpath(_ path: String) -> String? {
        guard let resolved = Darwin.realpath(path, nil) else { return nil }
        defer { free(resolved) }
        return String(validatingCString: resolved)
    }

    /// `path` in the configured spelling of the root it lies under, or nil when it lies under none.
    public func rewrite(_ path: String) -> String? {
        for root in roots where isAtOrBelow(path, root.configured) {
            return path
        }
        for root in roots {
            guard let real = root.real, isAtOrBelow(path, real) else { continue }
            return root.configured + path.dropFirst(trimmedPath(real).count)
        }
        return nil
    }

    /// The configured root `path` (already rewritten) lies under.
    public func root(of path: String) -> String? {
        roots.first { isAtOrBelow(path, $0.configured) }?.configured
    }

    /// True when `path` is a root itself or a folder above one: an event there may stand for
    /// everything below it, so only a full rescan answers it.
    public func isAtOrAboveRoot(_ path: String) -> Bool {
        roots.contains { root in
            isAtOrBelow(root.configured, path) || root.real.map { isAtOrBelow($0, path) } == true
        }
    }
}
