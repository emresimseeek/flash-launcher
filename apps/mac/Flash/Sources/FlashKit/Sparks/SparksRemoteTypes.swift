import Foundation

/// Paired remote Flash Sparks machine metadata (zero secrets stored here).
public struct SparksEnvironment: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var label: String
    public var os: String
    public var transport: String
    public var endpointUrl: String
    public var fingerprintHex: String
    public var status: String
    public var lastSeenAtMs: Int64?
    public var lastEventSeq: Int64
    public var remoteMaxPolicy: String
    public var autoConnect: Bool
    public var shareLocalSessions: Bool
    public var createdAtMs: Int64
    public var updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id, label, os, transport
        case endpointUrl = "endpoint_url"
        case fingerprintHex = "fingerprint_hex"
        case status
        case lastSeenAtMs = "last_seen_at_ms"
        case lastEventSeq = "last_event_seq"
        case remoteMaxPolicy = "remote_max_policy"
        case autoConnect = "auto_connect"
        case shareLocalSessions = "share_local_sessions"
        case createdAtMs = "created_at_ms"
        case updatedAtMs = "updated_at_ms"
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        label = try c.decode(String.self, forKey: .label)
        os = try c.decode(String.self, forKey: .os)
        transport = try c.decode(String.self, forKey: .transport)
        endpointUrl = try c.decode(String.self, forKey: .endpointUrl)
        fingerprintHex = try c.decode(String.self, forKey: .fingerprintHex)
        status = try c.decode(String.self, forKey: .status)
        lastSeenAtMs = try c.decodeIfPresent(Int64.self, forKey: .lastSeenAtMs)
        lastEventSeq = try c.decodeIfPresent(Int64.self, forKey: .lastEventSeq) ?? 0
        remoteMaxPolicy = try c.decodeIfPresent(String.self, forKey: .remoteMaxPolicy) ?? "workspace_auto"
        autoConnect = try c.decodeIfPresent(Bool.self, forKey: .autoConnect) ?? true
        shareLocalSessions = try c.decodeIfPresent(Bool.self, forKey: .shareLocalSessions) ?? false
        createdAtMs = try c.decodeIfPresent(Int64.self, forKey: .createdAtMs) ?? 0
        updatedAtMs = try c.decodeIfPresent(Int64.self, forKey: .updatedAtMs) ?? 0
    }

    public var isOnline: Bool { status == "online" }
    public var isOutboundReachable: Bool { !endpointUrl.isEmpty && status != "revoked" }
    public var fingerprintShort: String {
        String(fingerprintHex.prefix(SparksMetrics.fingerprintPrefixLength))
    }
}

/// Explicit mapping between a local project and its corresponding project on a paired remote host.
public struct SparksProjectLink: Codable, Equatable, Identifiable, Sendable {
    public var localProjectId: String
    public var environmentId: String
    public var remoteProjectId: String
    public var updatedAtMs: Int64

    public var id: String { "\(localProjectId):\(environmentId)" }

    enum CodingKeys: String, CodingKey {
        case localProjectId = "local_project_id"
        case environmentId = "environment_id"
        case remoteProjectId = "remote_project_id"
        case updatedAtMs = "updated_at_ms"
    }
}

/// Non-sensitive summary displayed on the Host's interactive Vaudenay visual SAS approval card.
public struct SparksPendingPairApproval: Codable, Equatable, Identifiable, Sendable {
    public var pairId: String
    public var clientEnvId: String
    public var clientName: String
    public var clientOs: String
    public var sasCode: String
    public var sasCode8: String
    public var expiresAtMs: Int64

    public var id: String { pairId }

    enum CodingKeys: String, CodingKey {
        case pairId = "pair_id"
        case clientEnvId = "client_env_id"
        case clientName = "client_name"
        case clientOs = "client_os"
        case sasCode = "sas_code"
        case sasCode8 = "sas_code_8"
        case expiresAtMs = "expires_at_ms"
    }
}

/// Live local Host daemon status returned by `env_host_status` / `env_host_start` / `env_host_stop`.
public struct SparksHostStatus: Codable, Equatable, Sendable {
    public var running: Bool
    public var daemonEnabled: Bool
    public var configuredPort: UInt16
    public var tailscalePort: UInt16
    public var localPort: UInt16?
    public var loopbackUrl: String?
    public var tailscaleHttpsUrl: String?
    public var environmentId: String?
    public var fingerprintHex: String?
    public var os: String
    public var hostName: String
    public var remotePolicyCeiling: String
    public var pendingPairApprovals: [SparksPendingPairApproval]

    enum CodingKeys: String, CodingKey {
        case running
        case daemonEnabled = "daemon_enabled"
        case configuredPort = "configured_port"
        case tailscalePort = "tailscale_port"
        case localPort = "local_port"
        case loopbackUrl = "loopback_url"
        case tailscaleHttpsUrl = "tailscale_https_url"
        case environmentId = "environment_id"
        case fingerprintHex = "fingerprint_hex"
        case os
        case hostName = "host_name"
        case remotePolicyCeiling = "remote_policy_ceiling"
        case pendingPairApprovals = "pending_pair_approvals"
    }
}

/// Discovered Tailscale peer returned by `env_tailscale_probe`.
public struct SparksTailscalePeer: Codable, Equatable, Identifiable, Sendable {
    public var hostname: String
    public var dnsName: String?
    public var os: String
    public var ipv4: String?
    public var online: Bool

    public var id: String { dnsName ?? ipv4 ?? hostname }

    enum CodingKeys: String, CodingKey {
        case hostname
        case dnsName = "dns_name"
        case os, ipv4, online
    }

    public func suggestedEndpoint(tailscalePort: UInt16) -> String? {
        if let dns = dnsName, !dns.isEmpty {
            return "https://\(dns):\(tailscalePort)"
        }
        if let ip = ipv4, !ip.isEmpty {
            return "http://\(ip):8139"
        }
        return nil
    }
}

/// Result of probing local Tailscale daemon status (`env_tailscale_probe`).
public struct SparksTailscaleStatus: Codable, Equatable, Sendable {
    public var cliFound: Bool
    public var running: Bool
    public var selfIpv4: String?
    public var selfDnsName: String?
    public var certDomains: [String]
    public var peers: [SparksTailscalePeer]

    enum CodingKeys: String, CodingKey {
        case cliFound = "cli_found"
        case running
        case selfIpv4 = "self_ipv4"
        case selfDnsName = "self_dns_name"
        case certDomains = "cert_domains"
        case peers
    }
}

/// Active `tailscale serve` verification info returned by `env_tailscale_serve_enable`.
public struct SparksTailscaleServeInfo: Codable, Equatable, Sendable {
    public var httpsUrl: String
    public var httpsPort: UInt16
    public var localPort: UInt16
    public var funnelEnabled: Bool

    enum CodingKeys: String, CodingKey {
        case httpsUrl = "https_url"
        case httpsPort = "https_port"
        case localPort = "local_port"
        case funnelEnabled = "funnel_enabled"
    }
}

/// Driver & policy capabilities advertised by either `"local"` or a paired remote machine.
public struct SparksEnvCapabilities: Codable, Equatable, Sendable {
    public var environmentId: String
    public var fingerprintHex: String
    public var os: String
    public var hostName: String
    public var protocolVersion: UInt32
    public var remotePolicyCeiling: String
    public var shareLocalSessions: Bool
    public var exposedProjectCount: Int
    public var sharedThreadCount: Int
    public var drivers: [SparksDriverInfo]

    enum CodingKeys: String, CodingKey {
        case environmentId = "environment_id"
        case fingerprintHex = "fingerprint_hex"
        case os
        case hostName = "host_name"
        case protocolVersion = "protocol_version"
        case remotePolicyCeiling = "remote_policy_ceiling"
        case shareLocalSessions = "share_local_sessions"
        case exposedProjectCount = "exposed_project_count"
        case sharedThreadCount = "shared_thread_count"
        case drivers
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        environmentId = try c.decodeIfPresent(String.self, forKey: .environmentId) ?? ""
        fingerprintHex = try c.decodeIfPresent(String.self, forKey: .fingerprintHex) ?? ""
        os = try c.decodeIfPresent(String.self, forKey: .os) ?? ""
        hostName = try c.decodeIfPresent(String.self, forKey: .hostName) ?? ""
        protocolVersion = try c.decodeIfPresent(UInt32.self, forKey: .protocolVersion) ?? 1
        remotePolicyCeiling = try c.decodeIfPresent(String.self, forKey: .remotePolicyCeiling) ?? "workspace_auto"
        shareLocalSessions = try c.decodeIfPresent(Bool.self, forKey: .shareLocalSessions) ?? false
        exposedProjectCount = try c.decodeIfPresent(Int.self, forKey: .exposedProjectCount) ?? 0
        sharedThreadCount = try c.decodeIfPresent(Int.self, forKey: .sharedThreadCount) ?? 0
        drivers = try c.decodeIfPresent([SparksDriverInfo].self, forKey: .drivers) ?? []
    }
}

/// Result returned by `env_sync_sessions`.
public struct SparksEnvSyncResult: Codable, Equatable, Sendable {
    public var environmentId: String
    public var shareLocalSessions: Bool
    public var syncedThreads: Int
    public var removedThreads: Int

    enum CodingKeys: String, CodingKey {
        case environmentId = "environment_id"
        case shareLocalSessions = "share_local_sessions"
        case syncedThreads = "synced_threads"
        case removedThreads = "removed_threads"
    }
}

/// Redacted summary of one `remote_exposed` project on a paired remote machine (zero paths).
public struct SparksRemoteProjectSummary: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var defaultBranch: String
    public var gitRemoteNorm: String
    public var worktreeMode: String
    public var defaultDriver: String
    public var defaultModel: String
    public var updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id, name
        case defaultBranch = "default_branch"
        case gitRemoteNorm = "git_remote_norm"
        case worktreeMode = "worktree_mode"
        case defaultDriver = "default_driver"
        case defaultModel = "default_model"
        case updatedAtMs = "updated_at_ms"
    }
}

/// Reply returned by `env_pair_begin` showing the 6-digit visual SAS code to compare with Host.
public struct SparksPairBeginResult: Codable, Equatable, Sendable {
    public var pairId: String
    public var state: String
    public var sasCode: String
    public var sasCode8: String
    public var hostName: String
    public var hostOs: String
    public var hostFingerprintHex: String

    enum CodingKeys: String, CodingKey {
        case pairId = "pair_id"
        case state
        case sasCode = "sas_code"
        case sasCode8 = "sas_code_8"
        case hostName = "host_name"
        case hostOs = "host_os"
        case hostFingerprintHex = "host_fingerprint_hex"
    }
}

/// Reply returned by `env_pair_poll`.
public struct SparksPairPollResult: Codable, Equatable, Sendable {
    public var pairId: String
    public var state: String
    public var environment: SparksEnvironment?

    enum CodingKeys: String, CodingKey {
        case pairId = "pair_id"
        case state
        case environment
    }
}

/// One-time `flash-link://` bundle returned by `env_pair_flash_link`.
public struct SparksFlashLinkResult: Codable, Equatable, Sendable {
    public var flashLink: String
    public var endpointUrl: String
    public var hostFingerprintHex: String
    public var expiresAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case flashLink = "flash_link"
        case endpointUrl = "endpoint_url"
        case hostFingerprintHex = "host_fingerprint_hex"
        case expiresAtMs = "expires_at_ms"
    }
}

/// Result returned by `env_ping`.
public struct SparksPingResult: Codable, Equatable, Sendable {
    public var ok: Bool
    public var latencyMs: UInt64
    public var capabilities: SparksEnvCapabilities?
    public var error: String?

    enum CodingKeys: String, CodingKey {
        case ok
        case latencyMs = "latency_ms"
        case capabilities
        case error
    }
}

/// Result returned by `thread_handoff`.
public struct SparksHandoffResult: Codable, Equatable, Sendable {
    public var sourceThread: SparksThread?
    public var targetThread: SparksThread
    public var targetEnvironmentLabel: String
    public var run: SparksRun?

    enum CodingKeys: String, CodingKey {
        case sourceThread = "source_thread"
        case targetThread = "target_thread"
        case targetEnvironmentLabel = "target_environment_label"
        case run
    }
}
