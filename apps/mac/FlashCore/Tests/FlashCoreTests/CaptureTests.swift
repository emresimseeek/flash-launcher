import CFlash
import Foundation
import Synchronization
import Testing

@testable import FlashCore

@Suite struct CaptureTests {
    @Test func constantsAndLayoutMatchHeader() {
        #expect(Core.Features.capture.rawValue == UInt64(FLASH_CONFIG_FLAG_CAPTURE))
        #expect(Core.Features.capture.rawValue == (UInt64(1) << 59))
        #expect(Core.Features.textInImages.rawValue == UInt64(FLASH_CONFIG_FLAG_TEXT_IN_IMAGES))
        #expect(Core.Features.textInImages.rawValue == (UInt64(1) << 60))
        #expect(Pick.imageText.rawValue == UInt32(FLASH_PICK_IMAGE_TEXT.rawValue))
        #expect(Pick.imageText.rawValue == 14)
        #expect(FLASH_PLUGIN_CAPTURE == 51)
        #expect(ImageTextPurpose.screenArea.rawValue == 1)
        #expect(ImageTextPurpose.clip.rawValue == 2)
        #expect(ImageTextPurpose.screenshot.rawValue == 3)
        #expect(ImageTextLevel.accurate.rawValue == 0)
        #expect(ImageTextLevel.fast.rawValue == 1)
        #expect(ImageTextStatus.read.rawValue == 1)
        #expect(ImageTextStatus.notRead.rawValue == 2)
        #expect(FLASH_EVENT_KIND_IMAGE_TEXT_WANTED.rawValue == 21)
        #expect(MemoryLayout<FlashImageTextRequest>.size == 40)
    }

    @Test @MainActor func thirtyTwoByteRequestDefaultsToAccurate() async {
        let seen = Mutex<[ImageTextRequest]>([])
        let box = Unmanaged.passRetained(
            HandlerBox { event in
                if case .imageTextWanted(let req) = event {
                    seen.withLock { $0.append(req) }
                }
            })
        defer { box.release() }
        var pathBytes = Array("/tmp/v1.png".utf8)
        pathBytes.withUnsafeMutableBufferPointer { buf in
            var raw = FlashImageTextRequest(
                struct_size: 32,
                purpose: ImageTextPurpose.screenArea.rawValue,
                request_id: 11,
                path: FlashStr(ptr: buf.baseAddress, len: buf.count),
                level: ImageTextLevel.fast.rawValue,
                reserved: 0
            )
            withUnsafePointer(to: &raw) { ptr in
                eventCallback(box.toOpaque(), FLASH_EVENT_KIND_IMAGE_TEXT_WANTED.rawValue, UnsafeRawPointer(ptr))
            }
        }
        await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
        let items = seen.withLock { $0 }
        #expect(items.count == 1)
        #expect(items.first?.level == .accurate)
        #expect(items.first?.path == "/tmp/v1.png")
    }

    @Test @MainActor func unknownImageTextPurposeIsDroppedCleanly() async {
        let seen = Mutex(0)
        let box = Unmanaged.passRetained(HandlerBox { _ in seen.withLock { $0 += 1 } })
        defer { box.release() }
        var pathBytes = Array("/tmp/ignored.png".utf8)
        pathBytes.withUnsafeMutableBufferPointer { buf in
            var raw = FlashImageTextRequest(
                struct_size: UInt32(MemoryLayout<FlashImageTextRequest>.size),
                purpose: 99,
                request_id: 7,
                path: FlashStr(ptr: buf.baseAddress, len: buf.count),
                level: ImageTextLevel.accurate.rawValue,
                reserved: 0
            )
            withUnsafePointer(to: &raw) { ptr in
                eventCallback(box.toOpaque(), FLASH_EVENT_KIND_IMAGE_TEXT_WANTED.rawValue, UnsafeRawPointer(ptr))
            }
        }
        await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
        #expect(seen.withLock { $0 } == 0)
    }

    @Test @MainActor func captureTextRunFakeRoundTripsThroughImageTextWanted() async throws {
        let dir = Scratch("capture-roundtrip")
        let log = EventLog()
        let core = try Core(dataDirectory: dir.url, features: [.capture]) { log.record($0) }

        try core.testSetCaptureFake(Data([0x89, 0x50, 0x4E, 0x47]))
        let queryNo = try core.search("Copy Text from Screen")
        let block = try await log.block(queryNo)
        #expect(block.count >= 1)
        let row = try block.record(at: 0)
        #expect(row.iconKey == "capture.text")
        #expect(try core.rowItemKey(queryNo: queryNo, blockNo: block.blockNo, row: 0) == "commands:capture.text")
        let activate = try core.activate(queryNo: queryNo, blockNo: block.blockNo, row: 0)
        #expect(activate == .runProgram("capture:text"))

        let runID = try core.runProgram("capture:text")
        let req = try #require(
            await log.next { event -> ImageTextRequest? in
                if case .imageTextWanted(let req) = event { return req }
                return nil
            })
        #expect(req.purpose == .screenArea)
        #expect(req.requestID > 0)
        #expect(FileManager.default.fileExists(atPath: req.path))
        let done = try #require(
            await log.next { event -> ProgramDone? in
                if case .programDone(let d) = event, d.runID == runID { return d }
                return nil
            })
        #expect(done.outcome == .exited)
        #expect(done.exitCode == 0)
        #expect(done.plugin == UInt32(FLASH_PLUGIN_CAPTURE))

        let copyAction = try core.imageTextRecognized(
            requestID: req.requestID,
            status: .read,
            text: "  First \r\n\n Second  "
        )
        #expect(copyAction == .copyText("First\nSecond"))
        #expect(!FileManager.default.fileExists(atPath: req.path))

        try core.testSetCaptureFake(Data())
        let escRunID = try core.runProgram("capture:text")
        let escDone = try #require(
            await log.next { event -> ProgramDone? in
                if case .programDone(let d) = event, d.runID == escRunID { return d }
                return nil
            })
        #expect(escDone.outcome == .exited)
        #expect(escDone.exitCode == 1)
    }
}
