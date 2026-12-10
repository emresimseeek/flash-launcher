import AppKit
@preconcurrency import ApplicationServices
import Foundation

/// An opaque menu UI element reference passed between `MenuReader`/`MenuPress` and `MenuAccess`.
public struct MenuHandle: @unchecked Sendable {
    /// Underlying AX element when backed by `SystemMenuAccess`.
    public let element: AXUIElement?
    /// Fake identifier used by unit tests.
    public let fakeID: UInt64
    /// Owning process id.
    public let pid: pid_t

    public init(element: AXUIElement?, fakeID: UInt64 = 0, pid: pid_t) {
        self.element = element
        self.fakeID = fakeID
        self.pid = pid
    }
}

/// Attributes read in one AX round trip for a single menu item element.
public struct MenuItemAttributes: Sendable {
    public let title: String
    public let isEnabled: Bool
    public let cmdChar: String?
    public let cmdVirtualKey: Int?
    public let cmdGlyph: Int?
    public let cmdModifiers: UInt32?
    public let markChar: String?
    /// The submenu element under this menu item, when it opens a submenu.
    public let submenu: MenuHandle?

    public init(
        title: String,
        isEnabled: Bool = true,
        cmdChar: String? = nil,
        cmdVirtualKey: Int? = nil,
        cmdGlyph: Int? = nil,
        cmdModifiers: UInt32? = nil,
        markChar: String? = nil,
        submenu: MenuHandle? = nil
    ) {
        self.title = title
        self.isEnabled = isEnabled
        self.cmdChar = cmdChar
        self.cmdVirtualKey = cmdVirtualKey
        self.cmdGlyph = cmdGlyph
        self.cmdModifiers = cmdModifiers
        self.markChar = markChar
        self.submenu = submenu
    }
}

/// Top-level menu bar item header (title and its child `AXMenu` element).
public struct MenuBarItemInfo: Sendable {
    public let title: String
    public let menu: MenuHandle?

    public init(title: String, menu: MenuHandle?) {
        self.title = title
        self.menu = menu
    }
}

/// Outcome of `AXUIElementPerformAction(_, kAXPressAction)` on a menu item.
public enum MenuPressOutcome: Equatable, Sendable {
    case pressed
    /// `kAXErrorCannotComplete` on a press: treated as sent and never retried because modal
    /// callbacks inside the target app may outlive the messaging timeout.
    case cannotComplete
}

/// Errors returned by `MenuAccess` actions.
public enum MenuActionError: Error, Equatable, Sendable {
    case invalidUIElement
    case notResponding
    case other(Int32)
}

/// Accessibility seam for reading and pressing another app's menu bar items.
public protocol MenuAccess: Sendable {
    func isTrusted() -> Bool
    func focusedWindowTitle(of pid: pid_t, timeout: Float) -> String?
    func menuBarItems(of pid: pid_t, timeout: Float) -> [MenuHandle]
    func readMenuBarItem(_ item: MenuHandle, timeout: Float) -> MenuBarItemInfo?
    func menuChildren(of menu: MenuHandle, timeout: Float) -> [MenuHandle]
    func readMenuItem(_ item: MenuHandle, timeout: Float) -> MenuItemAttributes?
    func isMenuItemEnabled(_ item: MenuHandle, timeout: Float) -> Result<Bool, MenuActionError>
    func pressMenuItem(_ item: MenuHandle, timeout: Float) -> Result<MenuPressOutcome, MenuActionError>
}

/// Live Accessibility implementation; never sets `AXManualAccessibility` or
/// `AXEnhancedUserInterface` on another app.
public final class SystemMenuAccess: MenuAccess, Sendable {
    public init() {}

    public func isTrusted() -> Bool {
        AXIsProcessTrusted()
    }

    public func focusedWindowTitle(of pid: pid_t, timeout: Float) -> String? {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, timeout)
        var winRef: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(app, kAXFocusedWindowAttribute as CFString, &winRef)
        guard err == .success, let winRef, CFGetTypeID(winRef) == AXUIElementGetTypeID() else {
            return nil
        }
        let win = winRef as! AXUIElement
        AXUIElementSetMessagingTimeout(win, timeout)
        var titleRef: CFTypeRef?
        let titleErr = AXUIElementCopyAttributeValue(win, kAXTitleAttribute as CFString, &titleRef)
        guard titleErr == .success, let title = titleRef as? String else { return nil }
        return title
    }

    public func menuBarItems(of pid: pid_t, timeout: Float) -> [MenuHandle] {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, timeout)
        var barRef: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(app, kAXMenuBarAttribute as CFString, &barRef)
        guard err == .success, let barRef, CFGetTypeID(barRef) == AXUIElementGetTypeID() else {
            return []
        }
        let bar = barRef as! AXUIElement
        AXUIElementSetMessagingTimeout(bar, timeout)
        return copyChildren(of: bar, pid: pid, timeout: timeout)
    }

    public func readMenuBarItem(_ item: MenuHandle, timeout: Float) -> MenuBarItemInfo? {
        guard let element = item.element else { return nil }
        AXUIElementSetMessagingTimeout(element, timeout)
        let attrs: CFArray = [kAXTitleAttribute as CFString, kAXChildrenAttribute as CFString] as CFArray
        var valuesRef: CFArray?
        let err = AXUIElementCopyMultipleAttributeValues(
            element, attrs, AXCopyMultipleAttributeOptions(rawValue: 0), &valuesRef
        )
        guard err == .success, let values = valuesRef as? [Any], values.count == 2 else {
            return nil
        }
        let title = (stringValue(values[0]) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !title.isEmpty else { return nil }
        let children = axElements(values[1])
        let menu = children.first.map { child -> MenuHandle in
            AXUIElementSetMessagingTimeout(child, timeout)
            return MenuHandle(element: child, pid: item.pid)
        }
        return MenuBarItemInfo(title: title, menu: menu)
    }

    public func menuChildren(of menu: MenuHandle, timeout: Float) -> [MenuHandle] {
        guard let element = menu.element else { return [] }
        AXUIElementSetMessagingTimeout(element, timeout)
        return copyChildren(of: element, pid: menu.pid, timeout: timeout)
    }

    public func readMenuItem(_ item: MenuHandle, timeout: Float) -> MenuItemAttributes? {
        guard let element = item.element else { return nil }
        AXUIElementSetMessagingTimeout(element, timeout)
        let attrs: CFArray =
            [
                kAXTitleAttribute as CFString,
                kAXEnabledAttribute as CFString,
                kAXMenuItemCmdCharAttribute as CFString,
                kAXMenuItemCmdVirtualKeyAttribute as CFString,
                kAXMenuItemCmdGlyphAttribute as CFString,
                kAXMenuItemCmdModifiersAttribute as CFString,
                kAXMenuItemMarkCharAttribute as CFString,
                kAXChildrenAttribute as CFString,
            ] as CFArray
        var valuesRef: CFArray?
        let err = AXUIElementCopyMultipleAttributeValues(
            element, attrs, AXCopyMultipleAttributeOptions(rawValue: 0), &valuesRef
        )
        guard err == .success, let values = valuesRef as? [Any], values.count == 8 else {
            return nil
        }
        guard let title = stringValue(values[0]), !title.isEmpty else {
            return nil
        }
        let isEnabled = boolValue(values[1]) ?? true
        let cmdChar = stringValue(values[2])
        let cmdVirtualKey = intValue(values[3])
        let cmdGlyph = intValue(values[4])
        let cmdModifiers = intValue(values[5]).map { UInt32(truncatingIfNeeded: $0) }
        let markChar = stringValue(values[6])
        let children = axElements(values[7])
        let submenu = children.first.map { child -> MenuHandle in
            AXUIElementSetMessagingTimeout(child, timeout)
            return MenuHandle(element: child, pid: item.pid)
        }
        return MenuItemAttributes(
            title: title,
            isEnabled: isEnabled,
            cmdChar: cmdChar,
            cmdVirtualKey: cmdVirtualKey,
            cmdGlyph: cmdGlyph,
            cmdModifiers: cmdModifiers,
            markChar: markChar,
            submenu: submenu
        )
    }

    public func isMenuItemEnabled(_ item: MenuHandle, timeout: Float) -> Result<Bool, MenuActionError> {
        guard let element = item.element else { return .failure(.invalidUIElement) }
        AXUIElementSetMessagingTimeout(element, timeout)
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(element, kAXEnabledAttribute as CFString, &ref)
        switch err {
        case .success:
            if let num = ref as? NSNumber {
                return .success(num.boolValue)
            }
            return .success(true)
        case .invalidUIElement:
            return .failure(.invalidUIElement)
        case .cannotComplete:
            return .failure(.notResponding)
        case .attributeUnsupported, .noValue:
            return .success(true)
        default:
            return .failure(.other(err.rawValue))
        }
    }

    public func pressMenuItem(_ item: MenuHandle, timeout: Float) -> Result<MenuPressOutcome, MenuActionError> {
        guard let element = item.element else { return .failure(.invalidUIElement) }
        AXUIElementSetMessagingTimeout(element, timeout)
        let err = AXUIElementPerformAction(element, kAXPressAction as CFString)
        switch err {
        case .success:
            return .success(.pressed)
        case .cannotComplete:
            return .success(.cannotComplete)
        case .invalidUIElement:
            return .failure(.invalidUIElement)
        default:
            return .failure(.other(err.rawValue))
        }
    }

    private func copyChildren(of element: AXUIElement, pid: pid_t, timeout: Float) -> [MenuHandle] {
        var childrenRef: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &childrenRef)
        guard err == .success, let childrenRef else { return [] }
        return axElements(childrenRef).map { child in
            AXUIElementSetMessagingTimeout(child, timeout)
            return MenuHandle(element: child, pid: pid)
        }
    }

    private func isAXErrorValue(_ value: Any) -> Bool {
        let cf = value as CFTypeRef
        guard CFGetTypeID(cf) == AXValueGetTypeID() else { return false }
        let axVal = cf as! AXValue
        return AXValueGetType(axVal) == .axError
    }

    private func stringValue(_ value: Any) -> String? {
        if value is NSNull || isAXErrorValue(value) { return nil }
        return value as? String
    }

    private func boolValue(_ value: Any) -> Bool? {
        if value is NSNull || isAXErrorValue(value) { return nil }
        return (value as? NSNumber)?.boolValue
    }

    private func intValue(_ value: Any) -> Int? {
        if value is NSNull || isAXErrorValue(value) { return nil }
        return (value as? NSNumber)?.intValue
    }

    private func axElements(_ value: Any) -> [AXUIElement] {
        if value is NSNull || isAXErrorValue(value) { return [] }
        guard let array = value as? [Any] else { return [] }
        var out: [AXUIElement] = []
        out.reserveCapacity(array.count)
        for item in array {
            let cf = item as CFTypeRef
            if CFGetTypeID(cf) == AXUIElementGetTypeID() {
                out.append(cf as! AXUIElement)
            }
        }
        return out
    }
}
