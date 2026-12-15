#!/usr/bin/env swift
import Darwin
import Foundation

// Deterministic, headless macOS .DS_Store writer for Flash DMG volumes.
// Zero Finder / AppleScript / GUI dependency: works identically locally and on headless CI runners.
// Usage: write-dmg-dsstore.swift <volume-mount-dir> <app-bundle-name>

guard CommandLine.arguments.count >= 3 else {
    fputs("Usage: write-dmg-dsstore.swift <volume-mount-dir> <app-bundle-name>\n", stderr)
    exit(2)
}

let mountDir = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let appBundleName = CommandLine.arguments[2]
let bgDirURL = mountDir.appendingPathComponent(".background", isDirectory: true)
let bgFileURL = bgDirURL.appendingPathComponent("background.tiff")
let dsStoreURL = mountDir.appendingPathComponent(".DS_Store")

struct DSRecord {
    let filename: String
    let structID: String  // 4 ASCII bytes
    let dataType: String  // "blob" | "long" | "type"
    let payload: Data
}

extension Data {
    mutating func appendBE(_ value: UInt64) {
        var big = value.bigEndian
        Swift.withUnsafeBytes(of: &big) { append(contentsOf: $0) }
    }

    mutating func appendBE(_ value: UInt32) {
        var big = value.bigEndian
        Swift.withUnsafeBytes(of: &big) { append(contentsOf: $0) }
    }

    mutating func appendBE(_ value: UInt16) {
        var big = value.bigEndian
        Swift.withUnsafeBytes(of: &big) { append(contentsOf: $0) }
    }

    mutating func appendBE(_ value: Int16) {
        var big = value.bigEndian
        Swift.withUnsafeBytes(of: &big) { append(contentsOf: $0) }
    }

    mutating func appendASCII(_ string: String) {
        append(contentsOf: string.utf8)
    }
}

func makeBinaryPlist(_ object: Any) throws -> Data {
    try PropertyListSerialization.data(fromPropertyList: object, format: .binary, options: 0)
}

func makeIloc(x: UInt32, y: UInt32) -> Data {
    var data = Data(capacity: 16)
    data.appendBE(x)
    data.appendBE(y)
    data.appendBE(UInt32(0xFFFF_FFFF))
    data.appendBE(UInt32(0xFFFF_0000))
    return data
}

func makeU32(_ value: UInt32) -> Data {
    var data = Data(capacity: 4)
    data.appendBE(value)
    return data
}

func hfsTimestamp(from date: Date?) -> UInt32 {
    // HFS+ epoch is 1904-01-01 00:00:00 UTC (2,082,844,800 s before Unix epoch).
    let unix = Int64((date ?? Date()).timeIntervalSince1970)
    let mac = unix + 2_082_844_800
    return UInt32(clamping: max(0, mac))
}

func statInode(_ url: URL) -> UInt32 {
    var st = stat()
    guard lstat(url.path, &st) == 0 else { return 0 }
    return UInt32(truncatingIfNeeded: st.st_ino)
}

// Encodes a Carbon Alias Record v2 (`alis`) pointing to `.background/background.tiff` on the DMG
// volume. Finder's `icvp.backgroundImageAlias` requires a legacy Alias v2 record (NOT `URL.bookmarkData`
// `book` blobs) and intentionally omits tag 20 so no build-machine disk/path metadata leaks into the DMG.
func makeCarbonAliasV2(mountDir: URL, bgDirURL: URL, bgFileURL: URL) throws -> Data {
    let volVals = try mountDir.resourceValues(forKeys: [.volumeNameKey, .volumeCreationDateKey])
    let fileVals = try bgFileURL.resourceValues(forKeys: [.creationDateKey])

    let volName = volVals.volumeName ?? mountDir.lastPathComponent
    let volCreated = hfsTimestamp(from: volVals.volumeCreationDate)
    let fileCreated = hfsTimestamp(from: fileVals.creationDate)
    let parentDirName = bgDirURL.lastPathComponent
    let fileName = bgFileURL.lastPathComponent
    let parentCNID = statInode(bgDirURL)
    let fileCNID = statInode(bgFileURL)

    var data = Data()
    data.appendBE(UInt32(0))  // app info
    data.appendBE(UInt16(0))  // record size placeholder (patched once encoded)
    data.appendBE(UInt16(2))  // alias version 2
    data.appendBE(UInt16(0))  // kind = file (0)

    // Volume name (Pascal string in 28-byte fixed slot: 1 length byte + 27 payload bytes)
    let volNameBytes = Array(volName.utf8.prefix(27))
    data.append(UInt8(volNameBytes.count))
    data.append(contentsOf: volNameBytes)
    data.append(Data(count: 27 - volNameBytes.count))

    data.appendBE(volCreated)
    data.appendASCII("H+")  // HFS+ filesystem signature
    data.appendBE(UInt16(5))  // disk type = other / disk image
    data.appendBE(parentCNID)

    // Filename (Pascal string in 64-byte fixed slot: 1 length byte + 63 payload bytes)
    let fileNameBytes = Array(fileName.utf8.prefix(63))
    data.append(UInt8(fileNameBytes.count))
    data.append(contentsOf: fileNameBytes)
    data.append(Data(count: 63 - fileNameBytes.count))

    data.appendBE(fileCNID)
    data.appendBE(fileCreated)
    data.appendBE(UInt32(0))  // file type
    data.appendBE(UInt32(0))  // file creator
    data.appendBE(Int16(-1))  // nlvlFrom
    data.appendBE(Int16(-1))  // nlvlTo
    data.appendBE(UInt32(0x0000_0D02))  // volume attributes
    data.appendBE(UInt16(0))  // volume filesystem ID
    data.append(Data(count: 10))  // reserved

    func appendTag(_ tag: Int16, _ payload: Data) {
        data.appendBE(tag)
        data.appendBE(UInt16(payload.count))
        data.append(payload)
        if payload.count % 2 == 1 {
            data.append(UInt8(0))
        }
    }

    // Tag 0: parent directory name
    appendTag(0, Data(parentDirName.utf8))
    // Tag 16: volume creation date (1/65536 s since 1904)
    var volDate64 = Data(capacity: 8)
    volDate64.appendBE(UInt64(volCreated) << 16)
    appendTag(16, volDate64)
    // Tag 17: file creation date (1/65536 s since 1904)
    var fileDate64 = Data(capacity: 8)
    fileDate64.appendBE(UInt64(fileCreated) << 16)
    appendTag(17, fileDate64)
    // Tag 1: CNID path from parent up to (excluding) volume root
    appendTag(1, makeU32(parentCNID))
    // Tag 2: Carbon colon-delimited path
    appendTag(2, Data("\(volName):\(parentDirName):\(fileName)".utf8))
    // Tag 14: UTF-16BE filename
    var utf16File = Data()
    let fileUnits = Array(fileName.utf16)
    utf16File.appendBE(UInt16(fileUnits.count))
    for unit in fileUnits {
        utf16File.appendBE(unit)
    }
    appendTag(14, utf16File)
    // Tag 15: UTF-16BE volume name
    var utf16Vol = Data()
    let volUnits = Array(volName.utf16)
    utf16Vol.appendBE(UInt16(volUnits.count))
    for unit in volUnits {
        utf16Vol.appendBE(unit)
    }
    appendTag(15, utf16Vol)
    // Tag 18: POSIX path relative to volume root
    appendTag(18, Data("/\(parentDirName)/\(fileName)".utf8))
    // Tag 19: Volume mount path
    appendTag(19, Data("/Volumes/\(volName)".utf8))
    // End-of-record marker
    appendTag(-1, Data())

    var totalLen = UInt16(data.count).bigEndian
    Swift.withUnsafeBytes(of: &totalLen) { data.replaceSubrange(4..<6, with: $0) }
    return data
}

// 1. Build Finder window settings (`bwsp`) and icon view options (`icvp`) with Carbon Alias v2
let bwspPlist = try makeBinaryPlist([
    "ContainerShowSidebar": false,
    "ShowPathbar": false,
    "ShowSidebar": false,
    "ShowStatusBar": false,
    "ShowTabView": false,
    "ShowToolbar": false,
    "WindowBounds": "{{220, 260}, {600, 408}}",
])

var icvpDict: [String: Any] = [
    "arrangeBy": "none",
    "backgroundColorRed": 0.0431,
    "backgroundColorGreen": 0.0431,
    "backgroundColorBlue": 0.0431,
    "gridOffsetX": 0.0,
    "gridOffsetY": 0.0,
    "gridSpacing": 100.0,
    "iconSize": 128.0,
    "labelOnBottom": true,
    "showIconPreview": true,
    "showItemInfo": false,
    "textSize": 13.0,
    "viewOptionsVersion": 1,
]

if FileManager.default.fileExists(atPath: bgFileURL.path) {
    let alias = try makeCarbonAliasV2(mountDir: mountDir, bgDirURL: bgDirURL, bgFileURL: bgFileURL)
    icvpDict["backgroundType"] = 2
    icvpDict["backgroundImageAlias"] = alias
} else {
    icvpDict["backgroundType"] = 1
}
let icvpPlist = try makeBinaryPlist(icvpDict)

// 2. Assemble records sorted by (case-insensitive UTF-16 filename, structID)
var records: [DSRecord] = [
    DSRecord(filename: ".", structID: "bwsp", dataType: "blob", payload: bwspPlist),
    DSRecord(filename: ".", structID: "icvp", dataType: "blob", payload: icvpPlist),
    DSRecord(filename: ".", structID: "vSrn", dataType: "long", payload: makeU32(1)),
    DSRecord(filename: ".", structID: "vstl", dataType: "type", payload: Data("icnv".utf8)),
    DSRecord(filename: "Applications", structID: "Iloc", dataType: "blob", payload: makeIloc(x: 428, y: 224)),
    DSRecord(filename: appBundleName, structID: "Iloc", dataType: "blob", payload: makeIloc(x: 172, y: 224)),
]

records.sort { lhs, rhs in
    let lName = lhs.filename.lowercased()
    let rName = rhs.filename.lowercased()
    if lName != rName {
        return lName.utf16.lexicographicallyPrecedes(rName.utf16)
    }
    return lhs.structID < rhs.structID
}

// 3. Encode the single leaf B-tree node (Block 2)
var leafNode = Data()
leafNode.appendBE(UInt32(0))  // nextNode = 0 (leaf)
leafNode.appendBE(UInt32(records.count))
for rec in records {
    let utf16 = Array(rec.filename.utf16)
    leafNode.appendBE(UInt32(utf16.count))
    for unit in utf16 {
        leafNode.appendBE(unit)
    }
    leafNode.appendASCII(rec.structID)
    leafNode.appendASCII(rec.dataType)
    if rec.dataType == "blob" {
        leafNode.appendBE(UInt32(rec.payload.count))
    }
    leafNode.append(rec.payload)
}

// Size leaf block as a power of two (minimum 4096 bytes = order 12, or 8192 = order 13)
var leafOrder: UInt32 = 12
while (1 << leafOrder) < leafNode.count {
    leafOrder += 1
}
let leafSize = 1 << Int(leafOrder)
let leafOffset: UInt32 = 1 << leafOrder  // naturally aligned at >= 0x2000 when order >= 13, or 0x2000 for order 12
let actualLeafOffset: UInt32 = max(0x2000, leafOffset)
let totalAllocatorBytes = Int(actualLeafOffset) + leafSize

// 4. Encode DSDB superblock (Block 1, offset 0x0020, size 32 = order 5)
var dsdbBlock = Data()
dsdbBlock.appendBE(UInt32(2))  // rootNodeBlock = Block 2
dsdbBlock.appendBE(UInt32(0))  // internalLevels = 0
dsdbBlock.appendBE(UInt32(records.count))
dsdbBlock.appendBE(UInt32(1))  // nodeCount = 1
dsdbBlock.appendBE(UInt32(0x1000))  // pageSize = 4096

// 5. Encode Root Allocator Directory (Block 0, offset 0x1000, size 2048 = order 11)
let rootOffset: UInt32 = 0x1000
let rootOrder: UInt32 = 11
let rootSize: UInt32 = 1 << rootOrder
let dsdbOffset: UInt32 = 0x0020
let dsdbOrder: UInt32 = 5

var rootBlock = Data()
rootBlock.appendBE(UInt32(3))  // 3 allocated blocks: 0 (root), 1 (DSDB), 2 (leaf)
rootBlock.appendBE(UInt32(0))  // unknown
rootBlock.appendBE(rootOffset | rootOrder)
rootBlock.appendBE(dsdbOffset | dsdbOrder)
rootBlock.appendBE(actualLeafOffset | leafOrder)
for _ in 3..<256 {
    rootBlock.appendBE(UInt32(0))
}
// TOC: 1 entry ("DSDB" -> block 1)
rootBlock.appendBE(UInt32(1))
rootBlock.append(UInt8(4))
rootBlock.appendASCII("DSDB")
rootBlock.appendBE(UInt32(1))

// Free lists (32 orders: 0..31) — exact buddy decomposition of free holes in [0, totalAllocatorBytes)
var freeByOrder: [[UInt32]] = Array(repeating: [], count: 32)
// Hole [0x0040, 0x1000) -> 0x40(6), 0x80(7), 0x100(8), 0x200(9), 0x400(10), 0x800(11)
freeByOrder[6].append(0x0040)
freeByOrder[7].append(0x0080)
freeByOrder[8].append(0x0100)
freeByOrder[9].append(0x0200)
freeByOrder[10].append(0x0400)
freeByOrder[11].append(0x0800)
// Hole [0x1800, 0x2000) -> 0x1800(11)
freeByOrder[11].append(0x1800)
if actualLeafOffset == 0x2000 && leafOrder == 12 {
    freeByOrder[12].append(0x3000)
}
for order in 0..<32 {
    let list = freeByOrder[order]
    rootBlock.appendBE(UInt32(list.count))
    for off in list {
        rootBlock.appendBE(off)
    }
}

guard rootBlock.count <= Int(rootSize) else {
    fputs("write-dmg-dsstore: root directory overflow\n", stderr)
    exit(1)
}

// 6. Assemble complete .DS_Store file (4-byte alignment prefix + buddy allocator image)
var file = Data(count: 4 + totalAllocatorBytes)
// Leading 0x00000001 alignment word
file.replaceSubrange(0..<4, with: makeU32(1))

// Bud1 header at allocator offset 0 (file offset 4)
var budHeader = Data(capacity: 32)
budHeader.appendASCII("Bud1")
budHeader.appendBE(rootOffset)
budHeader.appendBE(rootSize)
budHeader.appendBE(rootOffset)
budHeader.append(Data(count: 16))
file.replaceSubrange(4..<36, with: budHeader)

// Block 1: DSDB at allocator offset 0x0020 (file offset 36)
let dsdbStart = 4 + Int(dsdbOffset)
file.replaceSubrange(dsdbStart..<(dsdbStart + dsdbBlock.count), with: dsdbBlock)

// Block 0: Root allocator at allocator offset 0x1000 (file offset 4100)
let rootStart = 4 + Int(rootOffset)
file.replaceSubrange(rootStart..<(rootStart + rootBlock.count), with: rootBlock)

// Block 2: Leaf B-tree node at allocator offset actualLeafOffset
let leafStart = 4 + Int(actualLeafOffset)
file.replaceSubrange(leafStart..<(leafStart + leafNode.count), with: leafNode)

try file.write(to: dsStoreURL)
