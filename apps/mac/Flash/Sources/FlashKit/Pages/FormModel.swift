import FlashCore
import Foundation
import Observation

/// Observable form state for a pushed plugin form page, keyed by `fieldNo`.
@MainActor
@Observable
public final class PluginFormModel {
    public struct FieldItem: Identifiable, Sendable {
        public let fieldNo: UInt32
        public let kind: FormFieldKind
        public let id: String
        public let title: String
        public let isRequired: Bool
        public let withTime: Bool
        public let supportsSuggest: Bool
        public let allowMultiple: Bool
        public let canChooseDirectories: Bool
        public let canChooseFiles: Bool
        public let limit: UInt32
        public let placeholder: String
        public let info: String
        public let options: [(value: String, title: String)]
    }

    public let title: String
    public let submitTitle: String
    public let fields: [FieldItem]

    public var textValues: [UInt32: String] = [:]
    public var boolValues: [UInt32: Bool] = [:]
    public var tagValues: [UInt32: Set<String>] = [:]
    public var dateValues: [UInt32: Date] = [:]
    public var dateEnabled: [UInt32: Bool] = [:]
    public var recipientValues: [UInt32: [String]] = [:]
    public var attachmentPaths: [UInt32: [String]] = [:]

    public var errors: [UInt32: String] = [:]
    public var formError: String?
    public var suggestions: [UInt32: [(title: String, value: String)]] = [:]
    public var isSubmitting = false
    public var isDirty = false

    private let timeZone: TimeZone

    public init(records: [FormRecord], timeZone: TimeZone = .current) {
        self.timeZone = timeZone
        var title = ""
        var submitTitle = "Submit"
        var fieldRecs: [FormRecord] = []
        var optionsByField: [UInt32: [(value: String, title: String)]] = [:]
        var defaultTagsByField: [UInt32: Set<String>] = [:]

        for rec in records {
            switch rec.kind {
            case .title: title = rec.title
            case .submit: submitTitle = rec.title
            case .field: fieldRecs.append(rec)
            case .option:
                optionsByField[rec.fieldNo, default: []].append((rec.id, rec.title))
                if rec.isDefaultOn {
                    defaultTagsByField[rec.fieldNo, default: []].insert(rec.id)
                }
            }
        }

        self.title = title
        self.submitTitle = submitTitle
        self.fields = fieldRecs.compactMap { rec in
            guard let kind = rec.fieldKind else { return nil }
            let parts = rec.hint.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false)
            let placeholder = parts.first.map(String.init) ?? ""
            let info = parts.count > 1 ? String(parts[1]) : ""
            return FieldItem(
                fieldNo: rec.fieldNo,
                kind: kind,
                id: rec.id,
                title: rec.title,
                isRequired: rec.isRequired,
                withTime: rec.withTime,
                supportsSuggest: rec.supportsSuggest,
                allowMultiple: rec.allowMultiple,
                canChooseDirectories: rec.canChooseDirectories,
                canChooseFiles: rec.canChooseFiles,
                limit: rec.limit,
                placeholder: placeholder,
                info: info,
                options: optionsByField[rec.fieldNo] ?? []
            )
        }

        for rec in fieldRecs {
            guard let kind = rec.fieldKind else { continue }
            switch kind {
            case .text, .textArea, .number, .choice, .password:
                textValues[rec.fieldNo] = rec.value
            case .toggle:
                boolValues[rec.fieldNo] = rec.isDefaultOn
            case .tags:
                tagValues[rec.fieldNo] = defaultTagsByField[rec.fieldNo] ?? []
            case .date:
                if !rec.value.isEmpty, let parsed = Self.parseDate(rec.value, withTime: rec.withTime) {
                    dateValues[rec.fieldNo] = parsed
                    dateEnabled[rec.fieldNo] = true
                } else {
                    dateValues[rec.fieldNo] = Date()
                    dateEnabled[rec.fieldNo] = false
                }
            case .recipients:
                let lines = rec.value.split(separator: "\n").map(String.init).filter { !$0.isEmpty }
                recipientValues[rec.fieldNo] = lines
            case .attachments, .filePicker:
                attachmentPaths[rec.fieldNo] = []
            case .description:
                break
            }
        }
    }

    /// Applies a fresh `[PageStateRecord]` list from `Core.pageState`.
    public func apply(state: [PageStateRecord]) {
        errors.removeAll()
        formError = nil
        suggestions.removeAll()
        isSubmitting = false
        for rec in state {
            switch rec.kind {
            case .error:
                if rec.fieldNo == PageStateRecord.noField {
                    formError = rec.text
                } else {
                    errors[rec.fieldNo] = rec.text
                }
            case .suggestion:
                suggestions[rec.fieldNo, default: []].append((rec.text, rec.value))
            case .submitting:
                isSubmitting = true
            }
        }
    }

    /// Encodes all non-description fields into `FlashFormValue` wire text format.
    public func encodeValues() -> [String: String] {
        var out: [String: String] = [:]
        for field in fields {
            switch field.kind {
            case .text, .textArea, .number, .choice, .password:
                out[field.id] = textValues[field.fieldNo] ?? ""
            case .toggle:
                out[field.id] = (boolValues[field.fieldNo] ?? false) ? "1" : "0"
            case .tags:
                let picked = tagValues[field.fieldNo] ?? []
                let ordered = field.options.map(\.value).filter { picked.contains($0) }
                out[field.id] = ordered.joined(separator: "\n")
            case .date:
                if dateEnabled[field.fieldNo] == true, let date = dateValues[field.fieldNo] {
                    out[field.id] = Self.formatDate(
                        date, withTime: field.withTime, timeZone: timeZone)
                } else {
                    out[field.id] = ""
                }
            case .recipients:
                out[field.id] = (recipientValues[field.fieldNo] ?? []).joined(separator: "\n")
            case .attachments, .filePicker:
                out[field.id] = (attachmentPaths[field.fieldNo] ?? []).joined(separator: "\n")
            case .description:
                break
            }
        }
        return out
    }

    public static func formatDate(_ date: Date, withTime: Bool, timeZone: TimeZone) -> String {
        let fmt = ISO8601DateFormatter()
        fmt.timeZone = timeZone
        fmt.formatOptions = withTime ? [.withInternetDateTime] : [.withFullDate]
        return fmt.string(from: date)
    }

    private static func parseDate(_ text: String, withTime: Bool) -> Date? {
        let fmt = ISO8601DateFormatter()
        fmt.formatOptions = withTime ? [.withInternetDateTime] : [.withFullDate]
        return fmt.date(from: text)
    }
}
