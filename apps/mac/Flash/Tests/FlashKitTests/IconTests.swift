import AppKit
import Synchronization
import Testing

@testable import FlashKit

/// Draws a tiny PNG and counts the drawings.
final class CountingDrawer: IconDrawer {
    private let drawn = Mutex<[String]>([])

    func pngData(forFile path: String, appearance: IconAppearance) -> Data? {
        drawn.withLock { $0.append("\(path)|\(appearance.rawValue)") }
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 2, pixelsHigh: 2, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
            isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
        return rep?.representation(using: .png, properties: [:])
    }

    var count: Int { drawn.withLock { $0.count } }
}

private func entry(_ id: String, _ ms: Int64) -> IconEntry {
    IconEntry(iconKey: id, modifiedMs: ms, launch: "/Applications/\(id).app")
}

private func appRow(_ id: String) -> ResultRow {
    ResultRow(title: id, iconKey: id, kind: ResultRow.appKind)
}

@MainActor
@Suite struct IconTests {
    @Test func iconKeyIsTheStableID() throws {
        let plist: [String: Any] = ["CFBundleIdentifier": "com.apple.Safari"]
        let record = try makeBundleRecord(
            plist: plist, bundlePath: "/Applications/Safari.app", displayName: "Safari", modifiedMs: 1,
            ownBundleID: "own"
        ).get().record
        #expect(record.iconKey == record.stableID)
    }

    @Test func unsafeBundleIdsAreEscapedForIconFiles() {
        for id in ["../x", "a/b", "*", ".hidden", "%", "Com.Foo", "", "a@b"] {
            let name = escapedIconID(id)
            #expect(!name.isEmpty)
            #expect(!name.contains("/"))
            #expect(!name.hasPrefix("."))
            #expect(!name.contains("@"))
            #expect(!name.contains("*"))
            let file = iconFileName(id: id, modifiedMs: 7, appearance: .aqua)
            #expect(
                URL(filePath: "/cache/icons").appending(path: file).deletingLastPathComponent().path == "/cache/icons")
        }
        #expect(escapedIconID("../x") == "%2E.%2Fx")
        #expect(escapedIconID("Com.Foo") == "com.foo")
        #expect(escapedIconID("%") == "%25")
        #expect(
            iconFileName(id: "com.apple.Safari", modifiedMs: 42, appearance: .darkAqua)
                == "com.apple.safari@42@darkAqua@v3.png")
    }

    @Test func iconCacheWritesOneVersionPerAppearanceAndDropsOlder() async throws {
        let scratch = Scratch("icons-versions")
        let folder = scratch.url.appending(path: "icons")
        let cache = IconCache(folder: folder, drawer: CountingDrawer())
        await cache.update(
            all: [entry("com.a", 1), entry("com.ab", 1)], changed: [entry("com.a", 1), entry("com.ab", 1)])
        #expect(cache.fileNames(forID: "com.a") == ["com.a@1@aqua@v3.png", "com.a@1@darkAqua@v3.png"])
        await cache.update(all: [entry("com.a", 2), entry("com.ab", 1)], changed: [entry("com.a", 2)])
        #expect(cache.fileNames(forID: "com.a") == ["com.a@2@aqua@v3.png", "com.a@2@darkAqua@v3.png"])
        let onDisk = Set(try FileManager.default.contentsOfDirectory(atPath: folder.path(percentEncoded: false)))
        // The id sharing a prefix keeps its files; the old version is gone by exact name.
        #expect(
            onDisk == [
                "com.a@2@aqua@v3.png", "com.a@2@darkAqua@v3.png", "com.ab@1@aqua@v3.png", "com.ab@1@darkAqua@v3.png",
            ])
        // A new cache lists the folder once at start.
        let reopened = IconCache(folder: folder, drawer: CountingDrawer())
        #expect(reopened.fileNames(forID: "com.ab") == ["com.ab@1@aqua@v3.png", "com.ab@1@darkAqua@v3.png"])
    }

    // Files of older cache formats (unversioned or v2) must be drawn again under v3 and never
    // shown, then dropped like any older version.
    @Test func iconFilesOfAnOlderFormatAreRedrawnAndDropped() async throws {
        let scratch = Scratch("icons-format")
        let folder = scratch.url.appending(path: "icons")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let stale = [
            "com.a@1@aqua.png", "com.a@1@darkAqua.png", "com.a@1@aqua@v2.png", "com.a@1@darkAqua@v2.png",
        ]
        for name in stale {
            try Data().write(to: folder.appending(path: name))
        }
        let drawer = CountingDrawer()
        let cache = IconCache(folder: folder, drawer: drawer)
        await cache.update(all: [entry("com.a", 1)], changed: [entry("com.a", 1)])
        #expect(drawer.count == 2)
        let onDisk = Set(try FileManager.default.contentsOfDirectory(atPath: folder.path(percentEncoded: false)))
        #expect(onDisk.isDisjoint(with: stale))
        #expect(onDisk == ["com.a@1@aqua@v3.png", "com.a@1@darkAqua@v3.png"])
        #expect(onDisk == cache.fileNames(forID: "com.a"))
    }

    @Test func existingIconVersionIsNotRedrawn() async {
        let scratch = Scratch("icons-skip")
        let drawer = CountingDrawer()
        let cache = IconCache(folder: scratch.url.appending(path: "icons"), drawer: drawer)
        await cache.update(all: [entry("com.a", 1)], changed: [entry("com.a", 1)])
        #expect(drawer.count == 2)
        await cache.update(all: [entry("com.a", 1)], changed: [entry("com.a", 1)])
        #expect(drawer.count == 2)
        let again = IconCache(folder: scratch.url.appending(path: "icons"), drawer: drawer)
        await again.update(all: [entry("com.a", 1)], changed: [entry("com.a", 1)])
        #expect(drawer.count == 2)
    }

    @Test func appUpdateReplacesInMemoryIcon() async throws {
        let scratch = Scratch("icons-update")
        let cache = IconCache(folder: scratch.url.appending(path: "icons"), drawer: CountingDrawer())
        let aqua = try #require(NSAppearance(named: .aqua))
        await cache.update(all: [entry("com.a", 1)], changed: [entry("com.a", 1)])
        let first = try #require(cache.icon(for: appRow("com.a"), appearance: aqua))
        #expect(cache.icon(for: appRow("com.a"), appearance: aqua) === first)
        await cache.update(all: [entry("com.a", 2)], changed: [entry("com.a", 2)])
        let second = try #require(cache.icon(for: appRow("com.a"), appearance: aqua))
        #expect(second !== first)
    }

    @Test func appearanceSwitchLoadsTheOtherVariant() async throws {
        let scratch = Scratch("icons-appearance")
        let cache = IconCache(folder: scratch.url.appending(path: "icons"), drawer: CountingDrawer())
        await cache.update(all: [entry("com.a", 1)], changed: [entry("com.a", 1)])
        let aqua = try #require(NSAppearance(named: .aqua))
        let dark = try #require(NSAppearance(named: .darkAqua))
        #expect(IconAppearance(matching: dark) == .darkAqua)
        #expect(IconAppearance(matching: aqua) == .aqua)
        let light = try #require(cache.icon(for: appRow("com.a"), appearance: aqua))
        let night = try #require(cache.icon(for: appRow("com.a"), appearance: dark))
        #expect(light !== night)
        #expect(cache.icon(for: appRow("com.a"), appearance: dark) === night)
    }

    @Test func iconCacheMissFallsBackWithoutCaching() async throws {
        let scratch = Scratch("icons-miss")
        let failing = FailingDrawer()
        let cache = IconCache(folder: scratch.url.appending(path: "icons"), drawer: failing)
        let aqua = try #require(NSAppearance(named: .aqua))
        let apps = IconEntry(iconKey: "com.apple.Safari", modifiedMs: 1, launch: "/Applications/Safari.app")
        await cache.update(all: [apps], changed: [apps])
        let row = ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind)
        let first = try #require(cache.icon(for: row, appearance: aqua))
        let second = try #require(cache.icon(for: row, appearance: aqua))
        #expect(first !== second)
        #expect(cache.fileNames(forID: "com.apple.Safari").isEmpty)
        // Rows of other kinds (no catalog entry) get no icon and no folder.
        #expect(cache.icon(for: ResultRow(title: "2+2", kind: ResultRow.calcKind), appearance: aqua) == nil)
        #expect(cache.folder(for: row) == "/Applications")
    }

    /// The opaque pixels of a drawn icon: (minX, minY, maxX, maxY) in `colorAt` coordinates, whose
    /// origin its page does not name; the checks below are symmetric, so it does not matter.
    private func opaqueBounds(_ rep: NSBitmapImageRep) -> (Int, Int, Int, Int)? {
        var bounds: (Int, Int, Int, Int)?
        for y in 0..<rep.pixelsHigh {
            for x in 0..<rep.pixelsWide {
                guard let color = rep.colorAt(x: x, y: y), color.alphaComponent > 0.1 else { continue }
                let b = bounds ?? (x, y, x, y)
                bounds = (min(b.0, x), min(b.1, y), max(b.2, x), max(b.3, y))
            }
        }
        return bounds
    }

    // Rows once showed every app icon at a quarter of its slot, in the lower-left corner: the
    // bitmap's drawing context took its scale before the rep was given its point size.
    @Test(arguments: IconAppearance.allCases)
    func drawnIconFillsItsWholeBitmap(appearance: IconAppearance) throws {
        let scratch = Scratch("icons-pixels")
        let data = try #require(
            WorkspaceIconDrawer().pngData(forFile: scratch.url.path(percentEncoded: false), appearance: appearance))
        let rep = try #require(NSBitmapImageRep(data: data))
        #expect(rep.pixelsWide == 64)
        #expect(rep.pixelsHigh == 64)
        // A 2x bitmap: an NSImage read from the file is the 32 pt the row scales from.
        #expect(rep.size == NSSize(width: 32, height: 32))
        let (minX, minY, maxX, maxY) = try #require(opaqueBounds(rep))
        // A folder icon leaves a thin margin; a quarter-size draw ends at the middle.
        #expect(maxX - minX >= 48, "width \(minX)...\(maxX)")
        #expect(maxY - minY >= 40, "height \(minY)...\(maxY)")
        #expect(abs((minX + maxX) - 63) <= 8, "centred across")
        #expect(abs((minY + maxY) - 63) <= 12, "centred down")
    }

    @Test func homeFoldersAreShortenedToTilde() async {
        let scratch = Scratch("icons-home")
        let cache = IconCache(folder: scratch.url.appending(path: "icons"), drawer: FailingDrawer())
        // The real home, whose URL path ends in "/".
        let home = normalizedPath(FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false))
        let inApps = IconEntry(iconKey: "com.example.homeapps", modifiedMs: 1, launch: home + "/Applications/Foo.app")
        let atHome = IconEntry(iconKey: "com.example.home", modifiedMs: 1, launch: home + "/Bar.app")
        await cache.update(all: [inApps, atHome], changed: [])
        let row = { (key: String) in ResultRow(title: "x", iconKey: key, kind: ResultRow.appKind) }
        #expect(cache.folder(for: row("com.example.homeapps")) == "~/Applications")
        #expect(cache.folder(for: row("com.example.home")) == "~")
    }
}

/// Never writes a file, so every lookup misses.
final class FailingDrawer: IconDrawer {
    func pngData(forFile path: String, appearance: IconAppearance) -> Data? { nil }
}
