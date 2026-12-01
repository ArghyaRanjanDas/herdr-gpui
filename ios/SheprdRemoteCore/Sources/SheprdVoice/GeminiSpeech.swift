import Foundation

/// Gemini's speech generation, streamed: server-sent events whose JSON
/// carries base64 pieces of 24 kHz 16-bit mono PCM. `fetch` turns them
/// into a WAV stream `StreamingSpeech` starts on with the first piece.
public enum GeminiSpeech {
    /// The prebuilt voices and the style Google gives each.
    public static let voices: [(id: String, style: String)] = [
        ("Kore", "Firm"), ("Puck", "Upbeat"), ("Charon", "Informative"), ("Zephyr", "Bright"),
        ("Fenrir", "Excitable"), ("Leda", "Youthful"), ("Orus", "Firm"), ("Aoede", "Breezy"),
        ("Callirrhoe", "Easy-going"), ("Autonoe", "Bright"), ("Enceladus", "Breathy"), ("Iapetus", "Clear"),
        ("Umbriel", "Easy-going"), ("Algieba", "Smooth"), ("Despina", "Smooth"), ("Erinome", "Clear"),
        ("Algenib", "Gravelly"), ("Rasalgethi", "Informative"), ("Laomedeia", "Upbeat"), ("Achernar", "Soft"),
        ("Alnilam", "Firm"), ("Schedar", "Even"), ("Gacrux", "Mature"), ("Pulcherrima", "Forward"),
        ("Achird", "Friendly"), ("Zubenelgenubi", "Casual"), ("Vindemiatrix", "Gentle"), ("Sadachbia", "Lively"),
        ("Sadaltager", "Knowledgeable"), ("Sulafat", "Warm"),
    ]

    /// The most a response may hold: base64 makes it a third larger than
    /// the audio, about 12 minutes of it.
    static let limit = 48 * 1024 * 1024

    /// Flash-Lite, Google's quickest speech model, streamed.
    public static let endpoint =
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.8-flash-lite-tts:streamGenerateContent?alt=sse"

    public static func body(_ words: String, voice: String) throws -> Data {
        try JSONSerialization.data(withJSONObject: [
            "contents": [["role": "user", "parts": [["text": words]]]],
            "generationConfig": [
                "responseModalities": ["AUDIO"],
                "speechConfig": ["voiceConfig": ["prebuiltVoiceConfig": ["voiceName": voice]]],
            ],
        ])
    }

    /// The audio pieces in one event's JSON, with their MIME types.
    static func pieces(_ json: Data) throws -> [(mime: String, audio: Data)] {
        struct Event: Decodable {
            struct Candidate: Decodable { let content: Content? }
            struct Content: Decodable { let parts: [Part]? }
            struct Part: Decodable { let inlineData: Blob? }
            struct Blob: Decodable { let mimeType: String?; let data: String }
            struct Problem: Decodable { let code: Int?; let message: String? }
            let candidates: [Candidate]?
            let error: Problem?
        }
        let event = try JSONDecoder().decode(Event.self, from: json)
        if let error = event.error {
            throw StreamingSpeech.Failure.response(error.code ?? 500, error.message.map { String($0.prefix(300)) })
        }
        return try (event.candidates ?? []).flatMap { $0.content?.parts ?? [] }.compactMap(\.inlineData).map {
            guard let audio = Data(base64Encoded: $0.data) else { throw StreamingSpeech.Failure.invalid }
            return ($0.mimeType ?? "", audio)
        }
    }

    /// The rate in a MIME type such as `audio/L16;codec=pcm;rate=24000`.
    static func rate(_ mime: String) -> Int {
        let named = mime.split(separator: ";").lazy
            .compactMap { part -> Int? in
                let part = part.trimmingCharacters(in: .whitespaces)
                return part.hasPrefix("rate=") ? Int(part.dropFirst(5)) : nil
            }.first
        return named.flatMap { (8_000...192_000).contains($0) ? $0 : nil } ?? 24_000
    }

    /// Starts `request` now and yields a WAV stream, a piece per event as
    /// it arrives. Ending the stream's reader cancels it.
    public nonisolated static func fetch(_ request: URLRequest, session: URLSession) -> AsyncThrowingStream<Data, Error> {
        let (stream, sink) = AsyncThrowingStream.makeStream(of: Data.self)
        let task = Task {
            do {
                let (bytes, response) = try await session.bytes(for: request)
                let status = (response as? HTTPURLResponse)?.statusCode ?? 0
                guard (200..<300).contains(status) else {
                    throw StreamingSpeech.Failure.response(status, await ProviderMessage.read(bytes))
                }
                var total = 0
                var started = false
                for try await line in bytes.lines {
                    total += line.utf8.count
                    guard total <= limit else { throw StreamingSpeech.Failure.invalid }
                    guard line.hasPrefix("data:") else { continue }
                    for piece in try pieces(Data(line.dropFirst(5).utf8)) where !piece.audio.isEmpty {
                        if !started {
                            started = true
                            if !WAV.matches(piece.audio) { sink.yield(WAV.header(rate: rate(piece.mime))) }
                        }
                        sink.yield(piece.audio)
                    }
                }
                guard started else { throw StreamingSpeech.Failure.invalid }
                sink.finish()
            } catch {
                sink.finish(throwing: error)
            }
        }
        sink.onTermination = { _ in task.cancel() }
        return stream
    }
}
