import Foundation

extension AppDelegate {
    func wireCleanKeyboard(access: PostEventAccess, executor: ActionExecutor, paths: DataPaths) {
        let controller = CleanKeyboardController(
            access: access,
            tap: paths.switches.recordsSystemCommands
                ? RecordingCleanKeyboardTap { [weak probe] line in probe?.write(line) }
                : LiveCleanKeyboardTap(log: services.log),
            overlayHost: LiveCleanKeyboardOverlayHost(orderWindow: services.orderWindow),
            scheduler: services.scheduler,
            log: services.log
        )
        controller.onMissingAccessibility = { [weak self] in
            self?.openPermissionSheet(trigger: .pastePick)
        }
        self.cleanKeyboard = controller
        executor.onCleanKeyboard = { [weak controller] _ in
            controller?.activate()
        }
    }

    func teardownSmallWinsAndTransientScopes() {
        cleanKeyboard?.stop()
        cleanKeyboard = nil
        controller?.onCancelSelection = nil
        controller?.onOpenWindowsScope = nil
        controller?.onLeaveOpenWindowsScope = nil
        controller?.onWindowRowAction = nil
        controller?.onMenuItemsScope = nil
        controller?.onLeaveMenuItemsScope = nil
    }
}
