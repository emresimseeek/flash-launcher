import CFlash
import Foundation

/// Operation code carried by `FlashEvent.pluginHostCall`; matches `FlashPluginHostOp`.
public enum PluginHostOp: UInt32, Sendable, Equatable {
    case frontApp = 1
    case frontTab = 2
    case fileSelection = 3
    case clipboardImage = 4
    case browserTabs = 5
    case browserBookmarks = 6
    case windowsList = 7
    case windowsPlace = 8
    case windowsFocus = 9
    case nowPlayingGet = 10
    case nowPlayingCommand = 11
    case audioList = 12
    case audioSet = 13
    case filesPick = 14
    case filesTrash = 15
    case appsOpenWith = 16
    case notifySend = 17
    case remindersList = 18
    case remindersCreate = 19
    case contactsSearch = 20
    case translate = 21
    case defineWord = 22
}

/// Reply status passed to `Core.replyPluginHostCall`; matches `FlashPluginHostReplyStatus`.
public enum PluginHostReplyStatus: UInt32, Sendable, Equatable {
    case ok = 0
    case denied = 1
    case unavailable = 2
    case cancelled = 3
    case error = 4
}

/// Owned copy of a `FlashPluginHostCallEvent` delivered by `FlashEvent.pluginHostCall`.
public struct PluginHostCallRequest: Sendable, Equatable {
    public let reqID: UInt64
    public let op: PluginHostOp
    public let pluginID: String
    public let payload: String

    public init(reqID: UInt64, op: PluginHostOp, pluginID: String, payload: String) {
        self.reqID = reqID
        self.op = op
        self.pluginID = pluginID
        self.payload = payload
    }
}

/// Live host environment snapshot handed to plugins via `Core.setPluginEnv`.
public struct PluginEnv: Sendable, Equatable {
    public let theme: String
    public let locale: String
    public let timezone: String
    public let hourCycle: String

    public init(theme: String, locale: String, timezone: String, hourCycle: String) {
        self.theme = theme
        self.locale = locale
        self.timezone = timezone
        self.hourCycle = hourCycle
    }
}

extension Core {
    /// Answers a `FlashEvent.pluginHostCall` request asynchronously from any thread or actor.
    public func replyPluginHostCall(
        reqID: UInt64,
        status: PluginHostReplyStatus,
        payload: String = "{}"
    ) throws(FlashError) {
        try payload.utf8CString.withUnsafeBufferPointer { buf throws(FlashError) in
            let byteCount = max(0, buf.count - 1)
            let ptr: UnsafePointer<UInt8>? =
                byteCount == 0
                ? nil
                : UnsafeRawPointer(buf.baseAddress)?.assumingMemoryBound(to: UInt8.self)
            try check { err in
                flash_plugin_host_reply(handle, reqID, status.rawValue, ptr, byteCount, err)
            }
        }
    }

    /// Updates the host environment snapshot delivered to plugins in `start.env` and `envChanged`.
    public func setPluginEnv(_ env: PluginEnv) throws(FlashError) {
        try withFlashStr(env.theme) { themeStr throws(FlashError) in
            try withFlashStr(env.locale) { localeStr throws(FlashError) in
                try withFlashStr(env.timezone) { tzStr throws(FlashError) in
                    try withFlashStr(env.hourCycle) { hcStr throws(FlashError) in
                        var raw = FlashPluginEnv(
                            struct_size: UInt32(MemoryLayout<FlashPluginEnv>.size),
                            reserved: 0,
                            theme: themeStr,
                            locale: localeStr,
                            timezone: tzStr,
                            hour_cycle: hcStr
                        )
                        try check { err in
                            flash_plugin_env_set(handle, &raw, err)
                        }
                    }
                }
            }
        }
    }

    /// Runs a declared plugin command (`view` or `noView`) with up to 3 inline argument values.
    public func runPluginCommand(
        pluginID: String,
        commandID: String,
        arguments: [String] = []
    ) throws(FlashError) -> FlashAction {
        var action = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        let buffers = arguments.map { Array($0.utf8) }
        try withFlashStr(pluginID) { pidStr throws(FlashError) in
            try withFlashStr(commandID) { cmdStr throws(FlashError) in
                try withFlashStrArray(buffers) { rawArgs throws(FlashError) in
                    try check { err in
                        flash_plugin_command_run(
                            handle,
                            pidStr.ptr,
                            pidStr.len,
                            cmdStr.ptr,
                            cmdStr.len,
                            rawArgs.baseAddress,
                            rawArgs.count,
                            &action,
                            err
                        )
                    }
                }
            }
        }
        return try FlashAction(taking: action)
    }
}

private func withFlashStrArray<R>(
    _ buffers: [[UInt8]],
    _ body: (UnsafeBufferPointer<FlashStr>) throws(FlashError) -> R
) throws(FlashError) -> R {
    func step(
        index: Int,
        acc: inout [FlashStr]
    ) throws(FlashError) -> R {
        if index == buffers.count {
            return try acc.withUnsafeBufferPointer(body)
        }
        return try buffers[index].withUnsafeBufferPointer { bytes throws(FlashError) in
            acc.append(FlashStr(ptr: bytes.baseAddress, len: bytes.count))
            return try step(index: index + 1, acc: &acc)
        }
    }
    var acc: [FlashStr] = []
    acc.reserveCapacity(buffers.count)
    return try step(index: 0, acc: &acc)
}

private func withFlashStr<R>(
    _ value: String,
    _ body: (FlashStr) throws(FlashError) -> R
) throws(FlashError) -> R {
    var copy = value
    return try copy.withTypedUTF8 { bytes throws(FlashError) in
        try body(FlashStr(ptr: bytes.baseAddress, len: bytes.count))
    }
}
