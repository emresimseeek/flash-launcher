import CFlash
import Foundation

/// One running process passed to `Core.setProcesses(_:)`.
public struct ProcessRecord: Sendable, Equatable {
    public let pid: UInt32
    public let startUs: UInt64
    public let footprintBytes: UInt64
    public let name: String
    public let iconKey: String
    public let ports: [UInt16]

    public init(
        pid: UInt32,
        startUs: UInt64,
        footprintBytes: UInt64,
        name: String,
        iconKey: String = "",
        ports: [UInt16] = []
    ) {
        self.pid = pid
        self.startUs = startUs
        self.footprintBytes = footprintBytes
        self.name = name
        self.iconKey = iconKey
        self.ports = ports
    }
}

/// How an audio device connects to the machine (`FlashAudioTransport`).
public enum AudioTransport: UInt32, Sendable, Equatable {
    case unknown = 0
    case builtIn = 1
    case usb = 2
    case bluetooth = 3
    case airPlay = 4
    case display = 5
    case virtual = 6
    case aggregate = 7
    case other = 8
}

/// Direction bitmask for an audio device (`FLASH_AUDIO_DIRECTION_*`).
public struct AudioDirections: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let output = AudioDirections(rawValue: UInt32(FLASH_AUDIO_DIRECTION_OUTPUT))
    public static let input = AudioDirections(rawValue: UInt32(FLASH_AUDIO_DIRECTION_INPUT))
}

/// Default-device flags for an audio device (`FLASH_AUDIO_DEVICE_FLAG_*`).
public struct AudioDeviceFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let defaultOutput = AudioDeviceFlags(rawValue: UInt32(FLASH_AUDIO_DEVICE_FLAG_DEFAULT_OUTPUT))
    public static let defaultInput = AudioDeviceFlags(rawValue: UInt32(FLASH_AUDIO_DEVICE_FLAG_DEFAULT_INPUT))
}

/// One audio device passed to `Core.setAudioDevices(_:)`.
public struct AudioDeviceRecord: Sendable, Equatable {
    public let uid: String
    public let name: String
    public let directions: AudioDirections
    public let transport: AudioTransport
    public let flags: AudioDeviceFlags

    public init(
        uid: String,
        name: String,
        directions: AudioDirections,
        transport: AudioTransport,
        flags: AudioDeviceFlags = []
    ) {
        self.uid = uid
        self.name = name
        self.directions = directions
        self.transport = transport
        self.flags = flags
    }
}

/// Edit action passed to `Core.editTimer(id:edit:)`.
public enum TimerEdit: UInt32, Sendable, Equatable {
    case pause = 1
    case resume = 2
    case stop = 3
    case skip = 4
}

/// Kind of a `TimerRecord` (`FLASH_TIMER_KIND_*`).
public enum TimerKind: UInt32, Sendable, Equatable {
    case timer = 1
    case pomodoro = 2
    case keepAwake = 3
}

/// Running or paused state of a `TimerRecord` (`FLASH_TIMER_STATE_*`).
public enum TimerState: UInt32, Sendable, Equatable {
    case running = 1
    case paused = 2
}

/// Pomodoro phase (`FLASH_TIMER_PHASE_*`, or `.none` for non-pomodoro records).
public enum TimerPhase: UInt32, Sendable, Equatable {
    case none = 0
    case focus = 1
    case shortBreak = 2
    case longBreak = 3
}

/// One active timer, pomodoro, or keep-awake entry returned by `Core.timerList()`.
public struct TimerRecord: Sendable, Equatable {
    public let id: UInt64
    public let endsAtMs: Int64
    public let remainingMs: Int64
    public let kind: TimerKind
    public let state: TimerState
    public let phase: TimerPhase
    public let round: UInt32
    public let keepDisplay: Bool
    public let title: String
    public let subtitle: String
    public let shortText: String
    public let iconKey: String
    public let alertTitle: String
    public let alertBody: String
    public let primaryVerb: String
    public let stopVerb: String
    public let skipVerb: String

    public init(
        id: UInt64,
        endsAtMs: Int64,
        remainingMs: Int64,
        kind: TimerKind,
        state: TimerState,
        phase: TimerPhase = .none,
        round: UInt32 = 0,
        keepDisplay: Bool = false,
        title: String,
        subtitle: String,
        shortText: String,
        iconKey: String,
        alertTitle: String = "",
        alertBody: String = "",
        primaryVerb: String = "",
        stopVerb: String = "",
        skipVerb: String = ""
    ) {
        self.id = id
        self.endsAtMs = endsAtMs
        self.remainingMs = remainingMs
        self.kind = kind
        self.state = state
        self.phase = phase
        self.round = round
        self.keepDisplay = keepDisplay
        self.title = title
        self.subtitle = subtitle
        self.shortText = shortText
        self.iconKey = iconKey
        self.alertTitle = alertTitle
        self.alertBody = alertBody
        self.primaryVerb = primaryVerb
        self.stopVerb = stopVerb
        self.skipVerb = skipVerb
    }
}

extension Core {
    /// Replaces the running processes snapshot; passing an empty array clears it.
    public func setProcesses(_ records: [ProcessRecord]) throws(FlashError) {
        if records.isEmpty {
            try check {
                flash_processes_set(handle, nil, 0, MemoryLayout<FlashProcessRecord>.size, $0)
            }
            return
        }
        var packer = TextPacker()
        let nameRefs = records.map { packer.append($0.name) }
        let iconRefs = records.map { packer.append($0.iconKey) }
        var allPorts: [UInt16] = []
        var portOffsets: [(Int, Int)] = []
        portOffsets.reserveCapacity(records.count)
        for rec in records {
            let start = allPorts.count
            allPorts.append(contentsOf: rec.ports)
            portOffsets.append((start, rec.ports.count))
        }
        try packer.withBytes { (textBase) throws(FlashError) in
            try allPorts.withUnsafeBufferPointer { (portsBuf) throws(FlashError) in
                var native: [FlashProcessRecord] = []
                native.reserveCapacity(records.count)
                for (i, rec) in records.enumerated() {
                    let (portStart, portCount) = portOffsets[i]
                    let portPtr: UnsafePointer<UInt16>? =
                        portCount == 0 ? nil : portsBuf.baseAddress?.advanced(by: portStart)
                    native.append(
                        FlashProcessRecord(
                            pid: rec.pid,
                            port_count: UInt32(portCount),
                            start_us: rec.startUs,
                            footprint_bytes: rec.footprintBytes,
                            name: TextPacker.slice(nameRefs[i], in: textBase),
                            icon_key: TextPacker.slice(iconRefs[i], in: textBase),
                            ports: portPtr
                        )
                    )
                }
                try native.withUnsafeBufferPointer { (buf) throws(FlashError) in
                    try check {
                        flash_processes_set(
                            handle, buf.baseAddress, buf.count, MemoryLayout<FlashProcessRecord>.size, $0
                        )
                    }
                }
            }
        }
    }

    /// Replaces the audio devices snapshot; passing an empty array clears it.
    public func setAudioDevices(_ records: [AudioDeviceRecord]) throws(FlashError) {
        if records.isEmpty {
            try check {
                flash_audio_devices_set(handle, nil, 0, MemoryLayout<FlashAudioDeviceRecord>.size, $0)
            }
            return
        }
        var packer = TextPacker()
        let uidRefs = records.map { packer.append($0.uid) }
        let nameRefs = records.map { packer.append($0.name) }
        try packer.withBytes { (textBase) throws(FlashError) in
            var native: [FlashAudioDeviceRecord] = []
            native.reserveCapacity(records.count)
            for (i, rec) in records.enumerated() {
                native.append(
                    FlashAudioDeviceRecord(
                        uid: TextPacker.slice(uidRefs[i], in: textBase),
                        name: TextPacker.slice(nameRefs[i], in: textBase),
                        directions: rec.directions.rawValue,
                        transport: rec.transport.rawValue,
                        flags: rec.flags.rawValue
                    )
                )
            }
            try native.withUnsafeBufferPointer { (buf) throws(FlashError) in
                try check {
                    flash_audio_devices_set(
                        handle, buf.baseAddress, buf.count, MemoryLayout<FlashAudioDeviceRecord>.size, $0
                    )
                }
            }
        }
    }

    /// Every active timer, pomodoro, and keep-awake entry in end order.
    public func timerList() throws(FlashError) -> [TimerRecord] {
        var raw: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_timer_list(handle, &raw, $0) }
        return try ListBlock.read(
            raw, kind: FLASH_LIST_KIND_TIMERS.rawValue,
            minimumRecordSize: MemoryLayout<FlashTimerRecord>.size
        ) { (list) throws(FlashError) in
            var out: [TimerRecord] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let r = list.record(index, as: FlashTimerRecord.self)
                out.append(
                    TimerRecord(
                        id: r.id,
                        endsAtMs: r.ends_at_ms,
                        remainingMs: r.remaining_ms,
                        kind: TimerKind(rawValue: r.kind) ?? .timer,
                        state: TimerState(rawValue: r.state) ?? .running,
                        phase: TimerPhase(rawValue: r.phase) ?? .none,
                        round: r.round,
                        keepDisplay: (r.flags & UInt32(FLASH_TIMER_FLAG_KEEP_DISPLAY)) != 0,
                        title: try list.text(r.title),
                        subtitle: try list.text(r.subtitle),
                        shortText: try list.text(r.short_text),
                        iconKey: try list.text(r.icon_key),
                        alertTitle: try list.text(r.alert_title),
                        alertBody: try list.text(r.alert_body),
                        primaryVerb: try list.text(r.primary_verb),
                        stopVerb: try list.text(r.stop_verb),
                        skipVerb: try list.text(r.skip_verb)
                    )
                )
            }
            return out
        }
    }

    /// Applies an edit (`pause`, `resume`, `stop`, `skip`) to timer, pomodoro, or keep-awake `id`.
    public func editTimer(id: UInt64, edit: TimerEdit) throws(FlashError) {
        try check { flash_timer_edit(handle, id, edit.rawValue, $0) }
    }
}
