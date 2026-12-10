import Foundation

/// What reading an image file for a pin found.
public enum PinImageLoad: Equatable, Sendable {
    /// The file's bytes; the image is built from them on the main actor.
    case loaded(Data)
    /// The file lives only in the cloud; reading it would start a download.
    case notDownloaded
    /// Nothing readable is there (gone, a folder, or a read error).
    case unreadable
}

/// Reads an image file for a pin off the main thread. A cloud-only file is refused before any read,
/// and the read itself runs with dataless materialization off, so a pin never downloads a file.
public struct PinImageFileReader: Sendable {
    private let diskStat: any DiskStat
    private let readData: @Sendable (URL) -> Data?

    public init(
        diskStat: any DiskStat = SystemDiskStat(),
        readData: @escaping @Sendable (URL) -> Data? = { url in try? Data(contentsOf: url) }
    ) {
        self.diskStat = diskStat
        self.readData = readData
    }

    public func load(_ url: URL) -> PinImageLoad {
        let path = url.path(percentEncoded: false)
        return withMaterializationOff { () -> PinImageLoad in
            guard let entry = diskStat.lstat(path), !entry.isDirectory else { return .unreadable }
            if entry.isDataless { return .notDownloaded }
            guard let data = readData(url) else { return .unreadable }
            return .loaded(data)
        }
    }
}
