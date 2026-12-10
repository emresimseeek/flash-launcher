import AppKit
import CoreGraphics

/// Converts a CoreGraphics window rectangle (upper-left origin on the primary display) into
/// AppKit screen coordinates (lower-left origin on the primary display, whose top is `primaryMaxY`).
public func flipWindowBoundsToAppKit(_ cgRect: CGRect, primaryMaxY: CGFloat) -> CGRect {
    CGRect(
        x: cgRect.origin.x,
        y: primaryMaxY - cgRect.origin.y - cgRect.size.height,
        width: cgRect.size.width,
        height: cgRect.size.height
    )
}

/// Pure screen picker for `[launcher] show_on`: mouse screen, primary screen (`screens[0]`), or
/// the screen holding the largest intersection with `frontWindowFrame` (falling back to the mouse
/// rule when no front window intersects any screen).
public func choosePanelScreen(
    policy: ShowOnPolicy,
    screens: [ScreenFrames],
    mouse: CGPoint,
    mainScreen: ScreenFrames?,
    frontWindowFrame: CGRect?
) -> ScreenFrames? {
    switch policy {
    case .mouse:
        return panelScreen(screens: screens, mouse: mouse, mainScreen: mainScreen)
    case .primary:
        return screens.first ?? mainScreen
    case .activeWindow:
        if let windowFrame = frontWindowFrame,
            let best = screenWithLargestIntersection(screens: screens, rect: windowFrame)
        {
            return best
        }
        return panelScreen(screens: screens, mouse: mouse, mainScreen: mainScreen)
    }
}

private func screenWithLargestIntersection(screens: [ScreenFrames], rect: CGRect) -> ScreenFrames? {
    var bestScreen: ScreenFrames?
    var bestArea: CGFloat = 0
    for screen in screens {
        let overlap = screen.frame.intersection(rect)
        if overlap.isNull || overlap.isEmpty { continue }
        let area = overlap.width * overlap.height
        if area > bestArea {
            bestArea = area
            bestScreen = screen
        }
    }
    return bestScreen
}

/// Reads the frontmost normal window's AppKit-space bounds for `pid` without requesting window titles.
@MainActor
public func liveFrontWindowFrame(pid: pid_t, primaryMaxY: CGFloat) -> CGRect? {
    let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let rawList = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] else {
        return nil
    }
    for entry in rawList {
        guard let owner = entry[kCGWindowOwnerPID as String] as? NSNumber,
            owner.int32Value == pid,
            let layer = entry[kCGWindowLayer as String] as? NSNumber,
            layer.intValue == 0,
            let boundsDict = entry[kCGWindowBounds as String] as? NSDictionary
        else {
            continue
        }
        if let cgRect = CGRect(dictionaryRepresentation: boundsDict as CFDictionary) {
            return flipWindowBoundsToAppKit(cgRect, primaryMaxY: primaryMaxY)
        }
    }
    return nil
}

/// Live screen choice reading `NSScreen.screens` fresh on every show (screens are never cached).
@MainActor
public func livePanelScreen(policy: ShowOnPolicy) -> ScreenFrames? {
    let screens = NSScreen.screens.map(ScreenFrames.init)
    let mouse = NSEvent.mouseLocation
    let main = NSScreen.main.map(ScreenFrames.init)
    let frontFrame: CGRect?
    if policy == .activeWindow,
        let primaryMaxY = screens.first?.frame.maxY,
        let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier
    {
        frontFrame = liveFrontWindowFrame(pid: pid, primaryMaxY: primaryMaxY)
    } else {
        frontFrame = nil
    }
    return choosePanelScreen(
        policy: policy, screens: screens, mouse: mouse, mainScreen: main, frontWindowFrame: frontFrame)
}
