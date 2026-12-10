import Foundation

/// Formats plain note text into the HTML body accepted by Apple Notes' `body` property.
public enum NotesBody {
    private static let wrapperTagOverhead = "<div></div>".utf8.count

    /// Escapes `&`, `<`, `>`, and `"`, preserving multi-line breaks (`\r\n`, `\n`, `\r`) as
    /// `<div>...</div>` paragraphs (`<div><br></div>` for blank lines) and keeping single-line text
    /// as `"<div>...</div>"`.
    public static func html(for text: String) -> String {
        let lines = splitLines(text)
        if lines.count == 1 {
            return "<div>\(escapeHTML(lines[0]))</div>"
        }
        var out = ""
        out.reserveCapacity(text.utf8.count + lines.count * wrapperTagOverhead)
        for line in lines {
            out.append("<div>")
            if line.isEmpty {
                out.append("<br>")
            } else {
                out.append(escapeHTML(line))
            }
            out.append("</div>")
        }
        return out
    }

    private static func splitLines(_ text: String) -> [String] {
        var lines: [String] = []
        var current = ""
        var prevWasCR = false
        for scalar in text.unicodeScalars {
            if scalar == "\n" {
                if !prevWasCR {
                    lines.append(current)
                    current.removeAll(keepingCapacity: true)
                }
                prevWasCR = false
            } else if scalar == "\r" {
                lines.append(current)
                current.removeAll(keepingCapacity: true)
                prevWasCR = true
            } else {
                prevWasCR = false
                current.unicodeScalars.append(scalar)
            }
        }
        lines.append(current)
        return lines
    }

    private static func escapeHTML(_ text: String) -> String {
        var escaped = ""
        escaped.reserveCapacity(text.utf8.count)
        for ch in text {
            switch ch {
            case "&": escaped.append("&amp;")
            case "<": escaped.append("&lt;")
            case ">": escaped.append("&gt;")
            case "\"": escaped.append("&quot;")
            default: escaped.append(ch)
            }
        }
        return escaped
    }
}
