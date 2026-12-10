import FlashCore
import Foundation
import Observation
import SwiftUI

/// Model for the Timers settings page; reads defaults, docs and bounds from `settingDescriptors()`.
@MainActor
@Observable
public final class TimersSettingsModel {
    private var core: CoreClient
    private let descriptors: [String: SettingDescriptor]

    public var focusMinutes: Int = 25
    public var shortBreakMinutes: Int = 5
    public var longBreakMinutes: Int = 15
    public var rounds: Int = 4
    public var keepAwakeDisplay: Bool = true
    public var errorText: String?

    public static let focusKey = "timers.pomodoro_focus_minutes"
    public static let shortBreakKey = "timers.pomodoro_short_break_minutes"
    public static let longBreakKey = "timers.pomodoro_long_break_minutes"
    public static let roundsKey = "timers.pomodoro_rounds"
    public static let keepDisplayKey = "timers.keep_awake_display"

    public init(core: CoreClient, descriptors: [SettingDescriptor]) {
        self.core = core
        self.descriptors = Dictionary(uniqueKeysWithValues: descriptors.map { ($0.key, $0) })
        reload()
    }

    public func detach() {
        core = UnavailableCore()
    }

    public func doc(for key: String) -> String {
        descriptors[key]?.doc ?? ""
    }

    public func range(for key: String) -> ClosedRange<Int> {
        let text = doc(for: key)
        if let open = text.lastIndex(of: "("),
            let close = text[open...].firstIndex(of: ")")
        {
            let inner = text[text.index(after: open)..<close]
            let parts = inner.split(separator: "-")
            if parts.count == 2, let lo = Int(parts[0]), let hi = Int(parts[1]), lo <= hi {
                return lo...hi
            }
        }
        return 1...180
    }

    public func reload() {
        focusMinutes = readInt(Self.focusKey, fallback: 25)
        shortBreakMinutes = readInt(Self.shortBreakKey, fallback: 5)
        longBreakMinutes = readInt(Self.longBreakKey, fallback: 15)
        rounds = readInt(Self.roundsKey, fallback: 4)
        keepAwakeDisplay = core.boolSetting(Self.keepDisplayKey) ?? true
    }

    public func setFocusMinutes(_ value: Int) {
        setInt(Self.focusKey, value: value) { focusMinutes = $0 }
    }

    public func setShortBreakMinutes(_ value: Int) {
        setInt(Self.shortBreakKey, value: value) { shortBreakMinutes = $0 }
    }

    public func setLongBreakMinutes(_ value: Int) {
        setInt(Self.longBreakKey, value: value) { longBreakMinutes = $0 }
    }

    public func setRounds(_ value: Int) {
        setInt(Self.roundsKey, value: value) { rounds = $0 }
    }

    public func setKeepAwakeDisplay(_ value: Bool) {
        do throws(FlashError) {
            try core.setSetting(Self.keepDisplayKey, value ? "true" : "false")
            keepAwakeDisplay = value
            errorText = nil
        } catch {
            errorText = error.message
        }
    }

    private func readInt(_ key: String, fallback: Int) -> Int {
        if let raw = try? core.setting(key), let v = Int(raw.trimmingCharacters(in: .whitespaces)) {
            return v
        }
        if let def = descriptors[key]?.defaultValue, let v = Int(def) {
            return v
        }
        return fallback
    }

    private func setInt(_ key: String, value: Int, assign: (Int) -> Void) {
        do throws(FlashError) {
            try core.setSetting(key, "\(value)")
            assign(value)
            errorText = nil
        } catch {
            errorText = error.message
        }
    }
}

/// Settings page for Pomodoro durations and Keep Awake display behaviour.
struct TimersPage: View {
    @Bindable var model: TimersSettingsModel

    var body: some View {
        SettingsPageLayout(title: SettingsPage.timers.rawValue) {
            StitchSectionCard("Pomodoro") {
                StitchStepperRow(
                    "Focus",
                    subtitle: model.doc(for: TimersSettingsModel.focusKey),
                    valueLabel: "\(model.focusMinutes)m",
                    value: Binding(get: { model.focusMinutes }, set: { model.setFocusMinutes($0) }),
                    in: model.range(for: TimersSettingsModel.focusKey)
                )
                StitchStepperRow(
                    "Short break",
                    subtitle: model.doc(for: TimersSettingsModel.shortBreakKey),
                    valueLabel: "\(model.shortBreakMinutes)m",
                    value: Binding(get: { model.shortBreakMinutes }, set: { model.setShortBreakMinutes($0) }),
                    in: model.range(for: TimersSettingsModel.shortBreakKey)
                )
                StitchStepperRow(
                    "Long break",
                    subtitle: model.doc(for: TimersSettingsModel.longBreakKey),
                    valueLabel: "\(model.longBreakMinutes)m",
                    value: Binding(get: { model.longBreakMinutes }, set: { model.setLongBreakMinutes($0) }),
                    in: model.range(for: TimersSettingsModel.longBreakKey)
                )
                StitchStepperRow(
                    "Focus rounds",
                    subtitle: model.doc(for: TimersSettingsModel.roundsKey),
                    valueLabel: "\(model.rounds)",
                    value: Binding(get: { model.rounds }, set: { model.setRounds($0) }),
                    in: model.range(for: TimersSettingsModel.roundsKey)
                )
            }

            StitchSectionCard("Keep Awake") {
                Toggle(
                    model.doc(for: TimersSettingsModel.keepDisplayKey),
                    isOn: Binding(get: { model.keepAwakeDisplay }, set: { model.setKeepAwakeDisplay($0) })
                )
            }

            if let error = model.errorText {
                ControlNote(error: error, warning: nil)
            }
        }
    }
}
