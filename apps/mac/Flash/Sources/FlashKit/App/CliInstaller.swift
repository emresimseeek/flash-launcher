import Foundation

/// Outcome of linking the bundled `flash` CLI helper onto a directory on `PATH`.
public enum CliInstallOutcome: Equatable, Sendable {
    /// Linked `<linkURL>` to `<targetURL>`; `onPath` reports whether `<linkURL>`'s directory is on `PATH`.
    case installed(linkURL: URL, targetURL: URL, onPath: Bool)
    /// Failed with a user-facing explanation (never includes secrets).
    case failed(String)
}

/// Installs a symbolic link for `Contents/Helpers/flash` into `/usr/local/bin` (when writable) or
/// `~/.local/bin` (creating it when absent).
public enum CliInstaller {
    /// Default bundled CLI helper inside `bundle`.
    public static func bundledHelperURL(bundle: Bundle = .main) -> URL {
        bundle.bundleURL.appending(path: "Contents/Helpers/flash", directoryHint: .notDirectory)
    }

    /// Chooses `/usr/local/bin` when writable, otherwise `<home>/.local/bin`.
    public static func defaultInstallDirectory(
        fileManager: FileManager = .default,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> URL {
        let usrLocal = URL(fileURLWithPath: "/usr/local/bin", isDirectory: true)
        var isDir: ObjCBool = false
        if fileManager.fileExists(atPath: usrLocal.path, isDirectory: &isDir), isDir.boolValue,
            fileManager.isWritableFile(atPath: usrLocal.path)
        {
            return usrLocal
        }
        return homeDirectory.appending(path: ".local/bin", directoryHint: .isDirectory)
    }

    /// Creates or updates `<directory>/flash` to point at `helperURL`.
    public static func install(
        helperURL: URL,
        into directory: URL? = nil,
        pathEnvironment: String? = ProcessInfo.processInfo.environment["PATH"],
        fileManager: FileManager = .default
    ) -> CliInstallOutcome {
        let resolvedHelper = helperURL.resolvingSymlinksInPath()
        guard fileManager.fileExists(atPath: resolvedHelper.path) else {
            return .failed("The flash CLI helper was not found inside Flash.app.")
        }

        let targetDir = directory ?? defaultInstallDirectory(fileManager: fileManager)
        do {
            try fileManager.createDirectory(at: targetDir, withIntermediateDirectories: true)
        } catch {
            return .failed("Could not create the CLI directory.")
        }

        let linkURL = targetDir.appending(path: "flash", directoryHint: .notDirectory)
        if let attrs = try? fileManager.attributesOfItem(atPath: linkURL.path) {
            let fileType = attrs[.type] as? FileAttributeType
            guard fileType == .typeSymbolicLink else {
                return .failed("A non-symlink file already exists at \(linkURL.path).")
            }
            do {
                try fileManager.removeItem(at: linkURL)
            } catch {
                return .failed("Could not replace the existing flash symlink.")
            }
        }

        do {
            try fileManager.createSymbolicLink(at: linkURL, withDestinationURL: resolvedHelper)
        } catch {
            return .failed("Could not create the flash symlink.")
        }

        let onPath = directoryIsOnPath(targetDir, pathEnvironment: pathEnvironment)
        return .installed(linkURL: linkURL, targetURL: resolvedHelper, onPath: onPath)
    }

    static func directoryIsOnPath(_ directory: URL, pathEnvironment: String?) -> Bool {
        guard let pathEnvironment, !pathEnvironment.isEmpty else { return false }
        let target = directory.resolvingSymlinksInPath().standardizedFileURL.path
        for raw in pathEnvironment.split(separator: ":") where !raw.isEmpty {
            let candidate = URL(fileURLWithPath: String(raw), isDirectory: true)
                .resolvingSymlinksInPath()
                .standardizedFileURL.path
            if candidate == target {
                return true
            }
        }
        return false
    }
}
