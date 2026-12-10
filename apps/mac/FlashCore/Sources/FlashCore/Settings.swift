import CFlash

/// The value type of a setting; same numbers as `FlashSettingKind`.
public enum SettingKind: UInt32, Sendable {
    case bool = 0
    case integer = 1
    case float = 2
    case string = 3
    case stringList = 4
    case stringMap = 5
    case stringListMap = 6
}

/// One setting as the settings form shows it.
public struct SettingDescriptor: Sendable, Equatable {
    /// `section.key`, for example `core.developer_mode`.
    public let key: String
    public let kind: SettingKind
    /// The default as a TOML value fragment, for example `false`.
    public let defaultValue: String
    /// One sentence for the form.
    public let doc: String

    public init(key: String, kind: SettingKind, defaultValue: String, doc: String = "") {
        self.key = key
        self.kind = kind
        self.defaultValue = defaultValue
        self.doc = doc
    }
}

extension Core {
    /// The effective value of `key` (`section.key`) as a TOML value fragment (`false`, `500`,
    /// `"text"`, `["a", "b"]`).
    public func setting(_ key: String) throws(FlashError) -> String {
        var key = key
        var value = FlashStr(ptr: nil, len: 0)
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_setting_get(handle, bytes.baseAddress, bytes.count, &value, $0) }
        }
        // Copied, then freed at once: the app owns the native string.
        defer { flash_string_free(value) }
        return string(value)
    }

    /// Sets `key` (`section.key`) to the TOML value fragment `value` in config.toml, keeping the
    /// user's comments and order; `.settingsChanged` follows for its section.
    public func setSetting(_ key: String, _ value: String) throws(FlashError) {
        try twoStrings(key, value) { flash_setting_set(handle, $0, $1, $2, $3, $4) }
    }

    /// Every setting in form order: `[core]` first, then each plugin's keys.
    public func settingDescriptors() throws(FlashError) -> [SettingDescriptor] {
        var out: [SettingDescriptor] = []
        var index: UInt32 = 0
        while true {
            var described = FlashSettingInfo(
                key: FlashStr(ptr: nil, len: 0), kind: 0, default_value: FlashStr(ptr: nil, len: 0),
                doc: FlashStr(ptr: nil, len: 0))
            var error: UnsafeMutablePointer<CFlash.FlashError>?
            let status = UInt32(
                flash_setting_describe(handle, index, &described, MemoryLayout<FlashSettingInfo>.size, &error))
            if status == FlashErrorKind.notFound.rawValue {
                flash_error_free(error)
                return out
            }
            if status != 0 {
                throw FlashError(taking: error, status: status)
            }
            // The strings are core-owned: copied here, never freed.
            out.append(
                SettingDescriptor(
                    key: string(described.key), kind: SettingKind(rawValue: described.kind) ?? .string,
                    defaultValue: string(described.default_value), doc: string(described.doc)))
            index += 1
        }
    }
}
