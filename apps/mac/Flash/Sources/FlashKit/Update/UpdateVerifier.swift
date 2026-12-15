import CryptoKit
import Foundation
import Security

/// Errors thrown by the OS security gate or atomic app swap.
public enum UpdateVerificationError: Error, Equatable, Sendable {
    case checksumMismatch
    case mountFailed(String)
    case missingAppBundle(String)
    case codesignFailed(String)
    case teamIDMismatch(found: String, expected: String)
    case bundleIDMismatch(found: String, expected: String)
    case channelMismatch(found: String, expected: String)
    case gatekeeperFailed(String)
    case stagingFailed(String)
    case installFailed(String)

    public var userMessage: String {
        switch self {
        case .checksumMismatch: "Update checksum verification failed."
        case .mountFailed: "Could not open downloaded installer image."
        case .missingAppBundle(let name): "Installer did not contain \(name)."
        case .codesignFailed: "Update code signature verification failed."
        case .teamIDMismatch: "Update signing team does not match Flash."
        case .bundleIDMismatch: "Update bundle identifier does not match."
        case .channelMismatch: "Update channel does not match the selected update track."
        case .gatekeeperFailed: "macOS Gatekeeper rejected the update."
        case .stagingFailed: "Could not stage verified update."
        case .installFailed(let reason): reason
        }
    }
}

/// Verifies a downloaded DMG end-to-end and stages the verified `.app` bundle on disk.
public protocol UpdateVerifying: Sendable {
    func verifyAndStage(
        dmgURL: URL,
        expectedSHA256: String,
        expectedChannel: AppReleaseChannel,
        expectedTeamID: String,
        workingDir: URL
    ) throws -> URL
}

/// Atomically swaps the running `.app` bundle with a verified staged `.app` and relaunches.
public protocol UpdateInstalling: Sendable {
    func replaceBundle(currentBundleURL: URL, with stagedAppURL: URL) throws
}

/// Production verifier implementing all 5 OS security checks:
/// 1. Streaming SHA-256 == `SHA256SUMS.txt`
/// 2. `hdiutil attach -nobrowse -readonly -plist`
/// 3. `codesign --verify --deep --strict` + `TeamIdentifier` + `Identifier`
/// 4. `Info.plist` `FlashReleaseChannel` & `CFBundleIdentifier` match
/// 5. `spctl -a -vv -t exec` Gatekeeper check
public struct SystemUpdateVerifier: UpdateVerifying {
    private let runGatekeeper: Bool

    public init(runGatekeeper: Bool = true) {
        self.runGatekeeper = runGatekeeper
    }

    public func verifyAndStage(
        dmgURL: URL,
        expectedSHA256: String,
        expectedChannel: AppReleaseChannel,
        expectedTeamID: String,
        workingDir: URL
    ) throws -> URL {
        let actualHash = try Self.sha256Hex(of: dmgURL)
        guard actualHash == expectedSHA256.lowercased() else {
            throw UpdateVerificationError.checksumMismatch
        }

        let mountPoint = try mountDMG(dmgURL)
        defer { detachDMG(mountPoint) }

        let expectedAppName = expectedChannel.expectedAppBundleName
        let mountedApp = mountPoint.appending(path: expectedAppName)
        guard FileManager.default.fileExists(atPath: mountedApp.path(percentEncoded: false)) else {
            throw UpdateVerificationError.missingAppBundle(expectedAppName)
        }

        try verifyCodeSignature(
            appURL: mountedApp,
            expectedTeamID: expectedTeamID,
            expectedBundleID: expectedChannel.expectedBundleIdentifier)
        try Self.verifyBundlePlist(appURL: mountedApp, expectedChannel: expectedChannel)
        if runGatekeeper {
            try verifyGatekeeper(appURL: mountedApp)
        }

        let stagedApp = workingDir.appending(path: expectedAppName)
        do {
            if FileManager.default.fileExists(atPath: stagedApp.path(percentEncoded: false)) {
                try FileManager.default.removeItem(at: stagedApp)
            }
            try FileManager.default.copyItem(at: mountedApp, to: stagedApp)
        } catch {
            throw UpdateVerificationError.stagingFailed(error.localizedDescription)
        }
        return stagedApp
    }

    public static func sha256Hex(of fileURL: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: fileURL)
        defer { try? handle.close() }
        var hasher = SHA256()
        while true {
            let chunk = try handle.read(upToCount: 65_536) ?? Data()
            if chunk.isEmpty { break }
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    private func mountDMG(_ dmgURL: URL) throws -> URL {
        let out = try runTool(
            "/usr/bin/hdiutil",
            ["attach", "-nobrowse", "-readonly", "-plist", dmgURL.path(percentEncoded: false)])
        guard out.status == 0 else {
            throw UpdateVerificationError.mountFailed(out.stderr)
        }
        guard
            let plist = try? PropertyListSerialization.propertyList(from: out.stdoutData, format: nil)
                as? [String: Any],
            let entities = plist["system-entities"] as? [[String: Any]],
            let mountPath = entities.compactMap({ $0["mount-point"] as? String }).first
        else {
            throw UpdateVerificationError.mountFailed("no mount point in hdiutil plist")
        }
        return URL(filePath: mountPath)
    }

    private func detachDMG(_ mountPoint: URL) {
        _ = try? runTool("/usr/bin/hdiutil", ["detach", "-force", mountPoint.path(percentEncoded: false)])
    }

    private func verifyCodeSignature(appURL: URL, expectedTeamID: String, expectedBundleID: String) throws {
        try Self.verifyStaticCodeSignature(
            appURL: appURL,
            expectedTeamID: expectedTeamID,
            expectedBundleID: expectedBundleID)
    }

    /// Validates `appURL` directly through macOS Security.framework (`SecStaticCode`) instead of
    /// parsing `codesign -dv` text output, verifying nested code, strict seal, Team ID, and Bundle ID.
    static func verifyStaticCodeSignature(
        appURL: URL,
        expectedTeamID: String,
        expectedBundleID: String
    ) throws {
        let identity = try readStaticCodeIdentity(appURL: appURL, strictValidate: true)
        guard identity.teamID == expectedTeamID else {
            throw UpdateVerificationError.teamIDMismatch(found: identity.teamID, expected: expectedTeamID)
        }
        guard identity.bundleID == expectedBundleID else {
            throw UpdateVerificationError.bundleIDMismatch(found: identity.bundleID, expected: expectedBundleID)
        }
    }

    static func readStaticCodeIdentity(
        appURL: URL,
        strictValidate: Bool
    ) throws -> (teamID: String, bundleID: String) {
        var staticCode: SecStaticCode?
        let createStatus = SecStaticCodeCreateWithPath(appURL as CFURL, [], &staticCode)
        guard createStatus == errSecSuccess, let code = staticCode else {
            throw UpdateVerificationError.codesignFailed("SecStaticCodeCreateWithPath failed (\(createStatus))")
        }
        if strictValidate {
            let flags = SecCSFlags(
                rawValue: kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate)
            let validStatus = SecStaticCodeCheckValidity(code, flags, nil)
            guard validStatus == errSecSuccess else {
                throw UpdateVerificationError.codesignFailed("SecStaticCodeCheckValidity failed (\(validStatus))")
            }
        }
        var infoRef: CFDictionary?
        let infoStatus = SecCodeCopySigningInformation(
            code, SecCSFlags(rawValue: kSecCSSigningInformation), &infoRef)
        guard infoStatus == errSecSuccess, let info = infoRef as? [String: Any] else {
            throw UpdateVerificationError.codesignFailed("SecCodeCopySigningInformation failed (\(infoStatus))")
        }
        let teamID = (info[kSecCodeInfoTeamIdentifier as String] as? String) ?? ""
        let bundleID = (info[kSecCodeInfoIdentifier as String] as? String) ?? ""
        return (teamID, bundleID)
    }

    static func verifyBundlePlist(appURL: URL, expectedChannel: AppReleaseChannel) throws {
        let plistURL = appURL.appending(path: "Contents/Info.plist")
        guard let data = try? Data(contentsOf: plistURL),
            let dict = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
        else {
            throw UpdateVerificationError.stagingFailed("missing or unreadable Info.plist")
        }
        let channel = (dict[AppReleaseChannel.plistKey] as? String)?.lowercased() ?? ""
        guard channel == expectedChannel.rawValue else {
            throw UpdateVerificationError.channelMismatch(found: channel, expected: expectedChannel.rawValue)
        }
        let bundleID = (dict["CFBundleIdentifier"] as? String) ?? ""
        guard bundleID == expectedChannel.expectedBundleIdentifier else {
            throw UpdateVerificationError.bundleIDMismatch(
                found: bundleID, expected: expectedChannel.expectedBundleIdentifier)
        }
    }

    private func verifyGatekeeper(appURL: URL) throws {
        let out = try runTool("/usr/sbin/spctl", ["-a", "-vv", "-t", "exec", appURL.path(percentEncoded: false)])
        guard out.status == 0 else {
            throw UpdateVerificationError.gatekeeperFailed(out.stderr)
        }
    }

    static func extractKey(_ key: String, from output: String) -> String? {
        let prefix = "\(key)="
        for line in output.split(whereSeparator: \.isNewline) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix(prefix) {
                return String(trimmed.dropFirst(prefix.count))
            }
        }
        return nil
    }

    private struct ToolOutput {
        let status: Int32
        let stdoutData: Data
        let stdout: String
        let stderr: String
    }

    private func runTool(_ executable: String, _ arguments: [String]) throws -> ToolOutput {
        let proc = Process()
        proc.executableURL = URL(filePath: executable)
        proc.arguments = arguments
        let outPipe = Pipe()
        let errPipe = Pipe()
        proc.standardOutput = outPipe
        proc.standardError = errPipe
        try proc.run()
        let outData = outPipe.fileHandleForReading.readDataToEndOfFile()
        let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
        proc.waitUntilExit()
        return ToolOutput(
            status: proc.terminationStatus,
            stdoutData: outData,
            stdout: String(decoding: outData, as: UTF8.self),
            stderr: String(decoding: errData, as: UTF8.self))
    }
}

/// Performs an atomic APFS/HFS+ swap on the same parent directory using `FileManager.replaceItemAt`.
public struct SystemUpdateInstaller: UpdateInstalling {
    public init() {}

    public func replaceBundle(currentBundleURL: URL, with stagedAppURL: URL) throws {
        guard currentBundleURL.pathExtension == "app" else {
            throw UpdateVerificationError.installFailed("Flash must be installed in Applications to auto-update.")
        }
        let parent = currentBundleURL.deletingLastPathComponent()
        guard FileManager.default.isWritableFile(atPath: parent.path(percentEncoded: false)) else {
            throw UpdateVerificationError.installFailed(
                "Move Flash to Applications (writable folder) to install updates automatically.")
        }
        let sameVolumeStage = parent.appending(path: ".Flash-update-\(UUID().uuidString).app")
        do {
            try FileManager.default.copyItem(at: stagedAppURL, to: sameVolumeStage)
            // Re-verify the copied staged bundle immediately before swap to prevent TOCTOU
            // tampering while the update waited in the temporary directory.
            if let currentIdentity = try? SystemUpdateVerifier.readStaticCodeIdentity(
                appURL: currentBundleURL, strictValidate: false),
                !currentIdentity.teamID.isEmpty, !currentIdentity.bundleID.isEmpty
            {
                try SystemUpdateVerifier.verifyStaticCodeSignature(
                    appURL: sameVolumeStage,
                    expectedTeamID: currentIdentity.teamID,
                    expectedBundleID: currentIdentity.bundleID)
            }
            _ = try FileManager.default.replaceItemAt(
                currentBundleURL,
                withItemAt: sameVolumeStage,
                backupItemName: nil,
                options: .usingNewMetadataOnly)
        } catch let verifyError as UpdateVerificationError {
            try? FileManager.default.removeItem(at: sameVolumeStage)
            throw verifyError
        } catch {
            try? FileManager.default.removeItem(at: sameVolumeStage)
            throw UpdateVerificationError.installFailed("Could not replace app bundle: \(error.localizedDescription)")
        }
    }
}
