import CFlash
import Foundation

/// Log levels, same numbers as `FlashLogLevel`.
public enum LogLevel: UInt32, Sendable {
    case error = 0
    case warn = 1
    case info = 2
    case debug = 3
    case trace = 4
}

/// The one process-wide log file the core writes.
public enum Log {
    /// Starts the log in `directory`. The first successful call wins; later calls change nothing.
    public static func initialize(directory: URL, level: LogLevel) throws(FlashError) {
        var path = directory.path(percentEncoded: false)
        try path.withTypedUTF8 { (dir) throws(FlashError) in
            try check { flash_log_init(dir.baseAddress, dir.count, level.rawValue, $0) }
        }
    }

    /// Writes one line from the Mac app. Never pass clipboard, snippet or typed text.
    public static func write(_ level: LogLevel, _ message: String) throws(FlashError) {
        var message = message
        try message.withTypedUTF8 { (text) throws(FlashError) in
            try check {
                flash_log(level.rawValue, FLASH_LOG_SOURCE_MAC_APP.rawValue, text.baseAddress, text.count, $0)
            }
        }
    }

    /// Writes out every queued line and stops the log for the rest of the process.
    /// Call it once on quit, after the last `write` and after the cores are freed; otherwise the
    /// last lines before quit can miss the file "Copy diagnostics" sends.
    public static func shutdown() {
        flash_log_shutdown()
    }
}
