import Foundation

/// A file explicitly published on the computer that owns this conversation.
public struct SharedFileLink: Identifiable, Equatable, Sendable {
    public let id: String
    public let filename: String

    public init?(_ url: URL) {
        let prefix = "sheprd://file/"
        guard url.absoluteString.hasPrefix(prefix) else { return nil }
        let key = String(url.absoluteString.dropFirst(prefix.count))
        guard key.utf8.count > 37, key.utf8.count <= 217 else { return nil }
        let uuid = String(key.prefix(36))
        guard UUID(uuidString: uuid)?.uuidString.lowercased() == uuid,
              key.dropFirst(36).first == "-" else { return nil }
        let name = String(key.dropFirst(37))
        guard !name.isEmpty, name != ".", name != "..",
              name.utf8.allSatisfy({ (65...90).contains($0) || (97...122).contains($0) ||
                  (48...57).contains($0) || [45, 46, 95].contains($0) })
        else { return nil }
        id = key
        filename = name
    }
}
