import AppKit
import Foundation

/// One candidate app in the Open With sub-list of the ⌘K window.
public struct OpenWithApp: Equatable, Sendable {
    public let url: URL
    public let name: String
    public let isDefault: Bool

    public init(url: URL, name: String, isDefault: Bool) {
        self.url = url
        self.name = name
        self.isDefault = isDefault
    }

    public var spokenName: String {
        isDefault ? "\(name), Default" : name
    }
}

/// Builds the Open With list for `fileURL` in the system's suitability order, marking the default
/// application with `isDefault`.
@MainActor
public func buildOpenWithApps(for fileURL: URL, operations: FileOperations) -> [OpenWithApp] {
    let urls = operations.urlsForApplications(toOpen: fileURL)
    let defaultURL = operations.defaultApplicationURL(toOpen: fileURL)?.standardizedFileURL
    return urls.map { appURL in
        let path = appURL.path(percentEncoded: false)
        let name = operations.displayName(atPath: path)
        let isDefault = defaultURL != nil && appURL.standardizedFileURL == defaultURL
        return OpenWithApp(url: appURL, name: name, isDefault: isDefault)
    }
}

/// Filters Open With apps by name, ignoring case and accents.
public func filterOpenWithApps(_ apps: [OpenWithApp], query: String) -> [OpenWithApp] {
    let wanted = query.trimmingCharacters(in: .whitespaces)
    guard !wanted.isEmpty else { return apps }
    return apps.filter {
        $0.name.range(of: wanted, options: [.caseInsensitive, .diacriticInsensitive]) != nil
    }
}
