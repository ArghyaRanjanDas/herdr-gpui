import Foundation

/// What a voice provider said when it refused a request, from the error
/// bodies they send: ElevenLabs' `detail`, OpenAI-style `error.message`,
/// Deepgram's `err_msg`, or a plain `message`. At most 300 characters.
public enum ProviderMessage {
    public static func read(_ body: Data) -> String? {
        guard let json = try? JSONSerialization.jsonObject(with: body) as? [String: Any] else {
            let text = String(decoding: body.prefix(300), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            return text.isEmpty || text.hasPrefix("<") ? nil : text
        }
        let detail = json["detail"]
        let message = (detail as? [String: Any])?["message"] as? String
            ?? detail as? String
            ?? (json["error"] as? [String: Any])?["message"] as? String
            ?? json["error"] as? String
            ?? json["err_msg"] as? String
            ?? json["message"] as? String
        return message.map { String($0.prefix(300)) }
    }

    /// The start of an error body still arriving, up to 4 KiB.
    public static func read(_ bytes: URLSession.AsyncBytes) async -> String? {
        var body = Data()
        do {
            for try await byte in bytes {
                body.append(byte)
                if body.count >= 4096 { break }
            }
        } catch {}
        return read(body)
    }
}

/// ElevenLabs keys, whose list shows each key's ID beside its name: the
/// ID looks like a key but ElevenLabs refuses it, with HTTP 400.
public enum ElevenLabsKey {
    /// Whether `key` is not a key ElevenLabs issues now, which start with
    /// `sk_`: most likely the ID copied from the list of keys.
    public static func looksLikeID(_ key: String) -> Bool {
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        return !key.isEmpty && !key.hasPrefix("sk_")
    }

    public static let notTheID = "This looks like the key's ID. Paste the key itself, which starts with sk_: ElevenLabs shows it only once, when the key is created."

    /// The permissions a restricted key needs, for speaking and listening.
    public static let speakingPermissions = "If you restrict the key on ElevenLabs, allow Text to Speech, and Voices: Read for Load My Voices. Voice mode transcribing with ElevenLabs also needs Speech to Text."
    public static let listeningPermissions = "If you restrict the key on ElevenLabs, allow Speech to Text."
}
