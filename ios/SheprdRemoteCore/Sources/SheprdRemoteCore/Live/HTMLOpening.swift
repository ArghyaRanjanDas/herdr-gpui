import Foundation

/// The real tags at the start of an HTML page, read as a browser reads
/// them: comments, quoted attribute values, and the text of scripts and
/// styles are never taken for tags. Only what a moved page's base needs:
/// where its `<head>` tag ends, and the value of its first `<base href>`.
struct HTMLOpening {
    /// Just past the `>` of the first `<head>` tag.
    var headEnd: Int?
    /// The bytes of the first `<base>` tag's `href` value, quotes left out.
    var baseHref: Range<Int>?

    /// Reads `lower`, the page's opening with ASCII letters lowered.
    init(_ lower: Data) {
        let bytes = [UInt8](lower)
        var at = 0
        func starts(_ text: String, _ index: Int) -> Bool {
            let pattern = Array(text.utf8)
            return index + pattern.count <= bytes.count && Array(bytes[index..<index + pattern.count]) == pattern
        }
        func find(_ text: String, from index: Int) -> Int? {
            var index = index
            while index < bytes.count {
                if starts(text, index) { return index }
                index += 1
            }
            return nil
        }
        func isName(_ byte: UInt8) -> Bool {
            (97...122).contains(byte) || (48...57).contains(byte) || byte == UInt8(ascii: "-")
        }
        func isSpace(_ byte: UInt8) -> Bool {
            byte == 32 || (9...13).contains(byte)
        }
        while at < bytes.count, headEnd == nil || baseHref == nil {
            guard bytes[at] == UInt8(ascii: "<") else { at += 1; continue }
            if starts("<!--", at) {
                guard let end = find("-->", from: at + 4) else { return }
                at = end + 3
                continue
            }
            let closing = at + 1 < bytes.count && bytes[at + 1] == UInt8(ascii: "/")
            var index = at + (closing ? 2 : 1)
            let nameStart = index
            while index < bytes.count, isName(bytes[index]) { index += 1 }
            guard index > nameStart, (97...122).contains(bytes[nameStart]) else { at += 1; continue }
            let name = String(decoding: bytes[nameStart..<index], as: UTF8.self)
            // The tag's attributes, up to its unquoted `>`.
            var href: Range<Int>?
            while index < bytes.count, bytes[index] != UInt8(ascii: ">") {
                if isSpace(bytes[index]) || bytes[index] == UInt8(ascii: "/") { index += 1; continue }
                let attributeStart = index
                while index < bytes.count, !isSpace(bytes[index]), !"=>/".utf8.contains(bytes[index]) { index += 1 }
                let attribute = String(decoding: bytes[attributeStart..<index], as: UTF8.self)
                while index < bytes.count, isSpace(bytes[index]) { index += 1 }
                guard index < bytes.count, bytes[index] == UInt8(ascii: "=") else { continue }
                index += 1
                while index < bytes.count, isSpace(bytes[index]) { index += 1 }
                guard index < bytes.count else { break }
                let value: Range<Int>
                if bytes[index] == UInt8(ascii: "\"") || bytes[index] == UInt8(ascii: "'") {
                    let quote = bytes[index]
                    let valueStart = index + 1
                    guard let end = bytes[valueStart...].firstIndex(of: quote) else { return }
                    value = valueStart..<end
                    index = end + 1
                } else {
                    let valueStart = index
                    while index < bytes.count, !isSpace(bytes[index]), bytes[index] != UInt8(ascii: ">") { index += 1 }
                    value = valueStart..<index
                }
                if attribute == "href", href == nil { href = value }
            }
            guard index < bytes.count else { return }
            let tagEnd = index + 1
            at = tagEnd
            if closing { continue }
            switch name {
            case "head" where headEnd == nil:
                headEnd = tagEnd
            case "base" where baseHref == nil:
                baseHref = href
            case "script", "style":
                // Raw text: nothing in it is a tag, up to its own end tag.
                guard let end = find("</" + name, from: tagEnd) else { return }
                at = end
            default:
                break
            }
        }
    }
}
