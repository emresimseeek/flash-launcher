import CoreGraphics
import FlashCore
import Foundation
import Vision

/// Result of reading text from an image file on disk.
public enum RecognizedText: Equatable, Sendable {
    /// Recognition completed; `lines` are ordered top-to-bottom then left-to-right (possibly empty).
    case read(lines: [String])
    /// The file was missing, unreadable, or the OS rejected recognition.
    case notRead
}

/// Normalized (`[0, 1]`, lower-left origin) bounding box and top candidate of one recognized line.
public struct TextObservationBox: Equatable, Sendable {
    public let text: String
    public let boundingBox: CGRect

    public init(text: String, boundingBox: CGRect) {
        self.text = text
        self.boundingBox = boundingBox
    }
}

/// Reads text lines in reading order from an image URL.
public protocol TextRecognizing: Sendable {
    func recognize(_ url: URL, level: ImageTextLevel) -> RecognizedText
}

extension TextRecognizing {
    public func recognize(_ url: URL) -> RecognizedText {
        recognize(url, level: .accurate)
    }
}

/// Per-request Vision runner seam; tests replace it without instantiating Vision frameworks.
public protocol VisionTextSession: Sendable {
    func recognizeObservations(
        at url: URL,
        level: ImageTextLevel,
        preferredLanguages: [String]
    ) throws -> [TextObservationBox]
}

/// Live Vision session creating one `VNRecognizeTextRequest` and one `VNImageRequestHandler` per call
/// and releasing both before returning.
public struct LiveVisionTextSession: VisionTextSession {
    public init() {}

    public func recognizeObservations(
        at url: URL,
        level: ImageTextLevel,
        preferredLanguages: [String]
    ) throws -> [TextObservationBox] {
        do {
            return try performRecognition(at: url, level: level, preferredLanguages: preferredLanguages)
        } catch  where level == .accurate {
            // When macOS's Neural Engine / E5 runtime rejects `.accurate` (for example under
            // background execution restrictions), fall back to `.fast` so OCR still succeeds.
            return try performRecognition(at: url, level: .fast, preferredLanguages: preferredLanguages)
        }
    }

    private func performRecognition(
        at url: URL,
        level: ImageTextLevel,
        preferredLanguages: [String]
    ) throws -> [TextObservationBox] {
        let request = VNRecognizeTextRequest()
        switch level {
        case .accurate:
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = true
        case .fast:
            request.recognitionLevel = .fast
            request.usesLanguageCorrection = false
        }
        let supported = (try? request.supportedRecognitionLanguages()) ?? []
        let chosen = VisionTextRecognizer.preferredSupportedLanguages(
            preferred: preferredLanguages,
            supported: supported
        )
        if !chosen.isEmpty {
            request.recognitionLanguages = chosen
            // Keep explicit preferred languages fast (~80 ms) instead of triggering Vision's
            // 33-language auto-detection pass (~30-50 s on macOS).
            request.automaticallyDetectsLanguage = false
        } else {
            request.automaticallyDetectsLanguage = true
        }
        let handler = VNImageRequestHandler(url: url, options: [:])
        try handler.perform([request])
        return (request.results ?? []).compactMap { observation in
            guard let text = observation.topCandidates(1).first?.string else { return nil }
            return TextObservationBox(text: text, boundingBox: observation.boundingBox)
        }
    }
}

/// On-device Vision OCR configured lazily per request; holds no Vision objects at rest.
public struct VisionTextRecognizer: TextRecognizing {
    private let preferredLanguages: @Sendable () -> [String]
    private let makeSession: @Sendable () -> any VisionTextSession

    public init(
        preferredLanguages: @escaping @Sendable () -> [String] = { Locale.preferredLanguages },
        makeSession: @escaping @Sendable () -> any VisionTextSession = { LiveVisionTextSession() }
    ) {
        self.preferredLanguages = preferredLanguages
        self.makeSession = makeSession
    }

    public func recognize(_ url: URL, level: ImageTextLevel) -> RecognizedText {
        let path = url.path(percentEncoded: false)
        guard FileManager.default.isReadableFile(atPath: path) else {
            return .notRead
        }
        do {
            let session = makeSession()
            let observations = try session.recognizeObservations(
                at: url,
                level: level,
                preferredLanguages: preferredLanguages()
            )
            return .read(lines: Self.orderObservations(observations))
        } catch {
            return .notRead
        }
    }

    /// Orders lower-left normalized observations top-to-bottom (grouping same visual row by vertical
    /// overlap/center distance) and then left-to-right within each visual row.
    public static func orderObservations(_ observations: [TextObservationBox]) -> [String] {
        let sortedByY =
            observations
            .filter { !$0.text.isEmpty }
            .sorted { lhs, rhs in
                if lhs.boundingBox.midY != rhs.boundingBox.midY {
                    return lhs.boundingBox.midY > rhs.boundingBox.midY
                }
                return lhs.boundingBox.minX < rhs.boundingBox.minX
            }
        var lines: [[TextObservationBox]] = []
        for box in sortedByY {
            if let lastRow = lines.last, let anchor = lastRow.first,
                Self.belongsToSameRow(box, anchor: anchor)
            {
                lines[lines.count - 1].append(box)
            } else {
                lines.append([box])
            }
        }
        var ordered: [String] = []
        ordered.reserveCapacity(sortedByY.count)
        for row in lines {
            let leftToRight = row.sorted { lhs, rhs in
                if lhs.boundingBox.minX != rhs.boundingBox.minX {
                    return lhs.boundingBox.minX < rhs.boundingBox.minX
                }
                return lhs.boundingBox.midY > rhs.boundingBox.midY
            }
            for item in leftToRight {
                ordered.append(item.text)
            }
        }
        return ordered
    }

    /// Matches the user's preferred language identifiers against Vision's supported identifiers in
    /// preference order without duplicates.
    public static func preferredSupportedLanguages(preferred: [String], supported: [String]) -> [String] {
        var result: [String] = []
        var seen: Set<String> = []
        for pref in preferred {
            if let matched = matchLanguage(pref, in: supported), seen.insert(matched).inserted {
                result.append(matched)
            }
        }
        return result
    }

    private static func belongsToSameRow(_ candidate: TextObservationBox, anchor: TextObservationBox) -> Bool {
        let h = min(candidate.boundingBox.height, anchor.boundingBox.height)
        return abs(candidate.boundingBox.midY - anchor.boundingBox.midY) * 2 <= h
    }

    private static func matchLanguage(_ preference: String, in supported: [String]) -> String? {
        if let exact = supported.first(where: { $0.caseInsensitiveCompare(preference) == .orderedSame }) {
            return exact
        }
        let prefLang = Locale.Language(identifier: preference)
        let prefMinimal = prefLang.minimalIdentifier
        if let minimal = supported.first(where: {
            Locale.Language(identifier: $0).minimalIdentifier.caseInsensitiveCompare(prefMinimal) == .orderedSame
        }) {
            return minimal
        }
        guard let prefCode = prefLang.languageCode?.identifier.lowercased() else { return nil }
        let prefScript = prefLang.script?.identifier.lowercased()
        return supported.first { candidate in
            let candLang = Locale.Language(identifier: candidate)
            guard candLang.languageCode?.identifier.lowercased() == prefCode else { return false }
            let candScript = candLang.script?.identifier.lowercased()
            return prefScript == nil || candScript == nil || prefScript == candScript
        }
    }
}
