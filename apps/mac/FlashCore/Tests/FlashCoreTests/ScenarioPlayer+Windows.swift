import Foundation

@testable import FlashCore

extension ScenarioPlayer {
    func windowOp(_ step: [String: Any], _ l: Int, rep: Int?) throws {
        let c = try core(l)
        let expect = step["expect"] as? [String: Any] ?? [:]
        switch step["op"] as? String ?? "" {
        case "window_place":
            try windowPlaceOp(step, expect, c)
        case "window_command_list":
            var list: [WindowCommandEntry] = []
            try checkStatus(step, call { list = try c.windowCommands() })
            if let wantCount = expect["count"] as? Int {
                try eq("count", list.count, wantCount)
            }
            if let wantKeys = expect["keys"] as? [String] {
                let gotKeys = list.map(\.itemKey)
                for key in wantKeys where !gotKeys.contains(key) {
                    throw fail("window_command_list missing \(key) in \(gotKeys)")
                }
            }
        case "window_command_add":
            let spec = try parseWindowSpec(step, rep: rep)
            var outID: Int64 = 0
            let status = call { outID = try c.addWindowCommand(spec) }
            try checkStatus(step, status)
            if status == "ok" {
                bind(step, .int(outID))
            }
        case "window_command_update":
            let id = try self.id(step["id"])
            let spec = try parseWindowSpec(step, rep: rep)
            try checkStatus(step, call { try c.updateWindowCommand(id, spec) })
        case "window_command_remove":
            let id = try self.id(step["id"])
            try checkStatus(step, call { try c.removeWindowCommand(id) })
        case "window_layout_save":
            try windowLayoutSaveOp(step, expect, c, rep: rep)
        case "window_layout_list":
            var list: [WindowLayout] = []
            try checkStatus(step, call { list = try c.windowLayouts() })
            if let wantNames = expect["names"] as? [String] {
                try eq("names", list.map(\.name), wantNames)
            }
            if let wantCount = expect["count"] as? Int {
                try eq("count", list.count, wantCount)
            }
        case "window_layout_remove":
            let id = try self.id(step["id"])
            try checkStatus(step, call { try c.removeWindowLayout(id) })
        default:
            throw fail("unknown window op")
        }
    }

    private func windowPlaceOp(_ step: [String: Any], _ expect: [String: Any], _ c: Core) throws {
        let screens = try parseWindowScreens(step["screens"])
        let win = try parseWindowRect(step["window"])
        let token = UInt64((step["token"] as? Int) ?? 0)
        let layoutID = step["layout_id"] != nil ? try self.id(step["layout_id"]) : 0
        let entry = UInt32((step["entry"] as? Int) ?? 0)
        let rawCmd = (step["command"] as? String) ?? ""
        let command: String
        if rawCmd.hasPrefix("$") {
            command = String(try self.id(rawCmd))
        } else {
            command = rawCmd
        }
        var result = WindowPlacement(screen: 0, frame: WindowRect(x: 0, y: 0, width: 0, height: 0), flags: [])
        let status = call {
            result = try c.windowPlace(
                WindowRequest(
                    screens: screens,
                    window: win,
                    windowToken: token,
                    command: command,
                    layoutID: layoutID,
                    entry: entry
                )
            )
        }
        try checkStatus(step, status)
        guard status == "ok" else { return }
        if let wantScreen = expect["screen"] as? Int {
            try eq("screen", Int(result.screen), wantScreen)
        }
        if let wantFrame = expect["frame"] as? [Any] {
            let want = try parseDoubles(wantFrame, count: 4)
            let got = [result.frame.x, result.frame.y, result.frame.width, result.frame.height]
            try eq("frame", got, want)
        }
        if let wantFlags = expect["flags"] as? [String] {
            var gotFlags: [String] = []
            if result.flags.contains(.unchanged) { gotFlags.append("unchanged") }
            if result.flags.contains(.nothingToRestore) { gotFlags.append("nothing_to_restore") }
            if result.flags.contains(.noOtherScreen) { gotFlags.append("no_other_screen") }
            try eq("flags", gotFlags, wantFlags)
        }
    }

    private func windowLayoutSaveOp(_ step: [String: Any], _ expect: [String: Any], _ c: Core, rep: Int?) throws {
        let name = try str(step["name"], rep: rep)
        let layoutID = step["layout_id"] != nil ? try self.id(step["layout_id"]) : 0
        let others: WindowLayoutOthers = (step["others"] as? String) == "minimize" ? .minimize : .leave
        let screens = try parseWindowScreens(step["screens"])
        let rawWins = (step["draft_windows"] as? [[Any]]) ?? []
        let windows = try rawWins.map { row -> WindowLayoutDraftWindow in
            guard row.count == 5, let app = row[0] as? String else {
                throw fail("draft_windows entry must be [app, x, y, w, h]")
            }
            let nums = try parseDoubles(Array(row[1...4]), count: 4)
            return WindowLayoutDraftWindow(
                app: app,
                frame: WindowRect(x: nums[0], y: nums[1], width: nums[2], height: nums[3])
            )
        }
        var saved = SavedWindowLayout(id: 0, dropped: 0)
        let status = call {
            saved = try c.saveWindowLayout(
                WindowLayoutDraft(layoutID: layoutID, name: name, others: others, screens: screens, windows: windows)
            )
        }
        try checkStatus(step, status)
        guard status == "ok" else { return }
        bind(step, .int(saved.id))
        if let wantDropped = expect["count"] as? Int {
            try eq("dropped", Int(saved.dropped), wantDropped)
        }
    }

    private func parseWindowSpec(_ step: [String: Any], rep: Int?) throws -> WindowCommandSpec {
        let name = try str(step["name"], rep: rep)
        let anchor = try parseWindowAnchor((step["anchor"] as? String) ?? "top_left")
        let width = try parseWindowLength(step["width"])
        let height = try parseWindowLength(step["height"])
        let offsetX =
            step["offset_x"] != nil ? try parseWindowLength(step["offset_x"]) : WindowLength(value: 0, unit: .percent)
        let offsetY =
            step["offset_y"] != nil ? try parseWindowLength(step["offset_y"]) : WindowLength(value: 0, unit: .percent)
        return WindowCommandSpec(
            name: name, anchor: anchor, width: width, height: height, offsetX: offsetX, offsetY: offsetY)
    }

    private func parseWindowAnchor(_ name: String) throws -> WindowAnchor {
        switch name {
        case "top_left": return .topLeft
        case "top": return .top
        case "top_right": return .topRight
        case "left": return .left
        case "center": return .center
        case "right": return .right
        case "bottom_left": return .bottomLeft
        case "bottom": return .bottom
        case "bottom_right": return .bottomRight
        default: throw fail("unknown anchor \(name)")
        }
    }

    private func parseWindowLength(_ raw: Any?) throws -> WindowLength {
        guard let arr = raw as? [Any], arr.count == 2, let unitName = arr[1] as? String else {
            throw fail("window length must be [value, unit]")
        }
        let val = try parseDouble(arr[0])
        let unit: WindowUnit = unitName == "points" ? .points : .percent
        return WindowLength(value: val, unit: unit)
    }

    private func parseWindowScreens(_ raw: Any?) throws -> [WindowScreen] {
        guard let rows = raw as? [[Any]] else { return [] }
        return try rows.map { row in
            let n = try parseDoubles(row, count: 9)
            return WindowScreen(
                frame: WindowRect(x: n[0], y: n[1], width: n[2], height: n[3]),
                visible: WindowRect(x: n[4], y: n[5], width: n[6], height: n[7]),
                scale: n[8]
            )
        }
    }

    private func parseWindowRect(_ raw: Any?) throws -> WindowRect {
        guard let arr = raw as? [Any] else { throw fail("window rect missing") }
        let n = try parseDoubles(arr, count: 4)
        return WindowRect(x: n[0], y: n[1], width: n[2], height: n[3])
    }

    private func parseDoubles(_ arr: [Any], count: Int) throws -> [Double] {
        guard arr.count == count else { throw fail("expected \(count) numbers") }
        return try arr.map(parseDouble)
    }

    private func parseDouble(_ value: Any) throws -> Double {
        if let d = value as? Double { return d }
        if let i = value as? Int { return Double(i) }
        if let n = value as? NSNumber { return n.doubleValue }
        throw fail("expected number")
    }
}
