import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    func wireNavigation(
        coreClient: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        appActions: AppActionPerformer,
        paths: DataPaths
    ) {
        let log = services.log
        let session = NavigationSession<WindowSessionTable>(makeEmpty: { WindowSessionTable() })
        let access = SystemWindowAccess()
        let runningApps = SystemRunningApps()
        let timing: (@Sendable (String) -> Void) = { [weak probe] line in
            Task { @MainActor in probe?.write(line) }
        }
        let windowList = WindowList(
            session: session,
            access: access,
            runningApps: runningApps,
            feed: { [weak coreClient] records throws(FlashError) in
                try coreClient?.setOpenWindows(records)
            },
            recordMode: paths.switches.recordsSystemCommands,
            targetFileURL: paths.switches.windowTestTargetFile,
            log: log,
            timingLine: timing
        )
        windowList.onReadStateChanged = { [weak controller] isReading, summary in
            guard let controller else { return }
            if isReading {
                controller.openWindowsEmptyText = "Reading windows\u{2026}"
            } else if let summary, summary.windowsFound == 0 {
                controller.openWindowsEmptyText = "No open windows on this desktop"
            }
            controller.refreshContent()
        }
        windowList.onStatus = { [weak self] text in
            guard let self else { return }
            self.model.actionFinished(text, kind: .window)
            self.refreshStatus()
        }

        let performer = services.performer
        let windowFocus = WindowFocus(
            session: session,
            access: access,
            runningApps: runningApps,
            openApplication: { url in
                performer.open(url)
            },
            hideForOpening: { [weak controller] pid in
                controller?.hideForOpening(pid: pid)
            },
            recordMode: paths.switches.recordsSystemCommands,
            targetFileURL: paths.switches.windowTestTargetFile,
            log: log,
            timingLine: timing
        )
        windowFocus.onStatus = { [weak self] text in
            guard let self else { return }
            self.model.actionFinished(text, kind: .window)
            self.refreshStatus()
            self.controller?.showMessage()
        }
        windowFocus.onWindowGone = { [weak self] in
            guard let self else { return }
            self.windowList?.reRead(frontPID: self.controller?.shownOverPid ?? 0)
        }

        let windowActions = WindowActions(
            session: session,
            access: access,
            appActions: appActions,
            scheduler: services.scheduler,
            hideHandingOver: { [weak controller] pid in
                controller?.hideHandingOver(pid: pid)
            },
            strategy: { [weak controller] in
                controller?.strategy ?? shippedStrategy
            },
            recordMode: paths.switches.recordsSystemCommands,
            targetFileURL: paths.switches.windowTestTargetFile,
            log: log,
            timingLine: timing
        )
        windowActions.onStatus = { [weak self] text in
            guard let self else { return }
            self.model.actionFinished(text, kind: .window)
            self.refreshStatus()
        }
        windowActions.onRefresh = { [weak self] in
            guard let self else { return }
            self.windowList?.reRead(frontPID: self.controller?.shownOverPid ?? 0)
        }

        self.windowList = windowList
        self.windowFocus = windowFocus
        self.windowActions = windowActions

        executor.onFocusWindow = { [weak windowFocus] token in
            windowFocus?.focus(token: token)
        }
        controller.onOpenWindowsScope = { [weak self, weak controller] frontPID in
            guard let self, let list = self.windowList else { return }
            if !list.isTrusted() {
                controller?.openWindowsEmptyText = "Flash needs Accessibility to list windows"
                controller?.refreshContent()
                self.openPermissionSheet(trigger: .pastePick)
                return
            }
            list.enterAndRead(frontPID: frontPID)
        }
        controller.onLeaveOpenWindowsScope = { [weak self] in
            self?.windowActions?.cancelPending()
            self?.windowList?.leave()
        }
        controller.onWindowRowAction = { [weak windowActions] kind, token in
            switch kind {
            case .minimizeWindow:
                windowActions?.minimize(token: token)
            case .fullScreenWindow:
                windowActions?.fullScreen(token: token)
            case .closeWindow:
                windowActions?.close(token: token)
            case .hideApp:
                windowActions?.hideApp(token: token)
            default:
                break
            }
        }

        wireMenuItems(
            coreClient: coreClient,
            controller: controller,
            executor: executor,
            runningApps: runningApps,
            paths: paths,
            timing: timing
        )
    }

    private func wireMenuItems(
        coreClient: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        runningApps: RunningApps,
        paths: DataPaths,
        timing: @escaping @Sendable (String) -> Void
    ) {
        let log = services.log
        let menuSession = NavigationSession<MenuSessionTable>(makeEmpty: { MenuSessionTable() })
        let menuAccess = SystemMenuAccess()
        let reader = MenuReader(
            session: menuSession,
            access: menuAccess,
            feed: { [weak coreClient] iconKey, records throws(FlashError) in
                try coreClient?.setMenuItems(iconKey: iconKey, records)
            },
            recordMode: paths.switches.recordsSystemCommands,
            targetFileURL: paths.switches.windowTestTargetFile,
            log: log,
            timingLine: timing
        )
        reader.onReadStateChanged = { [weak controller] isReading, _ in
            guard let controller else { return }
            if isReading {
                controller.menuItemsEmptyText = "Reading menus\u{2026}"
            } else {
                controller.menuItemsEmptyText = "No menu items"
            }
            controller.refreshContent()
        }
        reader.onStatus = { [weak self] text in
            guard let self else { return }
            self.model.actionFinished(text, kind: .window)
            self.refreshStatus()
        }

        let press = MenuPress(
            session: menuSession,
            access: menuAccess,
            runningApps: runningApps,
            scheduler: services.scheduler,
            hideHandingOver: { [weak controller] pid in
                controller?.hideHandingOver(pid: pid)
            },
            strategy: { [weak controller] in
                controller?.strategy ?? shippedStrategy
            },
            recordMode: paths.switches.recordsSystemCommands,
            targetFileURL: paths.switches.windowTestTargetFile,
            log: log,
            timingLine: timing
        )
        press.onStatus = { [weak self] text in
            guard let self else { return }
            self.model.actionFinished(text, kind: .window)
            self.refreshStatus()
            self.controller?.showMessage()
        }

        self.menuReader = reader
        self.menuPress = press

        executor.onPressMenuItem = { [weak press] token in
            press?.press(token: token)
        }
        controller.onMenuItemsScope = { [weak self, weak controller] frontPID, _ in
            guard let self, let reader = self.menuReader else { return }
            if frontPID == 0 {
                controller?.menuItemsEmptyText = "No app in front"
                controller?.refreshContent()
                return
            }
            if frontPID == runningApps.currentProcessIdentifier {
                controller?.menuItemsEmptyText = "Flash's own menus are not listed"
                controller?.refreshContent()
                return
            }
            if !reader.isTrusted() {
                controller?.menuItemsEmptyText = "Flash needs Accessibility to read menus"
                controller?.refreshContent()
                self.openPermissionSheet(trigger: .pastePick)
                return
            }
            let iconKey = runningApps.instance(for: frontPID)?.bundleIdentifier ?? ""
            reader.enterAndRead(pid: frontPID, iconKey: iconKey)
        }
        controller.onLeaveMenuItemsScope = { [weak self] in
            self?.menuReader?.leave()
        }
    }
}
