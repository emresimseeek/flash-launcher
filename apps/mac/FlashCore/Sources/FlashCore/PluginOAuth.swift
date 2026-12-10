import CFlash
import Foundation

/// Lifecycle state of a plugin OAuth grant; same numbers as `FlashOAuthState`.
public enum OAuthState: UInt32, Sendable, Equatable {
    case signedOut = 0
    case starting = 1
    case inBrowser = 2
    case codeShown = 3
    case finishing = 4
    case signedIn = 5
    case signingOut = 6

    /// Maps an unknown wire value to `.signedOut`.
    public init(wireValue: UInt32) {
        self = OAuthState(rawValue: wireValue) ?? .signedOut
    }
}

/// Why the last OAuth operation failed or sign-in is needed; same numbers as `FlashOAuthReason`.
public enum OAuthReason: UInt32, Sendable, Equatable {
    case none = 0
    case offline = 1
    case proxy = 2
    case proxyAutoUnsupported = 3
    case tls = 4
    case declined = 5
    case timedOut = 6
    case codeExpired = 7
    case expired = 8
    case scopesChanged = 9
    case clientIdChanged = 10
    case clientIdMissing = 11
    case portInUse = 12
    case provider = 13
    case server = 14
    case rateLimited = 15
    case secretStore = 16
    case unavailable = 17
    case adminConsent = 18

    /// Maps an unknown wire value to `.server`.
    public init(wireValue: UInt32) {
        self = OAuthReason(rawValue: wireValue) ?? .server
    }
}

/// Flags on `OAuthGrantRecord`; same bits as `FLASH_OAUTH_FLAG_*`.
public struct OAuthFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let developmentRegistration = OAuthFlags(
        rawValue: UInt32(FLASH_OAUTH_FLAG_DEVELOPMENT_REGISTRATION)
    )
    public static let throughFlashServer = OAuthFlags(
        rawValue: UInt32(FLASH_OAUTH_FLAG_THROUGH_FLASH_SERVER)
    )
    public static let userClientId = OAuthFlags(
        rawValue: UInt32(FLASH_OAUTH_FLAG_USER_CLIENT_ID)
    )
    public static let deviceFlow = OAuthFlags(
        rawValue: UInt32(FLASH_OAUTH_FLAG_DEVICE_FLOW)
    )
    public static let scopesPartial = OAuthFlags(
        rawValue: UInt32(FLASH_OAUTH_FLAG_SCOPES_PARTIAL)
    )
    public static let revokeUnreached = OAuthFlags(
        rawValue: UInt32(FLASH_OAUTH_FLAG_REVOKE_UNREACHED)
    )
}

/// Snapshot of a plugin's OAuth grant returned by `Core.pluginOAuth(plugin:)`.
public struct OAuthGrantRecord: Sendable, Equatable {
    public let state: OAuthState
    public let reason: OAuthReason
    public let flags: OAuthFlags
    public let hostStatus: Int32
    public let signedInAt: Int64
    public let codeExpiresAt: Int64
    public let providerName: String
    public let openURL: String
    public let shownURI: String
    public let userCode: String
    public let setupRedirectURI: String
    public let manageURL: String

    public init(
        state: OAuthState = .signedOut,
        reason: OAuthReason = .none,
        flags: OAuthFlags = [],
        hostStatus: Int32 = 0,
        signedInAt: Int64 = 0,
        codeExpiresAt: Int64 = 0,
        providerName: String = "",
        openURL: String = "",
        shownURI: String = "",
        userCode: String = "",
        setupRedirectURI: String = "",
        manageURL: String = ""
    ) {
        self.state = state
        self.reason = reason
        self.flags = flags
        self.hostStatus = hostStatus
        self.signedInAt = signedInAt
        self.codeExpiresAt = codeExpiresAt
        self.providerName = providerName
        self.openURL = openURL
        self.shownURI = shownURI
        self.userCode = userCode
        self.setupRedirectURI = setupRedirectURI
        self.manageURL = manageURL
    }
}

extension Core {
    /// Reads the current OAuth grant snapshot for `plugin`. Lock-free and safe on the UI thread.
    public func pluginOAuth(plugin: String) throws(FlashError) -> OAuthGrantRecord {
        var id = plugin
        var block: UnsafeMutablePointer<FlashListHeader>?
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_plugin_oauth_get(handle, bytes.baseAddress, bytes.count, &block, $0)
            }
        }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_PLUGIN_OAUTH.rawValue,
            minimumRecordSize: MemoryLayout<FlashOAuthGrantRecord>.size
        ) { (list) throws(FlashError) in
            guard list.count > 0 else {
                return OAuthGrantRecord()
            }
            let raw = list.record(0, as: FlashOAuthGrantRecord.self)
            return OAuthGrantRecord(
                state: OAuthState(wireValue: raw.state),
                reason: OAuthReason(wireValue: raw.reason),
                flags: OAuthFlags(rawValue: raw.flags),
                hostStatus: raw.host_status,
                signedInAt: raw.signed_in_at,
                codeExpiresAt: raw.code_expires_at,
                providerName: try list.text(raw.provider_name),
                openURL: try list.text(raw.open_url),
                shownURI: try list.text(raw.shown_uri),
                userCode: try list.text(raw.user_code),
                setupRedirectURI: try list.text(raw.setup_redirect_uri),
                manageURL: try list.text(raw.manage_url)
            )
        }
    }

    /// Queues an OAuth sign-in for `plugin` without blocking.
    public func signInPlugin(_ plugin: String) throws(FlashError) {
        var id = plugin
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_oauth_sign_in(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Cancels an in-flight OAuth sign-in or removes the stored grant for `plugin`.
    public func signOutPlugin(_ plugin: String) throws(FlashError) {
        var id = plugin
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_plugin_oauth_sign_out(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Test / timing-mode hook: redirects OAuth endpoints to `base` (empty restores defaults).
    public func testSetOAuthSource(_ base: String) throws(FlashError) {
        var value = base
        try value.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_test_set_oauth_source(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }
}
