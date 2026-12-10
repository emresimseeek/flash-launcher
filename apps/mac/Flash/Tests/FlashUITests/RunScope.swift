import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation
import Synchronization
import Testing

/// The arguments every Flash of the suite gets on top of the data, cache and timing paths: no
/// step may sleep, lock or restart the Mac, write the user's defaults or register a login item.
let suiteArguments = [
    "--system-runner", "record", "--settings-store", "memory", "--secret-store", "memory", "--no-login-item",
]

/// The main instance's file search: budgets of the first steps must hold with an index built and
/// its stream running, as they will for the user. Its roots lie under the temporary folder, so it
/// never walks the user's folders, and it answers "denied" for Full Disk Access without a probe.
let mainFilesArguments = ["--files", "on", "--fda-override", "denied"]

/// Executable path suffixes used to identify apps started by the UI suite.
let textEditExecutable = "/TextEdit.app/Contents/MacOS/TextEdit"
let finderExecutable = "/Finder.app/Contents/MacOS/Finder"

/// `[files]` over `tree`, spelled as the temporary folder is (`/var/folders/...`).
func filesConfig(_ tree: ScratchTree) -> String {
    "[files]\nroots = [\"\(tree.path)\"]\n"
}

/// What one real-app run shares between the scope and the steps.
final class RunState: Sendable {
    let flash: LaunchedFlash
    let scratch: Scratch
    /// Apps this run started (pids), terminated at the end; nothing else is touched.
    let started = Mutex<[pid_t]>([])
    /// The Flash that relaunch steps start in place of the one before.
    let relaunched = Mutex<LaunchedFlash?>(nil)
    /// The first settings open of the first Flash, reported by the settings step.
    let firstSettingsGrowth = Mutex<String>("none")
    /// Secondary Flash instances started by steps; each step stops its own, the scope any left.
    let extraFlashPIDs = Mutex<[pid_t]>([])
    /// The main instance's scratch tree, which every relaunch of it indexes too.
    let mainTree: ScratchTree

    init(flash: LaunchedFlash, scratch: Scratch, mainTree: ScratchTree) {
        self.flash = flash
        self.scratch = scratch
        self.mainTree = mainTree
    }

    /// The Flash the steps drive now.
    var current: LaunchedFlash { relaunched.withLock { $0 } ?? flash }

    @TaskLocal static var current: RunState?
}

/// Preflight, launch and teardown once for the whole suite (`isRecursive == false`: "provides its
/// custom scope once for the entire test suite"), also after a failure.
struct FlashUnderTest: SuiteTrait, TestScoping {
    /// Number of ScratchTree areas for the main instance (~2 000 entries).
    private static let mainTreeAreas = 20

    var isRecursive: Bool { false }

    func provideScope(
        for test: Test, testCase: Test.Case?, performing function: @Sendable () async throws -> Void
    ) async throws {
        // A plain `swift test` never starts Flash. The scope "should either invoke function once
        // before returning, or throw" (TestScoping docs); the test itself is disabled then.
        guard AppUnderTest.isEnabled else {
            try await function()
            return
        }
        // A layout a crashed run left switched is put back before anything else.
        _ = onMain { LayoutSwitcher.restore() }
        try AppUnderTest.preflight()
        let scratch = Scratch("main")
        let mainTree = try ScratchTree.make(in: scratch.path("main-files"), areas: Self.mainTreeAreas)
        let clipboard = ClipboardSnapshot.take()
        let flash = try AppUnderTest.start(
            data: scratch.path("data"), config: baseConfig(home: filesConfig(mainTree)),
            cache: scratch.path("cache"), timing: scratch.path("timing.log"),
            extra: suiteArguments + mainFilesArguments, requireHotkey: false, waitForSettled: false)
        let state = RunState(flash: flash, scratch: scratch, mainTree: mainTree)
        defer {
            AppUnderTest.terminate(flash.pid)
            if let second = state.relaunched.withLock({ $0 }) {
                AppUnderTest.terminate(second.pid)
            }
            for pid in state.extraFlashPIDs.withLock({ $0 }) {
                AppUnderTest.terminate(pid)
            }
            quitStartedApps(state.started.withLock { $0 })
            _ = onMain { LayoutSwitcher.restore() }
            // After Flash is gone, so no pending restore of its own writes over it.
            clipboard.restore()
        }
        // Check that AX can read the front app; if not, open a scratch TextEdit document in front.
        let readable =
            AXReader.frontmostPID().map {
                AXReader.focusedWindow(ofPID: $0) != nil || AXReader.focusedElement(ofPID: $0) != nil
            } == true
        if !readable {
            _ = try openDocument(state, "front.txt")
        }
        try await RunState.$current.withValue(state) {
            try await function()
        }
    }
}

extension Trait where Self == FlashUnderTest {
    static var flashUnderTest: Self { Self() }
}

/// Whether `name` is included in the current run (`FLASH_UI_STEPS_ONLY` selects a subset when set).
func isStepSelected(_ name: String) -> Bool {
    guard let only = ProcessInfo.processInfo.environment["FLASH_UI_STEPS_ONLY"] else {
        return true
    }
    return only.split(separator: ",").contains(Substring(name))
}

/// Runs one step; it records its name (and numbers) only when it passed, so the recipe's list
/// check fails for a step that failed or never ran.
func step(_ name: String, _ body: () throws -> String) throws {
    guard isStepSelected(name) else { return }
    let details = try body()
    AppUnderTest.record(details.isEmpty ? name : "\(name) \(details)")
}

/// Marks the pids of `executable` that were not there before as started by this run.
func noteStarted(_ state: RunState, executable: String, before: [pid_t]) {
    let new = RunningProcess.pids(ofExecutable: executable).filter { !before.contains($0) }
    state.started.withLock { $0.append(contentsOf: new) }
}

func waitFrontmost(bundleID: String, seconds: Double = 5) -> Bool {
    AXReader.wait(seconds) {
        AXReader.frontmostPID().flatMap { RunningProcess.bundleID(of: $0) } == bundleID
    }
}

func press(_ element: AXUIElement, _ button: String) -> Bool {
    guard let raw = AXReader.attribute(element, button) else { return false }
    // A window's button attributes hold AXUIElements.
    return AXUIElementPerformAction(raw as! AXUIElement, kAXPressAction as CFString) == .success
}

/// Quits the apps this run started. `terminate()` only sends a quit request and returns, and one
/// request in three runs was ignored, so it is repeated while the run loop turns, and SIGTERM (the
/// test started these apps) is the last resort.
func quitStartedApps(_ pids: [pid_t]) {
    let quitAttempts = 12
    let sigtermAttempt = 8
    let pollStepSeconds = 0.5
    for pid in pids {
        for attempt in 0..<quitAttempts where kill(pid, 0) == 0 {
            if attempt.isMultiple(of: 2) {
                NSRunningApplication(processIdentifier: pid)?.terminate()
            }
            if attempt == sigtermAttempt {
                kill(pid, SIGTERM)
            }
            RunLoop.current.run(until: Date().addingTimeInterval(pollStepSeconds))
        }
    }
}

/// The real-app scenarios. Swift Testing does not order tests, so this is one test that calls the
/// steps in a fixed order.
@Suite(.enabled(if: AppUnderTest.isEnabled), .flashUnderTest)
struct RealAppScenarios {
    @Test(.enabled(if: AppUnderTest.isEnabled), .timeLimit(.minutes(25)))
    func realAppScenarios() throws {
        let state = try #require(RunState.current)
        let flash = state.flash
        #expect(flash.hotkeyStatus == 0, "the launcher hotkey registration returned \(flash.hotkeyStatus)")
        guard flash.hotkeyStatus == 0 else { return }
        guard flash.timing.waitForLine("settled", seconds: AppUnderTest.settleTimeoutSeconds) != nil else {
            Issue.record("Flash did not settle within \(Int(AppUnderTest.settleTimeoutSeconds)) s")
            return
        }
        // The first scan starts 5 s after the settle; no timed step may share the machine with it.
        guard flash.ready["files"] == "on", flash.ready["files_roots"] == "1",
            waitForReadyIndex(flash, entries: state.mainTree.indexed, seconds: AppUnderTest.settleTimeoutSeconds)
        else {
            Issue.record(
                "the main instance did not index its tree: \(flash.ready) \(flash.timing.lines(prefix: "index ").suffix(3))"
            )
            return
        }
        try step("shortcut_to_window_within_budget") { try shortcutToWindow(flash) }
        try step("hotkey_opens_panel_with_focus") { try hotkeyOpensPanel(flash) }
        try step("escape_hides_and_focus_returns") { try escapeReturnsFocus(flash) }
        try step("typing_updates_rows") { try typingUpdatesRows(flash) }
        try step("idle_cost_within_budget") { try idleCost(flash) }
        try step("memory_stable_after_50_cycles") { try memoryStable(flash) }
        try step("machine_rescan_budget") { try rescanBudget(flash) }
        try step("enter_opens_apps") { try enterOpensApps(state) }
        try step("panel_shows_over_full_screen_app") { try fullScreen(state) }
        try step("hotkey_conflict_outcome") { try conflictOutcome(state) }
        try step("shortcut_to_window_with_empty_state") { try emptyStateWindow(flash) }
        try step("system_commands_route_to_runner") { try systemCommands(flash) }
        try step("hardened_runtime_allows_apple_events") { try hardenedRuntimeAllowsAppleEvents(flash) }
        try step("enter_on_calculator_copies") { try calculatorCopies(flash) }
        try step("enter_on_quicklink_opens_url") { try quicklinkOpens(state) }
        try step("command_k_pin_and_hide") { try commandKPinAndHide(flash) }
        try step("command_k_app_actions_follow_running") { try commandKAppActionsFollowRunning(state) }
        try step("app_actions_on_own_instance") { try appActionsOnOwnInstance(state) }
        try step("clipboard_history_scope_is_empty") { try clipboardScope(flash) }
        try step("whats_new_row_after_update") { try whatsNewRow(state) }
        try step("settings_window_opens_and_closes") { try settingsOpensAndCloses(state) }
        try step("recorder_changes_launcher_hotkey") { try recorderChangesHotkey(state.current) }
        try step("command_hotkey_runs_command") { try commandHotkeyRuns(state.current) }
        try step("paste_into_textedit") { try pasteIntoTextEdit(state) }
        try step("cold_first_show_with_pins_within_budget") { try coldFirstShowWithPins(state) }
        try watcherSteps(state) { name, body in try step(name, body) }
        try fileSteps(state) { name, body in try step(name, body) }
        try step("esc_clears_before_hiding") { try escClearsBeforeHiding(state.current) }
        try step("fallback_opens_files_with_text") { try fallbackOpensFilesWithText(state.current) }
        try step("command_digit_opens_row") { try commandDigitOpensRow(state.current) }
        try step("launcher_keeps_one_frame") { try launcherKeepsOneFrame(state.current) }
        try step("launcher_matches_design") { try launcherMatchesDesign(state.current) }
        try step("plugin_uuid") { try pluginUUID(state) }
        try step("script_command_compact") { try scriptCommandCompact(state) }
        try step("settings_pane_opens_by_url") { try settingsPaneOpensByURL(state) }
        try step("apple_shortcut_runs_through_the_core") { try appleShortcutRunsThroughTheCore(state) }
        try step("kill_process_scope_finds_own_port") { try killProcessScopeFindsOwnPort(state) }
        try step("end_process_probe_on_own_child") { try endProcessProbeOnOwnChild(state) }
        try step("audio_scope_marks_current_output") { try audioScopeMarksCurrentOutput(state) }
        try step("timer_row_starts_lists_and_cancels") { try timerRowStartsListsAndCancels(state) }
        try step("pomodoro_and_keep_awake_rows_follow_state") { try pomodoroAndKeepAwakeRowsFollowState(state) }
        try step("status_item_shows_only_while_running") { try statusItemShowsOnlyWhileRunning(state) }
        try step("idle_and_show_with_a_running_pomodoro") { try idleAndShowWithARunningPomodoro(state) }
        try step("selected_text_replaces_in_textedit") { try selectedTextReplacesInTextEdit(state) }
        try step("selected_text_copy_route_leaves_no_clip") { try selectedTextCopyRouteLeavesNoClip(state) }
        try step("selected_text_without_selection_uses_history") { try selectedTextWithoutSelectionUsesHistory(state) }
        try step("selected_text_show_latency") { try selectedTextShowLatency(state) }
        try step("selected_text_show_latency_64k") { try selectedTextShowLatency64k(state) }
        try step("window_commands_place_a_test_window") { try windowCommandsPlaceATestWindow(state) }
        try step("window_layout_places_a_test_window") { try windowLayoutPlacesATestWindow(state) }
        try step("dev_uuid_command_copies") { try devUUIDCommandCopies(state) }
        try step("dev_password_is_concealed") { try devPasswordIsConcealed(state) }
        try step("color_rows_copy_each_format") { try colorRowsCopyEachFormat(state) }
        try step("selected_text_formats_json") { try selectedTextFormatsJSON(state) }
        try step("switch_windows_lists_and_focuses") { try switchWindowsListsAndFocuses(state) }
        try step("window_actions_follow_the_row") { try windowActionsFollowTheRow(state) }
        try step("launcher_page_and_section_keys") { try launcherPageAndSectionKeys(state) }
        try step("query_recall") { try queryRecall(state) }
        try step("template_types_the_date_and_places_the_caret") {
            try templateTypesTheDateAndPlacesTheCaret(state)
        }
        try step("template_inserts_the_clipboard") { try templateInsertsTheClipboard(state) }
        try step("template_pastes_from_the_panel") { try templatePastesFromThePanel(state) }
        try step("layout_switches_and_comes_back") { try layoutSwitchesAndComesBack(state) }
        try step("show_on_policies") { try showOnPolicies(state) }
        try step("menu_items_lists_the_front_apps_menus") { try menuItemsListsTheFrontAppsMenus(state) }
        try step("menu_item_press_reaches_the_document") { try menuItemPressReachesTheDocument(state) }
        try step("calculator_reads_units_and_zones") { try calculatorReadsUnitsAndZones(state.current) }
        try step("item_link_shows_a_row") { try itemLinkShowsARow(state) }
        try step("search_link_opens_the_files_scope") { try searchLinkOpensTheFilesScope(state) }
        try step("calculator_history_scope") { try calculatorHistoryScope(state.current) }
        try step("projects_scope_lists_and_records_open") { try projectsScopeListsAndRecordsOpen(state) }
        try step("obsidian_scope_creates_by_url_record") { try obsidianScopeCreatesByURLRecord(state) }
        try step("shell_runs_and_lists_output") { try shellRunsAndListsOutput(state) }
        try step("terminal_rows_record_their_route") { try terminalRowsRecordTheirRoute(state) }
        try step("homebrew_scope_lists_and_installs") { try homebrewScopeListsAndInstalls(state) }
        try step("onepassword_copy_is_concealed_and_cleared") { try onepasswordCopyIsConcealedAndCleared(state) }
        try step("bitwarden_unlocks_copies_and_locks") { try bitwardenUnlocksCopiesAndLocks(state) }
        try step("text_tools_scopes_and_qr") { try textToolsScopesAndQR(state) }
        try step("monitor_scope_updates_while_open") { try monitorScopeUpdatesWhileOpen(state) }
        try step("ip_scope_lists_this_macs_address") { try ipScopeListsThisMacsAddress(state) }
        try step("bluetooth_and_wifi_fixtures") { try bluetoothAndWifiFixtures(state) }
        try step("app_actions_page_shows_the_state") { try appActionsPageShowsTheState(state) }
        try step("app_actions_row_in_welcome") { try appActionsRowInWelcome(state) }
        try step("account_signed_out_sends_nothing") { try accountSignedOutSendsNothing(state) }
        try step("account_page_offline") { try accountPageOffline(state) }
        try step("host_services_keychain_roundtrip") { try hostServicesKeychainRoundtrip(state) }
        try step("plugin_review_install") { try pluginReviewInstall(state) }
        try step("plugin_settings_required") { try pluginSettingsRequired(state) }
        try step("store_native_install_and_uninstall") { try storeNativeInstallAndUninstall(state) }
    }
}
