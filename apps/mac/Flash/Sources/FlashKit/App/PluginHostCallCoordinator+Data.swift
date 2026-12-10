import FlashCore
import Foundation

extension PluginHostCallCoordinator {
    func handleRemindersList(_ request: PluginHostCallRequest) {
        guard let store = reminderStore else {
            replyRaw(request.reqID, status: .unavailable, payload: "{}")
            return
        }
        guard store.authorizationStatus() == .authorized else {
            replyRaw(request.reqID, status: .denied, payload: "{}")
            return
        }
        store.readOpen { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .loaded(let items, _, _, _):
                let encoded: [[String: Any]] = items.prefix(200).map { item in
                    var row: [String: Any] = [
                        "id": item.id,
                        "title": item.title,
                        "list": item.listName,
                        "completed": false,
                    ]
                    if let day = item.dueLocalDay {
                        let secondsPerDay: Int64 = 86_400
                        let secondsPerMinute: Int64 = 60
                        let msPerSecond: Int64 = 1_000
                        let minuteOfDay = Int64(item.dueLocalMinute ?? 0)
                        let epochSeconds = Int64(day) * secondsPerDay + minuteOfDay * secondsPerMinute
                        row["dueMs"] = epochSeconds * msPerSecond
                    }
                    return row
                }
                self.replyJSON(request.reqID, status: .ok, object: ["reminders": encoded])
            case .failed:
                self.replyRaw(request.reqID, status: .error, payload: "{}")
            }
        }
    }

    func handleRemindersCreate(_ request: PluginHostCallRequest) {
        guard let store = reminderStore else {
            replyRaw(request.reqID, status: .unavailable, payload: "{}")
            return
        }
        guard store.authorizationStatus() == .authorized else {
            replyRaw(request.reqID, status: .denied, payload: "{}")
            return
        }
        let params = Self.parseJSONObject(request.payload)
        let title = ((params["title"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !title.isEmpty else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        store.add(title: title) { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .ok:
                self.replyJSON(request.reqID, status: .ok, object: ["id": ""])
            case .noDefaultList, .notFound:
                self.replyRaw(request.reqID, status: .unavailable, payload: "{}")
            case .failed:
                self.replyRaw(request.reqID, status: .error, payload: "{}")
            }
        }
    }

    func handleContactsSearch(_ request: PluginHostCallRequest) {
        guard let source = contactSource else {
            replyRaw(request.reqID, status: .unavailable, payload: "{}")
            return
        }
        guard source.authorizationStatus() == .authorized else {
            replyRaw(request.reqID, status: .denied, payload: "{}")
            return
        }
        let params = Self.parseJSONObject(request.payload)
        let needle = ((params["query"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let limit = min(max((params["limit"] as? Int) ?? 20, 1), 50)
        source.readContacts { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .loaded(let records, _, _):
                struct GroupedContact {
                    var id: String
                    var name: String
                    var company: String
                    var emails: [String] = []
                    var phones: [String] = []
                }
                var order: [String] = []
                var byKey: [String: GroupedContact] = [:]
                for rec in records {
                    let key = "\(rec.name)\u{0}\(rec.organization)"
                    if byKey[key] == nil {
                        order.append(key)
                        byKey[key] = GroupedContact(id: rec.token, name: rec.name, company: rec.organization)
                    }
                    switch rec.valueKind {
                    case .email:
                        byKey[key]?.emails.append(rec.value)
                    case .phone:
                        byKey[key]?.phones.append(rec.value)
                    }
                }
                var matches: [[String: Any]] = []
                for key in order {
                    guard let contact = byKey[key] else { continue }
                    if !needle.isEmpty {
                        let hit =
                            contact.name.lowercased().contains(needle)
                            || contact.company.lowercased().contains(needle)
                            || contact.emails.contains(where: { $0.lowercased().contains(needle) })
                            || contact.phones.contains(where: { $0.lowercased().contains(needle) })
                        if !hit { continue }
                    }
                    var row: [String: Any] = [
                        "id": contact.id,
                        "name": contact.name,
                        "emails": contact.emails,
                        "phones": contact.phones,
                    ]
                    if !contact.company.isEmpty {
                        row["company"] = contact.company
                    }
                    matches.append(row)
                    if matches.count >= limit { break }
                }
                self.replyJSON(request.reqID, status: .ok, object: ["contacts": matches])
            case .failed:
                self.replyRaw(request.reqID, status: .error, payload: "{}")
            }
        }
    }

    private func getLookups() -> (any LookupServices)? {
        if let existing = lookupServices {
            return existing
        }
        guard let created = makeLookupServices?() else { return nil }
        lookupServices = created
        return created
    }

    func handleTranslate(_ request: PluginHostCallRequest) {
        guard let svc = getLookups() else {
            replyJSON(request.reqID, status: .ok, object: ["text": NSNull()])
            return
        }
        let params = Self.parseJSONObject(request.payload)
        let text = (params["text"] as? String) ?? ""
        let to = (params["to"] as? String) ?? ""
        let from = (params["from"] as? String) ?? ""
        guard !text.isEmpty, !to.isEmpty else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        Task { @MainActor [weak self] in
            let outcome = await svc.translate(
                text, languages: LanguageSettings(targetCode: to, secondaryCode: from))
            guard let self else { return }
            if outcome.status == .ok, !outcome.result.isEmpty {
                var obj: [String: Any] = ["text": outcome.result]
                if !outcome.fromName.isEmpty {
                    obj["detectedFrom"] = outcome.fromName
                }
                self.replyJSON(request.reqID, status: .ok, object: obj)
            } else {
                self.replyJSON(request.reqID, status: .ok, object: ["text": NSNull()])
            }
        }
    }

    func handleDefineWord(_ request: PluginHostCallRequest) {
        guard let svc = getLookups() else {
            replyJSON(request.reqID, status: .ok, object: ["definition": NSNull()])
            return
        }
        let params = Self.parseJSONObject(request.payload)
        let word = ((params["word"] as? String) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !word.isEmpty else {
            replyRaw(request.reqID, status: .error, payload: "{}")
            return
        }
        Task { @MainActor [weak self] in
            let outcome = await svc.define(word)
            guard let self else { return }
            if outcome.status == .ok, !outcome.result.isEmpty {
                self.replyJSON(request.reqID, status: .ok, object: ["definition": outcome.result])
            } else {
                self.replyJSON(request.reqID, status: .ok, object: ["definition": NSNull()])
            }
        }
    }
}
