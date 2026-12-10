import AppKit
import Carbon
import CoreServices
import Foundation

/// Live macOS implementation of `AppleEventPlatform`.
public final class MacAppleEventPlatform: AppleEventPlatform {
    /// Seconds to wait for an Apple event reply before timing out; bounded so a stuck target
    /// cannot hold the serial command queue forever.
    public static let appleEventTimeoutSeconds: TimeInterval = 30

    public init() {}

    /// The loginwindow events go to the system process, addressed as the PSN `{0, kSystemProcess}`.
    public static func systemProcessDescriptor() -> NSAppleEventDescriptor? {
        var psn = ProcessSerialNumber(highLongOfPSN: 0, lowLongOfPSN: UInt32(kSystemProcess))
        return NSAppleEventDescriptor(
            descriptorType: DescType(typeProcessSerialNumber), bytes: &psn,
            length: MemoryLayout<ProcessSerialNumber>.size)
    }

    /// Builds the `NSAppleEventDescriptor` for `request`, including direct object, named
    /// parameters, and `keyAERequestedType`. Returns nil if any descriptor cannot be built.
    public static func makeEventDescriptor(for request: AppleEventRequest) -> NSAppleEventDescriptor? {
        guard let target = addressDescriptor(for: request.target) else { return nil }
        let event = NSAppleEventDescriptor.appleEvent(
            withEventClass: request.eventClass, eventID: request.eventID, targetDescriptor: target,
            returnID: AEReturnID(kAutoGenerateReturnID), transactionID: AETransactionID(kAnyTransactionID))
        if let directObject = request.directObject {
            guard let desc = makeValueDescriptor(directObject) else { return nil }
            event.setParam(desc, forKeyword: AEKeyword(keyDirectObject))
        }
        for (keyword, value) in request.parameters.sorted(by: { $0.key < $1.key }) {
            guard let desc = makeValueDescriptor(value) else { return nil }
            event.setParam(desc, forKeyword: AEKeyword(keyword))
        }
        if let requestedType = request.requestedType {
            event.setParam(
                NSAppleEventDescriptor(typeCode: OSType(requestedType)),
                forKeyword: AEKeyword(keyAERequestedType))
        }
        return event
    }

    private static func addressDescriptor(for target: AppleEventTarget) -> NSAppleEventDescriptor? {
        switch target {
        case .bundle(let id):
            return NSAppleEventDescriptor(bundleIdentifier: id)
        case .frontApp(let id):
            guard !id.isEmpty else { return nil }
            return NSAppleEventDescriptor(bundleIdentifier: id)
        case .systemProcess:
            return systemProcessDescriptor()
        }
    }

    private static func makeValueDescriptor(_ value: AppleEventValue) -> NSAppleEventDescriptor? {
        switch value {
        case .specifier(let path):
            return makeSpecifier(path: path)
        case .specifiers(let paths):
            let list = NSAppleEventDescriptor.list()
            for (index, path) in paths.enumerated() {
                guard let spec = makeSpecifier(path: path) else { return nil }
                // NSAppleEventDescriptor list indices are one-based.
                list.insert(spec, at: index + 1)
            }
            return list
        case .text(let string):
            return NSAppleEventDescriptor(string: string)
        case .integer(let value):
            return NSAppleEventDescriptor(int32: value)
        case .double(let value):
            return NSAppleEventDescriptor(double: value)
        case .boolean(let flag):
            return NSAppleEventDescriptor(boolean: flag)
        case .typeCode(let code):
            return NSAppleEventDescriptor(typeCode: code)
        case .record(let fields):
            let record = NSAppleEventDescriptor.record()
            for (keyword, fieldValue) in fields.sorted(by: { $0.key < $1.key }) {
                guard let desc = makeValueDescriptor(fieldValue) else { return nil }
                record.setDescriptor(desc, forKeyword: AEKeyword(keyword))
            }
            return record
        }
    }

    /// Wraps each step in an `obj ` specifier record from the root container outward,
    /// matching `AEObjects.h` (`want`, `form`, `seld`, `from`).
    private static func makeSpecifier(path: SpecifierPath) -> NSAppleEventDescriptor? {
        var container: NSAppleEventDescriptor
        switch path.root {
        case .application:
            container = NSAppleEventDescriptor.null()
        case .fileURL(let url):
            container = NSAppleEventDescriptor(fileURL: url)
        }
        for step in path.steps {
            let record = NSAppleEventDescriptor.record()
            switch step {
            case .property(let code):
                record.setDescriptor(
                    NSAppleEventDescriptor(typeCode: OSType(cProperty)), forKeyword: AEKeyword(keyAEDesiredClass))
                record.setDescriptor(
                    NSAppleEventDescriptor(enumCode: OSType(formPropertyID)), forKeyword: AEKeyword(keyAEKeyForm))
                record.setDescriptor(NSAppleEventDescriptor(typeCode: code), forKeyword: AEKeyword(keyAEKeyData))
            case .element(let classCode, let target):
                record.setDescriptor(
                    NSAppleEventDescriptor(typeCode: classCode), forKeyword: AEKeyword(keyAEDesiredClass))
                switch target {
                case .index(let index):
                    record.setDescriptor(
                        NSAppleEventDescriptor(enumCode: OSType(formAbsolutePosition)),
                        forKeyword: AEKeyword(keyAEKeyForm))
                    record.setDescriptor(
                        NSAppleEventDescriptor(int32: index), forKeyword: AEKeyword(keyAEKeyData))
                case .all:
                    var ordinal = OSType(kAEAll)
                    guard
                        let ordinalDesc = NSAppleEventDescriptor(
                            descriptorType: DescType(typeAbsoluteOrdinal),
                            bytes: &ordinal,
                            length: MemoryLayout<OSType>.size)
                    else { return nil }
                    record.setDescriptor(
                        NSAppleEventDescriptor(enumCode: OSType(formAbsolutePosition)),
                        forKeyword: AEKeyword(keyAEKeyForm))
                    record.setDescriptor(ordinalDesc, forKeyword: AEKeyword(keyAEKeyData))
                case .id(let specID):
                    record.setDescriptor(
                        NSAppleEventDescriptor(enumCode: OSType(formUniqueID)), forKeyword: AEKeyword(keyAEKeyForm))
                    let dataDesc: NSAppleEventDescriptor =
                        switch specID {
                        case .text(let idText): NSAppleEventDescriptor(string: idText)
                        case .integer(let idNum): NSAppleEventDescriptor(int32: idNum)
                        }
                    record.setDescriptor(dataDesc, forKeyword: AEKeyword(keyAEKeyData))
                }
            }
            record.setDescriptor(container, forKeyword: AEKeyword(keyAEContainer))
            guard let coerced = record.coerce(toDescriptorType: DescType(typeObjectSpecifier)) else { return nil }
            container = coerced
        }
        return container
    }

    /// Decodes a reply's direct object according to `expected`. Exposed for unit tests.
    public static func decodeReply(
        directObject: NSAppleEventDescriptor?, expected: AppleEventExpectedReply
    ) -> AppleEventReply {
        switch expected {
        case .none:
            return AppleEventReply(status: 0)
        case .boolean:
            // Only read booleanValue after coercing to typeBoolean: booleanValue returns false on
            // error, which would silently misread a missing reply as false.
            guard let coerced = directObject?.coerce(toDescriptorType: DescType(typeBoolean)) else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            return AppleEventReply(status: 0, boolean: coerced.booleanValue)
        case .text:
            if isMissingDescriptor(directObject) {
                return AppleEventReply(status: 0, text: nil)
            }
            guard let directObject, isTextDescriptor(directObject), let value = directObject.stringValue else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            return AppleEventReply(status: 0, text: value)
        case .texts:
            guard let directObject else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            if directObject.descriptorType == DescType(typeAEList) {
                var items: [String] = []
                let count = directObject.numberOfItems
                items.reserveCapacity(count)
                if count > 0 {
                    for index in 1...count {
                        guard let elem = directObject.atIndex(index), isTextDescriptor(elem),
                            let value = elem.stringValue
                        else {
                            return AppleEventReply(status: Int32(errAECoercionFail))
                        }
                        items.append(value)
                    }
                }
                return AppleEventReply(status: 0, texts: items)
            }
            if isTextDescriptor(directObject), let value = directObject.stringValue {
                return AppleEventReply(status: 0, texts: [value])
            }
            return AppleEventReply(status: Int32(errAECoercionFail))
        case .list:
            if isMissingDescriptor(directObject) {
                return AppleEventReply(status: 0, list: [])
            }
            guard let directObject, let value = decodeReplyValue(directObject) else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            if case .list(let items) = value {
                return AppleEventReply(status: 0, list: items)
            }
            return AppleEventReply(status: 0, list: [value])
        case .listOf(let kind):
            return decodeTypedList(directObject: directObject, kind: kind)
        case .specifier:
            guard let directObject, let path = decodeSpecifier(from: directObject) else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            return AppleEventReply(status: 0, specifier: path)
        case .fileURLs:
            guard let directObject else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            if directObject.descriptorType == DescType(typeAEList) {
                var urls: [URL] = []
                let count = directObject.numberOfItems
                urls.reserveCapacity(count)
                if count > 0 {
                    for index in 1...count {
                        if let url = directObject.atIndex(index)?.fileURLValue {
                            urls.append(url)
                        }
                    }
                }
                return AppleEventReply(status: 0, fileURLs: urls)
            }
            if let url = directObject.fileURLValue {
                return AppleEventReply(status: 0, fileURLs: [url])
            }
            return AppleEventReply(status: Int32(errAECoercionFail))
        case .enumCode:
            guard let directObject,
                directObject.descriptorType == DescType(typeEnumerated),
                directObject.enumCodeValue != 0
            else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            return AppleEventReply(status: 0, enumCode: directObject.enumCodeValue)
        case .double:
            if isMissingDescriptor(directObject) {
                return AppleEventReply(status: 0, doubleValue: nil)
            }
            guard let coerced = directObject?.coerce(toDescriptorType: DescType(typeIEEE64BitFloatingPoint)) else {
                return AppleEventReply(status: Int32(errAECoercionFail))
            }
            return AppleEventReply(status: 0, doubleValue: coerced.doubleValue)
        }
    }

    private static func isMissingDescriptor(_ descriptor: NSAppleEventDescriptor?) -> Bool {
        guard let descriptor else { return false }
        let type = descriptor.descriptorType
        if type == DescType(typeNull) {
            return true
        }
        return type == DescType(typeType) && descriptor.typeCodeValue == OSType(cMissingValue)
    }

    private static func decodeReplyValue(_ descriptor: NSAppleEventDescriptor) -> AppleEventReplyValue? {
        if isMissingDescriptor(descriptor) {
            return .missing
        }
        let type = descriptor.descriptorType
        if type == DescType(typeAEList) {
            var items: [AppleEventReplyValue] = []
            let count = descriptor.numberOfItems
            items.reserveCapacity(count)
            if count > 0 {
                for index in 1...count {
                    guard let elem = descriptor.atIndex(index), let decoded = decodeReplyValue(elem) else {
                        return nil
                    }
                    items.append(decoded)
                }
            }
            return .list(items)
        }
        if isTextDescriptor(descriptor), let value = descriptor.stringValue {
            return .text(value)
        }
        if type == DescType(typeSInt32)
            || type == DescType(typeSInt16)
            || type == DescType(typeSInt64)
            || type == DescType(typeIEEE64BitFloatingPoint),
            let coerced = descriptor.coerce(toDescriptorType: DescType(typeSInt32))
        {
            return .integer(coerced.int32Value)
        }
        return nil
    }

    private static func isTextDescriptor(_ descriptor: NSAppleEventDescriptor) -> Bool {
        let type = descriptor.descriptorType
        return type == DescType(typeUnicodeText)
            || type == DescType(typeUTF8Text)
            || type == DescType(typeChar)
            || type == DescType(typeUTF16ExternalRepresentation)
    }

    private static func decodeTypedList(
        directObject: NSAppleEventDescriptor?, kind: AppleEventListElementKind
    ) -> AppleEventReply {
        if isMissingDescriptor(directObject) {
            return AppleEventReply(status: 0, list: [])
        }
        guard let directObject,
            let listDesc = directObject.coerce(toDescriptorType: DescType(typeAEList))
        else {
            return AppleEventReply(status: Int32(errAECoercionFail))
        }
        var items: [AppleEventReplyValue] = []
        let count = listDesc.numberOfItems
        items.reserveCapacity(count)
        if count > 0 {
            for index in 1...count {
                guard let elem = listDesc.atIndex(index),
                    let decoded = decodeTypedListElement(elem, kind: kind)
                else {
                    return AppleEventReply(status: Int32(errAECoercionFail))
                }
                items.append(decoded)
            }
        }
        return AppleEventReply(status: 0, list: items)
    }

    private static func decodeTypedListElement(
        _ descriptor: NSAppleEventDescriptor, kind: AppleEventListElementKind
    ) -> AppleEventReplyValue? {
        if isMissingDescriptor(descriptor) {
            return .missing
        }
        switch kind {
        case .text:
            guard isTextDescriptor(descriptor), let value = descriptor.stringValue else {
                return nil
            }
            return .text(value)
        case .date:
            guard let coerced = descriptor.coerce(toDescriptorType: DescType(typeLongDateTime)),
                let date = coerced.dateValue
            else {
                return nil
            }
            return .date(date)
        case .boolean:
            let type = descriptor.descriptorType
            guard type == DescType(typeBoolean) || type == DescType(typeTrue) || type == DescType(typeFalse),
                let coerced = descriptor.coerce(toDescriptorType: DescType(typeBoolean))
            else {
                return nil
            }
            return .boolean(coerced.booleanValue)
        }
    }

    private static func decodeSpecifier(from descriptor: NSAppleEventDescriptor) -> SpecifierPath? {
        var current: NSAppleEventDescriptor? = descriptor
        var reversedSteps: [SpecifierStep] = []
        while let desc = current, reversedSteps.count < 8 {
            if desc.descriptorType == DescType(typeNull) {
                return SpecifierPath(root: .application, steps: reversedSteps.reversed())
            }
            guard desc.descriptorType == DescType(typeObjectSpecifier),
                let classCode = desc.forKeyword(AEKeyword(keyAEDesiredClass))?.typeCodeValue,
                classCode != 0,
                let form = desc.forKeyword(AEKeyword(keyAEKeyForm))?.enumCodeValue,
                form != 0,
                let keyData = desc.forKeyword(AEKeyword(keyAEKeyData)),
                let container = desc.forKeyword(AEKeyword(keyAEContainer))
            else {
                return nil
            }
            guard let step = decodeSpecifierStep(classCode: classCode, form: form, keyData: keyData) else {
                return nil
            }
            reversedSteps.append(step)
            current = container
        }
        return nil
    }

    private static func decodeSpecifierStep(
        classCode: FourCharCode, form: OSType, keyData: NSAppleEventDescriptor
    ) -> SpecifierStep? {
        switch form {
        case OSType(formPropertyID):
            let prop = keyData.typeCodeValue
            return prop == 0 ? nil : .property(prop)
        case OSType(formUniqueID):
            if isTextDescriptor(keyData), let idText = keyData.stringValue {
                return .element(classCode, id: idText)
            }
            if keyData.descriptorType == DescType(typeSInt32) {
                return .element(classCode, id: .integer(keyData.int32Value))
            }
            return nil
        case OSType(formAbsolutePosition):
            if keyData.descriptorType == DescType(typeAbsoluteOrdinal) {
                let raw = keyData.data
                if raw.count == MemoryLayout<OSType>.size {
                    let ordinal = raw.withUnsafeBytes { $0.loadUnaligned(as: OSType.self) }
                    if ordinal == OSType(kAEAll) {
                        return .everyElement(classCode)
                    }
                }
                return nil
            }
            if keyData.descriptorType == DescType(typeSInt32) {
                return .element(classCode, index: keyData.int32Value)
            }
            return nil
        default:
            return nil
        }
    }

    /// Decodes a reply Apple event, returning `keyErrorNumber` (`'errn'`) before checking `keyDirectObject`.
    /// Exposed for unit tests.
    public static func decodeReplyEvent(
        _ reply: NSAppleEventDescriptor, expected: AppleEventExpectedReply
    ) -> AppleEventReply {
        if let errDesc = reply.paramDescriptor(forKeyword: AEKeyword(keyErrorNumber)),
            let coerced = errDesc.coerce(toDescriptorType: DescType(typeSInt32)),
            coerced.int32Value != 0
        {
            return AppleEventReply(status: coerced.int32Value)
        }
        return decodeReply(
            directObject: reply.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)),
            expected: expected)
    }

    public func send(_ request: AppleEventRequest) -> AppleEventReply {
        guard let event = Self.makeEventDescriptor(for: request) else {
            return AppleEventReply(status: Int32(paramErr))
        }
        do {
            let reply = try event.sendEvent(
                options: request.waitsForReply ? .defaultOptions : .noReply,
                timeout: request.timeoutSeconds ?? Self.appleEventTimeoutSeconds)
            if !request.waitsForReply {
                return AppleEventReply(status: 0)
            }
            return Self.decodeReplyEvent(reply, expected: request.expectedReply)
        } catch {
            return AppleEventReply(status: Int32((error as NSError).code))
        }
    }

    public func automationPermission(_ request: AppleEventRequest, askUserIfNeeded: Bool) -> Int32 {
        // AppleEvents.h: "Do not call this function on your main thread because it may take
        // arbitrarily long".
        guard let target = Self.addressDescriptor(for: request.target), let address = target.aeDesc else {
            return Int32(paramErr)
        }
        return AEDeterminePermissionToAutomateTarget(address, request.eventClass, request.eventID, askUserIfNeeded)
    }

    public func isRunning(bundleID: String) -> Bool {
        !NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).isEmpty
    }

    /// Builds the `NSWorkspace.OpenConfiguration` used when starting a target hidden.
    public static func hiddenOpenConfiguration(
        hides: Bool = false, addsToRecentItems: Bool = true
    ) -> NSWorkspace.OpenConfiguration {
        let configuration = NSWorkspace.OpenConfiguration()
        // Never bring the launched app forward or steal focus during a background start.
        configuration.activates = false
        if hides {
            configuration.hides = true
        }
        configuration.addsToRecentItems = addsToRecentItems
        return configuration
    }

    public func startHidden(
        bundleID: String,
        hides: Bool,
        addsToRecentItems: Bool,
        done: @escaping @MainActor (Bool) -> Void
    ) {
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else {
            Task { @MainActor in done(false) }
            return
        }
        let configuration = Self.hiddenOpenConfiguration(hides: hides, addsToRecentItems: addsToRecentItems)
        NSWorkspace.shared.openApplication(at: url, configuration: configuration) { app, error in
            let started = app != nil && error == nil
            Task { @MainActor in done(started) }
        }
    }
}
