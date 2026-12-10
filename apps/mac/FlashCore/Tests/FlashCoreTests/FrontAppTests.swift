import CFlash
import Foundation
import Synchronization
import Testing

@testable import FlashCore

@Suite(.serialized) struct FrontAppTests {
    @Test func frontAppGatesCommandAndSplitsRoute() throws {
        let dir = testDataDirectory("swift-front-app")
        let sem = DispatchSemaphore(value: 0)
        let latest = Mutex<ResultBlock?>(nil)
        let core = try Core(dataDirectory: dir, features: [.fileSelection, .fileActions]) { event in
            if case .results(let block) = event {
                latest.withLock { $0 = block }
                sem.signal()
            }
        }
        #expect(Core.Features.fileSelection.rawValue == UInt64(FLASH_CONFIG_FLAG_FILE_SELECTION))
        #expect(MemoryLayout<FlashFileSelectionRecord>.stride == 24)

        try core.setFrontApp("com.apple.finder")
        let q = try core.search("finder selection", scope: .root)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let block = try #require(latest.withLock { $0 })
        #expect(block.queryNo == q)
        var foundRow: UInt32?
        for idx in 0..<block.count {
            let rec = try block.record(at: idx)
            if rec.title == "Finder Selection" {
                foundRow = UInt32(idx)
                break
            }
        }
        let row = try #require(foundRow)
        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: row, pick: .primary)
        #expect(action == .openAppObjects(list: "selection", route: "finder"))

        try core.setFileSelection([
            FileSelectionRecord(path: "/work/budget.xlsx"),
            FileSelectionRecord(path: "/work/notes.md"),
        ])
        let q2 = try core.search("", scope: .fileSelection)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let selBlock = try #require(latest.withLock { $0 })
        #expect(selBlock.queryNo == q2)
        #expect(selBlock.count == 3)
        let summary = try selBlock.record(at: 0)
        #expect(summary.title == "2 Selected Items")
        #expect(summary.kind == UInt16(FLASH_RECORD_KIND_FILE_SELECTION.rawValue))
        let actions = try core.rowActions(queryNo: selBlock.queryNo, blockNo: selBlock.blockNo, row: 0)
        #expect(actions.map(\.kind).contains(.showInfo))

        try core.setFileSelection([])
        try core.setFrontApp("")
    }

    @Test func frontTabRoundTripAndActions() throws {
        let dir = testDataDirectory("swift-front-tab")
        let sem = DispatchSemaphore(value: 0)
        let latest = Mutex<ResultBlock?>(nil)
        let core = try Core(dataDirectory: dir, features: [.frontTab]) { event in
            if case .results(let block) = event {
                latest.withLock { $0 = block }
                sem.signal()
            }
        }
        #expect(Core.Features.frontTab.rawValue == UInt64(FLASH_CONFIG_FLAG_FRONT_TAB))
        #expect(MemoryLayout<FlashTabRecord>.stride == 56)

        try core.setFrontApp("com.apple.Safari")
        let q = try core.search("current tab", scope: .root)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let block = try #require(latest.withLock { $0 })
        #expect(block.queryNo == q)
        var foundRow: UInt32?
        for idx in 0..<block.count {
            let rec = try block.record(at: idx)
            if rec.title == "Current Tab" {
                foundRow = UInt32(idx)
                break
            }
        }
        let row = try #require(foundRow)
        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: row, pick: .primary)
        #expect(action == .openAppObjects(list: "tab", route: "safari"))

        try core.setFrontTab(
            TabRecord(
                title: "Swift Docs",
                url: "https://swift.org/docs",
                iconKey: "com.apple.Safari",
                flags: [.canReadingList]
            )
        )
        let q2 = try core.search("", scope: .frontTab)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let tabBlock = try #require(latest.withLock { $0 })
        #expect(tabBlock.queryNo == q2)
        #expect(tabBlock.count == 1)
        let tabRow = try tabBlock.record(at: 0)
        #expect(tabRow.title == "Swift Docs")
        #expect(tabRow.subtitle == "https://swift.org/docs")
        #expect(tabRow.kind == UInt16(FLASH_RECORD_KIND_TAB.rawValue))
        let primary = try core.activate(queryNo: tabBlock.queryNo, blockNo: tabBlock.blockNo, row: 0, pick: .primary)
        #expect(primary == .copyText("https://swift.org/docs"))
        let alt = try core.activate(queryNo: tabBlock.queryNo, blockNo: tabBlock.blockNo, row: 0, pick: .alternate)
        #expect(alt == .copyText("[Swift Docs](https://swift.org/docs)"))
        let actions = try core.rowActions(queryNo: tabBlock.queryNo, blockNo: tabBlock.blockNo, row: 0)
        #expect(actions.map(\.kind).contains(.addToReadingList))
        #expect(actions.map(\.kind).contains(.saveAsQuicklink))
        #expect(actions.map(\.kind).contains(.copyName))

        try core.setFrontTab(nil)
        try core.setFrontApp("")
    }

    @Test func nowPlayingRoundTripAndActions() throws {
        let dir = testDataDirectory("swift-now-playing")
        let sem = DispatchSemaphore(value: 0)
        let latest = Mutex<ResultBlock?>(nil)
        let core = try Core(dataDirectory: dir, features: [.nowPlaying]) { event in
            if case .results(let block) = event {
                latest.withLock { $0 = block }
                sem.signal()
            }
        }
        #expect(Core.Features.nowPlaying.rawValue == UInt64(FLASH_CONFIG_FLAG_NOW_PLAYING))
        #expect(MemoryLayout<FlashTrackRecord>.stride == 104)

        let q = try core.search("now playing", scope: .root)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let block = try #require(latest.withLock { $0 })
        #expect(block.queryNo == q)
        var foundRow: UInt32?
        for idx in 0..<block.count {
            let rec = try block.record(at: idx)
            if rec.title == "Now Playing" {
                foundRow = UInt32(idx)
                break
            }
        }
        let row = try #require(foundRow)
        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: row, pick: .primary)
        #expect(action == .showList("now_playing"))

        try core.setNowPlaying([
            TrackRecord(
                token: "music",
                title: "Midnight City",
                artist: "M83",
                album: "Hurry Up",
                appName: "Music",
                iconKey: "com.apple.Music",
                flags: [.playing, .canFavorite, .favorited]
            ),
            TrackRecord(
                token: "spotify",
                title: "Bohemian Rhapsody",
                artist: "Queen",
                album: "A Night at the Opera",
                appName: "Spotify",
                iconKey: "com.spotify.client",
                flags: []
            ),
        ])
        let q2 = try core.search("", scope: .nowPlaying)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let trackBlock = try #require(latest.withLock { $0 })
        #expect(trackBlock.queryNo == q2)
        #expect(trackBlock.count == 2)
        let musicRow = try trackBlock.record(at: 0)
        #expect(musicRow.title == "Midnight City")
        #expect(musicRow.subtitle == "M83 \u{00b7} Hurry Up")
        #expect(musicRow.accessory == "Playing")
        #expect(musicRow.kind == UInt16(FLASH_RECORD_KIND_TRACK.rawValue))
        let toggle = try core.activate(
            queryNo: trackBlock.queryNo, blockNo: trackBlock.blockNo, row: 0, pick: .primary)
        #expect(toggle == .togglePlayback(token: "music"))

        let musicActions = try core.rowActions(queryNo: trackBlock.queryNo, blockNo: trackBlock.blockNo, row: 0)
        #expect(musicActions.first?.title == "Pause")
        #expect(musicActions.contains { $0.kind == .nextTrack })
        #expect(musicActions.contains { $0.kind == .previousTrack })
        #expect(musicActions.contains { $0.kind == .favoriteTrack && $0.title == "Remove from Favorites" })
        #expect(musicActions.contains { $0.kind == .showTrackInApp && $0.title == "Show in Music" })

        let spotifyActions = try core.rowActions(queryNo: trackBlock.queryNo, blockNo: trackBlock.blockNo, row: 1)
        #expect(spotifyActions.first?.title == "Play")
        #expect(!spotifyActions.contains { $0.kind == .favoriteTrack })
        #expect(spotifyActions.contains { $0.kind == .showTrackInApp && $0.title == "Show in Spotify" })

        try core.setNowPlaying([])
    }
}
