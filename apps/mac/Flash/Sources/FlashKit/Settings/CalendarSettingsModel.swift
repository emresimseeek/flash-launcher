import AppKit
import FlashCore
import Foundation
import Observation

/// View model for Settings > Calendar.
@MainActor
@Observable
public final class CalendarSettingsModel {
    public static let upcomingMinuteChoices = [0, 2, 5, 10, 15, 30]
    public static let defaultUpcomingMinutes = 10

    @ObservationIgnored private var core: any CoreClient
    @ObservationIgnored private let openURLAction: @MainActor (URL) -> Void
    @ObservationIgnored private let connectAppleCalendarAction: @MainActor () async -> Result<Void, Error>
    @ObservationIgnored public var onOpenCalendarWindow: (@MainActor () -> Void)?
    @ObservationIgnored private var openedAuthorizeURLs: Set<String> = []

    public var isEnabled = false
    public var upcomingMinutes = defaultUpcomingMinutes
    public var accounts: [CalendarAccountRecord] = []
    public var calendars: [CalendarRecord] = []
    public var errorMessage: String?
    public var appleCalendarConnected = false
    public var appleCalendarBusy = false
    @ObservationIgnored private var appleCalendarIDMap: [UInt64: String] = [:]

    public var showingIcloudSheet = false
    public var icloudEmail = ""
    public var icloudPassword = ""
    public var icloudSheetError: String?

    public init(
        core: any CoreClient,
        openURL: @escaping @MainActor (URL) -> Void = { _ = NSWorkspace.shared.open($0) },
        connectAppleCalendar: @escaping @MainActor () async -> Result<Void, Error> = {
            await AppleCalendarStore.shared.connect()
        }
    ) {
        self.core = core
        self.openURLAction = openURL
        self.connectAppleCalendarAction = connectAppleCalendar
        reload()
    }

    public func reload() {
        isEnabled = core.boolSetting("calendar.enabled") ?? false
        upcomingMinutes = core.intSetting("calendar.upcoming_minutes") ?? Self.defaultUpcomingMinutes
        reloadAccountsAndCalendars()
    }

    public func reloadAccountsAndCalendars() {
        appleCalendarConnected = AppleCalendarStore.shared.isEnabled && AppleCalendarStore.shared.isAuthorized
        do {
            var loadedAccounts = try core.calendarAccounts()
            var loadedCalendars = try core.calendarList(accountID: 0)
            if let appleSnap = AppleCalendarStore.shared.loadSnapshot() {
                loadedAccounts.insert(appleSnap.account, at: 0)
                loadedCalendars.insert(contentsOf: appleSnap.calendars, at: 0)
                appleCalendarIDMap = appleSnap.calendarIDToIdentifier
            } else {
                appleCalendarIDMap = [:]
            }
            accounts = loadedAccounts
            calendars = loadedCalendars
            errorMessage = nil
            openPendingAuthorizeURLs(in: loadedAccounts)
        } catch let error as FlashError where error.kind == .notFound {
            if let appleSnap = AppleCalendarStore.shared.loadSnapshot() {
                accounts = [appleSnap.account]
                calendars = appleSnap.calendars
                appleCalendarIDMap = appleSnap.calendarIDToIdentifier
            } else {
                accounts = []
                calendars = []
                appleCalendarIDMap = [:]
            }
        } catch {
            errorMessage = "Could not load calendar accounts."
        }
    }

    public func connectAppleCalendar() {
        guard !appleCalendarBusy else { return }
        guard ensureEnabled() else { return }
        appleCalendarBusy = true
        errorMessage = nil
        let connect = connectAppleCalendarAction
        Task { @MainActor [weak self] in
            let outcome = await connect()
            guard let self else { return }
            self.appleCalendarBusy = false
            switch outcome {
            case .success:
                self.appleCalendarConnected = true
                self.reloadAccountsAndCalendars()
            case .failure(let err):
                self.errorMessage = err.localizedDescription
            }
        }
    }

    public func disconnectAppleCalendar() {
        AppleCalendarStore.shared.disconnect()
        appleCalendarConnected = false
        appleCalendarIDMap = [:]
        reloadAccountsAndCalendars()
    }

    public func setEnabled(_ enabled: Bool) {
        do {
            try core.setSetting("calendar.enabled", enabled ? "true" : "false")
            isEnabled = enabled
            errorMessage = nil
            reloadAccountsAndCalendars()
        } catch {
            errorMessage = "Could not update Calendar setting."
        }
    }

    public func setUpcomingMinutes(_ minutes: Int) {
        guard Self.upcomingMinuteChoices.contains(minutes) else { return }
        do {
            try core.setSetting("calendar.upcoming_minutes", "\(minutes)")
            upcomingMinutes = minutes
            errorMessage = nil
        } catch {
            errorMessage = "Could not update Up Next window."
        }
    }

    public func addOAuthAccount(provider: CalendarProvider) {
        guard provider == .google || provider == .microsoft else { return }
        guard ensureEnabled() else { return }
        do {
            try core.calendarAccountAdd(provider: provider, user: "", password: "")
            errorMessage = nil
            reloadAccountsAndCalendars()
        } catch {
            errorMessage = "Could not start \(provider.displayName) sign-in."
        }
    }

    public func openIcloudSheet(prefillEmail: String = "") {
        guard ensureEnabled() else { return }
        icloudEmail = prefillEmail
        icloudPassword = ""
        icloudSheetError = nil
        showingIcloudSheet = true
    }

    public func cancelIcloudSheet() {
        icloudPassword = ""
        icloudSheetError = nil
        showingIcloudSheet = false
    }

    /// Submits iCloud CalDAV credentials and immediately clears `icloudPassword` from the view model.
    public func submitIcloudSheet() {
        let email = icloudEmail.trimmingCharacters(in: .whitespacesAndNewlines)
        let password = icloudPassword
        icloudPassword = ""
        guard !email.isEmpty, email.contains("@"), !password.isEmpty else {
            icloudSheetError = "Enter your Apple Account email and app-specific password."
            return
        }
        do {
            try core.calendarAccountAdd(provider: .icloud, user: email, password: password)
            icloudSheetError = nil
            showingIcloudSheet = false
            errorMessage = nil
            reloadAccountsAndCalendars()
        } catch {
            icloudSheetError = "Could not connect iCloud account."
        }
    }

    public func removeAccount(_ accountID: UInt64) {
        if accountID == AppleCalendarStore.syntheticAccountID {
            disconnectAppleCalendar()
            return
        }
        do {
            try core.calendarAccountRemove(accountID: accountID)
            errorMessage = nil
            reloadAccountsAndCalendars()
        } catch {
            errorMessage = "Could not remove account."
        }
    }

    public var writableCalendars: [CalendarRecord] {
        calendars.filter { $0.isWritable }
    }

    public var defaultCalendarID: UInt64 {
        writableCalendars.first(where: { $0.isDefault })?.calendarID
            ?? writableCalendars.first?.calendarID
            ?? 0
    }

    public func setDefaultCalendar(calendarID: UInt64) {
        guard let cal = writableCalendars.first(where: { $0.calendarID == calendarID }) else { return }
        var flags: CalendarFlags = .defaultCalendar
        if cal.isShown {
            flags.insert(.shown)
        }
        do {
            try core.calendarSet(accountID: cal.accountID, calendarID: cal.calendarID, flags: flags)
            errorMessage = nil
            reloadAccountsAndCalendars()
        } catch {
            errorMessage = "Could not update default calendar."
        }
    }

    public func setCalendarShown(_ calendar: CalendarRecord, shown: Bool) {
        if calendar.accountID == AppleCalendarStore.syntheticAccountID,
            let identifier = appleCalendarIDMap[calendar.calendarID]
        {
            AppleCalendarStore.shared.setCalendarShown(identifier: identifier, shown: shown)
            reloadAccountsAndCalendars()
            return
        }
        var flags: CalendarFlags = shown ? .shown : []
        if calendar.isDefault {
            flags.insert(.defaultCalendar)
        }
        do {
            try core.calendarSet(accountID: calendar.accountID, calendarID: calendar.calendarID, flags: flags)
            errorMessage = nil
            reloadAccountsAndCalendars()
        } catch {
            errorMessage = "Could not update calendar visibility."
        }
    }

    public func refreshNow(autoEnable: Bool = false) {
        if autoEnable {
            guard ensureEnabled() else { return }
        }
        do {
            try core.calendarRefresh()
            errorMessage = nil
        } catch {
            errorMessage = "Could not refresh calendars."
        }
    }

    public func openCalendarWindow() {
        guard ensureEnabled() else { return }
        onOpenCalendarWindow?()
    }

    @discardableResult
    private func ensureEnabled() -> Bool {
        guard !isEnabled else { return true }
        setEnabled(true)
        return isEnabled
    }

    public func calendars(for accountID: UInt64) -> [CalendarRecord] {
        calendars.filter { $0.accountID == accountID }
    }

    public func detach() {
        icloudPassword = ""
        core = UnavailableCore()
    }

    private func openPendingAuthorizeURLs(in list: [CalendarAccountRecord]) {
        for account in list where account.state == .authorizing && !account.authorizeURL.isEmpty {
            let raw = account.authorizeURL
            guard !openedAuthorizeURLs.contains(raw),
                let url = URL(string: raw),
                url.scheme == "https"
            else { continue }
            openedAuthorizeURLs.insert(raw)
            openURLAction(url)
        }
    }
}
