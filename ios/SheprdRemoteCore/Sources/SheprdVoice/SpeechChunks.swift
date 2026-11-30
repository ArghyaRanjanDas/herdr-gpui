import Foundation

/// Cuts an answer that is still arriving into pieces to read aloud, so
/// speech starts with the first sentence instead of the whole answer.
/// The first piece is one sentence, for a quick start; later ones gather
/// sentences up to a paragraph, so each request carries enough to sound
/// natural and the next one is fetched while this one plays.
public struct SpeechChunks: Sendable {
    /// How much text, in characters, the pieces after the first gather.
    public static let gather = 220
    /// The longest a piece grows without a sentence end, as a run-on
    /// list would, before it is cut at a space.
    public static let longest = 600

    /// How much of the answer was handed out, in characters.
    public private(set) var taken = 0
    private var given = 0
    /// Whether the text taken so far ended inside a code block, which a
    /// piece cut at a blank line in it leaves open for the next.
    private var inCode = false

    public init() {}

    /// The pieces now complete in `answer`, the whole text so far. Text
    /// that replaces what was taken rather than following it starts over
    /// from where it differs.
    public mutating func next(in answer: String) -> [String] {
        let characters = Array(answer)
        if taken > characters.count { taken = characters.count }
        var pieces: [String] = []
        while let end = cut(characters, from: taken) {
            push(characters[taken..<end], into: &pieces)
            taken = end
        }
        return pieces
    }

    /// The rest of `answer` once it is complete.
    public mutating func finish(_ answer: String) -> [String] {
        var pieces = next(in: answer)
        let characters = Array(answer)
        if taken < characters.count {
            push(characters[taken...], into: &pieces)
            taken = characters.count
        }
        return pieces
    }

    private mutating func push(_ text: ArraySlice<Character>, into pieces: inout [String]) {
        let spoken = Self.speakable(String(text), inCode: &inCode)
        guard !spoken.isEmpty else { return }
        pieces.append(spoken)
        given += 1
    }

    /// Where the piece starting at `start` ends, when it is complete.
    private func cut(_ text: [Character], from start: Int) -> Int? {
        let want = given == 0 ? 1 : Self.gather
        var lastSentence: Int?
        var index = start
        while index < text.count {
            let character = text[index]
            // A blank line ends a paragraph: always a place to stop.
            if character == "\n", index + 1 < text.count, text[index + 1] == "\n" {
                return index + 2
            }
            if ".!?".contains(character) {
                let next = index + 1
                // A sentence ends where a space or a new line follows, not
                // in "v1.2" or "e.g.x"; the end of the text may not be the
                // end of the sentence yet.
                if next < text.count, text[next] == " " || text[next] == "\n" {
                    lastSentence = next
                    if next - start >= want { return next }
                }
            }
            if index - start >= Self.longest {
                if let lastSentence { return lastSentence }
                if let space = text[start...index].lastIndex(of: " "), space > start { return space }
                return index
            }
            index += 1
        }
        return nil
    }

    /// `text` as a voice should read it: Markdown marks, code, links, and
    /// Sheprd's chat markup dropped or replaced by their words.
    public static func speakable(_ text: String) -> String {
        var inCode = false
        return speakable(text, inCode: &inCode)
    }

    /// `speakable` for a piece of a longer text: `inCode` says whether the
    /// text before it left a code block open, and is left as this one does.
    static func speakable(_ text: String, inCode: inout Bool) -> String {
        var lines: [String] = []
        for raw in text.split(separator: "\n", omittingEmptySubsequences: false) {
            var line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("```") {
                inCode.toggle()
                continue
            }
            // Code is for reading, and markup blocks (:::modal, ::wizz) are
            // for the screen.
            if inCode || line.hasPrefix(":::") || line.hasPrefix("::") { continue }
            while let first = line.first, "#>".contains(first) { line.removeFirst() }
            line = line.trimmingCharacters(in: .whitespaces)
            for marker in ["- ", "* ", "+ "] where line.hasPrefix(marker) {
                line.removeFirst(marker.count)
            }
            if let dot = line.firstIndex(of: "."), line[..<dot].allSatisfy(\.isNumber), !line[..<dot].isEmpty,
               line[line.index(after: dot)...].hasPrefix(" ") {
                line = String(line[line.index(dot, offsetBy: 2)...])
            }
            lines.append(line)
        }
        var spoken = lines.filter { !$0.isEmpty }.joined(separator: " ")
        // [words](target) and ![words](target) read as their words.
        spoken = spoken.replacingOccurrences(of: #"!?\[([^\]]*)\]\([^)]*\)"#, with: "$1", options: .regularExpression)
        // :big[words] and the like read as their words.
        spoken = spoken.replacingOccurrences(of: #":[a-z]+\[([^\]]*)\]"#, with: "$1", options: .regularExpression)
        spoken = spoken.replacingOccurrences(of: #"https?://\S+"#, with: "the link in the chat", options: .regularExpression)
        for mark in ["**", "__", "`", "~~"] { spoken = spoken.replacingOccurrences(of: mark, with: "") }
        spoken = spoken.replacingOccurrences(of: #"(^|\s)[*_]([^*_]+)[*_](?=\s|$|[.,!?])"#, with: "$1$2", options: .regularExpression)
        spoken = spoken.replacingOccurrences(of: #"\s+"#, with: " ", options: .regularExpression)
        return spoken.trimmingCharacters(in: .whitespaces)
    }
}
