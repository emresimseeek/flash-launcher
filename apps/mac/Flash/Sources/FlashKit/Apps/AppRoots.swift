import Foundation

/// The app folders in preference order: `/Applications`, `/System/Applications`,
/// `/System/Library/CoreServices/Applications`, `~/Applications`. A bundle counts at depth 1 or 2;
/// the walk never enters a `.app`.
public struct AppRoots: Sendable, Equatable {
    public var paths: [String]
    /// The user's home folder, for the Spotlight path rules.
    public var home: String

    public init(paths: [String], home: String) {
        self.paths = paths.map(normalizedPath)
        self.home = normalizedPath(home)
    }

    public static func standard(
        home: String = FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false)
    )
        -> AppRoots
    {
        // The home URL's path ends in "/", so the root is built from the normalized form.
        AppRoots(
            paths: [
                "/Applications",
                "/System/Applications",
                "/System/Library/CoreServices/Applications",
                normalizedPath(home) + "/Applications",
            ],
            home: home)
    }

    /// The index of the root `path` lies under (depth 1 or 2), or nil.
    public func rootIndex(containing path: String) -> Int? {
        paths.firstIndex { path.hasPrefix($0 + "/") }
    }

    /// How deep `bundle` lies under root `index` (1 for `X.app`, 2 for `Folder/X.app`), or nil when
    /// it is not under that root.
    public func depth(of bundle: String, inRoot index: Int) -> Int? {
        let root = paths[index]
        guard bundle.hasPrefix(root + "/") else { return nil }
        return bundle.dropFirst(root.count + 1).split(separator: "/", omittingEmptySubsequences: true).count
    }
}

/// A path without a trailing slash (FSEvents reports directories with one) and without repeated
/// slashes, so a root built by joining strings compares equal to the path FSEvents reports.
public func normalizedPath(_ path: String) -> String {
    var out = path
    while out.contains("//") {
        out = out.replacingOccurrences(of: "//", with: "/")
    }
    return trimmedPath(out)
}

/// The bundles of one root: `X.app` at depth 1, and `Folder/X.app` at depth 2 inside plain
/// folders. Nothing inside a bundle is listed.
public func listBundles(inRoot root: String, fileSystem: BundleFileSystem) -> [String] {
    var out: [String] = []
    for name in fileSystem.list(root) {
        let path = root + "/" + name
        if name.hasSuffix(".app") {
            out.append(path)
        } else if fileSystem.isDirectory(path) {
            out.append(contentsOf: listBundles(inFolder: path, fileSystem: fileSystem))
        }
    }
    return out
}

/// The bundles directly inside `folder` (depth 2 under a root).
public func listBundles(inFolder folder: String, fileSystem: BundleFileSystem) -> [String] {
    fileSystem.list(folder).filter { $0.hasSuffix(".app") }.map { folder + "/" + $0 }
}

/// The bundle a path inside a bundle belongs to: the path up to its first `.app` component.
public func enclosingBundle(of path: String) -> String? {
    var parts: [Substring] = []
    for component in path.split(separator: "/", omittingEmptySubsequences: true) {
        parts.append(component)
        if component.hasSuffix(".app") {
            return "/" + parts.joined(separator: "/")
        }
    }
    return nil
}

/// The Spotlight drop rules that need no read. A hit is dropped when it lies
/// inside another bundle, under `/System/Library` or `/Library` (Finder and direct apps in
/// `/System/Library/CoreServices/Applications` excepted), in the Trash or a build folder, or in a
/// TCC-protected or removable place, so a Spotlight hit never triggers a privacy prompt.
public func spotlightPathAllowed(_ rawPath: String, home rawHome: String) -> Bool {
    let path = normalizedPath(rawPath)
    let home = normalizedPath(rawHome)
    guard path.hasSuffix(".app") else { return false }
    let components = path.split(separator: "/", omittingEmptySubsequences: true)
    // Inside another bundle: a `.app` before the last component.
    if components.dropLast().contains(where: { $0.hasSuffix(".app") }) {
        return false
    }
    let coreServicesApplicationsPrefix = "/System/Library/CoreServices/Applications/"
    if path == "/System/Library/CoreServices/Finder.app"
        || (path.hasPrefix(coreServicesApplicationsPrefix)
            && !path.dropFirst(coreServicesApplicationsPrefix.count).contains("/"))
    {
        return true
    }
    let blockedPrefixes = [
        "/System/Library/", "/Library/", "/Volumes/",
        home + "/.Trash/", home + "/Library/Developer/",
        home + "/Desktop/", home + "/Documents/", home + "/Downloads/",
        home + "/Library/Mobile Documents/",
    ]
    if blockedPrefixes.contains(where: { path.hasPrefix($0) }) {
        return false
    }
    let buildFolders: Set<Substring> = [".build", "build", "DerivedData", "target", "node_modules"]
    if components.contains(where: { buildFolders.contains($0) }) {
        return false
    }
    return true
}
