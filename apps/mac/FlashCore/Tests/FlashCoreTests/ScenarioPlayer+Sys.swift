import CFlash
import Foundation

@testable import FlashCore

extension ScenarioPlayer {
    func runSys(_ op: String, _ step: [String: Any], _ e: [String: Any], _ l: Int) throws -> Bool {
        switch op {
        case "open_windows_set":
            let rows = step["records"] as? [[Any]] ?? []
            var records: [OpenWindowRecord] = []
            records.reserveCapacity(rows.count)
            for row in rows {
                guard row.count == 5,
                    let token = row[0] as? String,
                    let title = row[1] as? String,
                    let appName = row[2] as? String,
                    let iconKey = row[3] as? String,
                    let flags = row[4] as? Int
                else { throw fail("open_windows_set: bad record") }
                records.append(
                    OpenWindowRecord(
                        token: token,
                        title: title,
                        appName: appName,
                        iconKey: iconKey,
                        flags: OpenWindowFlags(rawValue: UInt32(flags))
                    )
                )
            }
            let c = try core(l)
            try checkStatus(step, call { try c.setOpenWindows(records) })
        case "contacts_set":
            let rows = step["records"] as? [[Any]] ?? []
            var records: [ContactRecord] = []
            records.reserveCapacity(rows.count)
            for row in rows {
                guard row.count == 7,
                    let token = row[0] as? String,
                    let name = row[1] as? String,
                    let organization = row[2] as? String,
                    let nickname = row[3] as? String,
                    let value = row[4] as? String,
                    let label = row[5] as? String,
                    let kindName = row[6] as? String
                else { throw fail("contacts_set: bad record") }
                let kind: ContactValueKind
                switch kindName {
                case "email": kind = .email
                case "phone": kind = .phone
                default: throw fail("contacts_set: bad value kind \(kindName)")
                }
                records.append(
                    ContactRecord(
                        token: token,
                        name: name,
                        organization: organization,
                        nickname: nickname,
                        value: value,
                        label: label,
                        valueKind: kind
                    )
                )
            }
            let c = try core(l)
            try checkStatus(step, call { try c.setContacts(records) })
        case "reminders_set":
            try setReminders(step, l)
        case "app_notes_set":
            try setAppNotes(step, l)
        case "menu_items_set":
            let iconKey = (step["icon_key"] as? String) ?? ""
            let rows = step["records"] as? [[Any]] ?? []
            var records: [MenuItemRecord] = []
            records.reserveCapacity(rows.count)
            for row in rows {
                guard row.count == 5,
                    let token = row[0] as? String,
                    let title = row[1] as? String,
                    let shortcut = row[3] as? String,
                    let flags = row[4] as? Int
                else { throw fail("menu_items_set: bad record") }
                let parent: UInt32?
                if row[2] is NSNull {
                    parent = nil
                } else if let p = row[2] as? Int {
                    parent = UInt32(p)
                } else {
                    throw fail("menu_items_set: bad parent")
                }
                records.append(
                    MenuItemRecord(
                        token: token,
                        title: title,
                        shortcut: shortcut,
                        parent: parent,
                        flags: MenuItemFlags(rawValue: UInt32(flags))
                    )
                )
            }
            let c = try core(l)
            try checkStatus(step, call { try c.setMenuItems(iconKey: iconKey, records) })
        case "lookup_answer":
            guard let kindName = step["kind"] as? String,
                let kind = parseLookupKind(kindName),
                let statusName = step["status"] as? String,
                let status = parseLookupStatus(statusName)
            else { throw fail("lookup_answer: bad kind or status") }
            let answer = LookupAnswer(
                kind: kind,
                status: status,
                source: (step["source"] as? String) ?? "",
                result: (step["result"] as? String) ?? "",
                term: (step["term"] as? String) ?? "",
                fromName: (step["from_name"] as? String) ?? "",
                toName: (step["to_name"] as? String) ?? ""
            )
            let c = try core(l)
            try checkStatus(step, call { try c.lookupAnswer(answer) })
        case "lookup_clear":
            let c = try core(l)
            try checkStatus(step, call { try c.clearLookups() })
        case "processes_set":
            let rows = step["records"] as? [[Any]] ?? []
            var records: [ProcessRecord] = []
            records.reserveCapacity(rows.count)
            for row in rows {
                guard row.count == 5,
                    let pid = row[0] as? Int,
                    let startUs = row[1] as? Int,
                    let name = row[2] as? String,
                    let ports = row[3] as? [Int],
                    let footprint = row[4] as? Int
                else { throw fail("processes_set: bad record") }
                records.append(
                    ProcessRecord(
                        pid: UInt32(pid),
                        startUs: UInt64(startUs),
                        footprintBytes: UInt64(footprint),
                        name: name,
                        iconKey: "",
                        ports: ports.map { UInt16($0) }
                    )
                )
            }
            let c = try core(l)
            try checkStatus(step, call { try c.setProcesses(records) })
        case "audio_devices_set":
            let rows = step["records"] as? [[Any]] ?? []
            var records: [AudioDeviceRecord] = []
            records.reserveCapacity(rows.count)
            for row in rows {
                guard row.count == 5,
                    let uid = row[0] as? String,
                    let name = row[1] as? String,
                    let directions = row[2] as? Int,
                    let transport = row[3] as? Int,
                    let flags = row[4] as? Int
                else { throw fail("audio_devices_set: bad record") }
                records.append(
                    AudioDeviceRecord(
                        uid: uid,
                        name: name,
                        directions: AudioDirections(rawValue: UInt32(directions)),
                        transport: AudioTransport(rawValue: UInt32(transport)) ?? .unknown,
                        flags: AudioDeviceFlags(rawValue: UInt32(flags))
                    )
                )
            }
            let c = try core(l)
            try checkStatus(step, call { try c.setAudioDevices(records) })
        case "timer_list":
            let c = try core(l)
            var list: [TimerRecord] = []
            let status = call { list = try c.timerList() }
            try checkStatus(step, status)
            if status == "ok", let want = e["timers"] as? [[Any]] {
                let got = list.map { ($0.kind.rawValue, $0.state.rawValue, $0.shortText) }
                try eq("timers count", got.count, want.count)
                for (i, w) in want.enumerated() {
                    guard w.count == 3,
                        let kind = w[0] as? Int,
                        let state = w[1] as? Int,
                        let shortText = w[2] as? String
                    else { throw fail("timer_list: bad expect") }
                    try eq("timer[\(i)].kind", Int(got[i].0), kind)
                    try eq("timer[\(i)].state", Int(got[i].1), state)
                    try eqs("timer[\(i)].short_text", got[i].2, shortText)
                }
            }
        case "snippet_render":
            let text = try str(step["text"])
            let utcOffset = Int32(step["utc_offset_s"] as? Int ?? 0)
            let unrecorded = step["unrecorded"] as? Bool ?? false
            var words = ""
            if let fixture = step["words"] as? String, fixture != "builtin" {
                let url = Scenarios.directory
                    .appending(path: "fixtures")
                    .appending(path: fixture)
                let raw = try String(contentsOf: url, encoding: .utf8)
                words = raw.replacingOccurrences(of: "\r\n", with: "\n")
                while words.hasSuffix("\n") { words.removeLast() }
            }
            let req = SnippetRenderRequest(
                utcOffsetSeconds: utcOffset,
                clipboardUnrecorded: unrecorded,
                dateWords: words
            )
            let c = try core(l)
            var rendered: RenderedSnippet?
            let status = call { rendered = try c.renderSnippet(text, request: req) }
            try checkStatus(step, status)
            if status == "ok", let rendered {
                if let want = e["text"] as? String {
                    try eqs("text", rendered.text, try expand(want))
                }
                if let want = e["cursor_at"] as? Int {
                    let byteOffset = rendered.text.utf8.distance(
                        from: rendered.text.utf8.startIndex, to: rendered.cursorAt)
                    try eq("cursor_at", byteOffset, want)
                }
                if let want = e["mode"] as? String {
                    let modeStr = rendered.mode == .paste ? "paste" : "type"
                    try eqs("mode", modeStr, want)
                }
            }
        case "timer_edit":
            guard let rawID = step["id"] as? Int, rawID >= 0 else {
                throw fail("timer_edit: bad id")
            }
            let editName = step["edit"] as? String ?? ""
            let edit: TimerEdit =
                switch editName {
                case "pause": .pause
                case "resume": .resume
                case "stop": .stop
                case "skip": .skip
                default: throw fail("timer_edit: unknown edit \(editName)")
                }
            let c = try core(l)
            try checkStatus(step, call { try c.editTimer(id: UInt64(rawID), edit: edit) })
        default:
            return false
        }
        return true
    }

    func parseLookupKind(_ name: String) -> LookupKind? {
        switch name {
        case "translate": .translate
        case "define": .define
        default: nil
        }
    }

    func parseLookupStatus(_ name: String) -> LookupStatus? {
        switch name {
        case "ok": .ok
        case "no_result": .noResult
        case "not_installed": .notInstalled
        case "unsupported": .unsupported
        case "same_language": .sameLanguage
        case "undetected": .undetected
        case "too_long": .tooLong
        case "failed": .failed
        default: nil
        }
    }

    private func setReminders(_ step: [String: Any], _ l: Int) throws {
        guard let today = step["today"] as? Int,
            let nowMinute = step["now_minute"] as? Int
        else { throw fail("reminders_set: missing today or now_minute") }
        let defaultList = try str(step["default_list"] ?? "")
        let rows = step["records"] as? [[Any]] ?? []
        var records: [ReminderRecord] = []
        records.reserveCapacity(rows.count)
        for row in rows {
            guard row.count == 6,
                let token = row[0] as? String,
                let title = row[1] as? String,
                let listName = row[2] as? String,
                let completed = row[5] as? Bool
            else { throw fail("reminders_set: bad record") }
            let dueDay: Int32?
            if row[3] is NSNull {
                dueDay = nil
            } else if let d = row[3] as? Int, Loader.isInt(row[3]) {
                dueDay = Int32(d)
            } else {
                throw fail("reminders_set: bad due day")
            }
            let dueMinute: UInt16?
            if row[4] is NSNull {
                dueMinute = nil
            } else if let m = row[4] as? Int, Loader.isInt(row[4]), m >= 0 && m <= Int(UInt16.max) {
                dueMinute = UInt16(m)
            } else {
                throw fail("reminders_set: bad due minute")
            }
            records.append(
                ReminderRecord(
                    token: token,
                    title: title,
                    listName: listName,
                    dueLocalDay: dueDay,
                    dueLocalMinute: dueMinute,
                    isCompleted: completed
                ))
        }
        let feed = ReminderFeed(
            todayLocalDay: Int32(today),
            nowLocalMinute: UInt32(nowMinute),
            defaultList: defaultList,
            records: records
        )
        let c = try core(l)
        try checkStatus(step, call { try c.setReminders(feed) })
    }

    private func setAppNotes(_ step: [String: Any], _ l: Int) throws {
        guard let today = step["today"] as? Int,
            let nowMinute = step["now_minute"] as? Int
        else { throw fail("app_notes_set: missing today or now_minute") }
        let defaultFolder = try str(step["default_folder"] ?? "")
        let rows = step["records"] as? [[Any]] ?? []
        var records: [AppNoteRecord] = []
        records.reserveCapacity(rows.count)
        for row in rows {
            guard row.count == 6,
                let token = row[0] as? String,
                let title = row[1] as? String,
                let folder = row[2] as? String,
                let locked = row[5] as? Bool
            else { throw fail("app_notes_set: bad record") }
            let day: Int32?
            if row[3] is NSNull {
                day = nil
            } else if let d = row[3] as? Int, Loader.isInt(row[3]) {
                day = Int32(d)
            } else {
                throw fail("app_notes_set: bad day")
            }
            let minute: UInt16?
            if row[4] is NSNull {
                minute = nil
            } else if let m = row[4] as? Int, Loader.isInt(row[4]), m >= 0 && m <= Int(UInt16.max) {
                minute = UInt16(m)
            } else {
                throw fail("app_notes_set: bad minute")
            }
            records.append(
                AppNoteRecord(
                    token: token,
                    title: title,
                    folder: folder,
                    modifiedLocalDay: day,
                    modifiedLocalMinute: minute,
                    isLocked: locked
                ))
        }
        let feed = AppNoteFeed(
            todayLocalDay: Int32(today),
            nowLocalMinute: UInt32(nowMinute),
            defaultFolder: defaultFolder,
            records: records
        )
        let c = try core(l)
        try checkStatus(step, call { try c.setAppNotes(feed) })
    }
}
