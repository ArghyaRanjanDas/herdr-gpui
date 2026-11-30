import Foundation

/// Cloud services that turn speech into text, the ones Moltis offers that
/// a phone can reach. Without one the phone transcribes on the device.
public enum TranscriptionProvider: String, CaseIterable, Codable, Sendable {
    case openai, groq, deepgram, elevenlabs, mistral, google
    /// Any service with OpenAI's transcription API at its own address.
    case compatible

    public var name: String {
        switch self {
        case .openai: "OpenAI"
        case .groq: "Groq"
        case .deepgram: "Deepgram"
        case .elevenlabs: "ElevenLabs"
        case .mistral: "Mistral"
        case .google: "Google Cloud"
        case .compatible: "OpenAI-compatible"
        }
    }

    public var defaultModel: String {
        switch self {
        case .openai: "gpt-4o-mini-transcribe"
        case .groq: "whisper-large-v3-turbo"
        case .deepgram: "nova-3"
        case .elevenlabs: "scribe_v2"
        case .mistral: "voxtral-mini-latest"
        case .google: "latest_long"
        case .compatible: "whisper-1"
        }
    }

    /// Whether the account names the service's address.
    public var needsAddress: Bool { self == .compatible }
}

/// A transcription service and the key to it.
public struct TranscriptionAccount: Codable, Equatable, Sendable {
    public var provider: TranscriptionProvider
    public var model: String
    public var key: String
    /// The API's base, such as `https://example.com/v1`, for `.compatible`.
    public var address: String?

    public init(provider: TranscriptionProvider, model: String? = nil, key: String, address: String? = nil) {
        self.provider = provider
        self.model = model.flatMap { $0.isEmpty ? nil : $0 } ?? provider.defaultModel
        self.key = key
        self.address = address
    }

    public var valid: Bool {
        (1...4096).contains(key.utf8.count) && key.utf8.allSatisfy { (33...126).contains($0) }
            && (1...128).contains(model.utf8.count)
            && model.utf8.allSatisfy { (33...126).contains($0) && $0 != UInt8(ascii: "&") && $0 != UInt8(ascii: "?") }
            && (!provider.needsAddress || base != nil)
    }

    /// The compatible service's base, only over HTTPS, as the key goes
    /// with every request.
    private var base: URL? {
        guard let address, let url = URL(string: address.trimmingCharacters(in: .whitespaces)),
              url.scheme == "https", url.host != nil else { return nil }
        return url
    }

    /// The request that transcribes `audio`, a WAV file, in `language`
    /// (such as "en"), when known.
    public func request(audio: WAV, language: String?) throws -> URLRequest {
        guard valid else { throw TranscriptionFailure.invalid }
        switch provider {
        case .openai, .groq, .mistral, .compatible:
            let base: URL = switch provider {
            case .openai: URL(string: "https://api.openai.com/v1")!
            case .groq: URL(string: "https://api.groq.com/openai/v1")!
            case .mistral: URL(string: "https://api.mistral.ai/v1")!
            default: self.base!
            }
            var form = Multipart()
            form.add("model", model)
            if let language { form.add("language", language) }
            form.add("response_format", "json")
            form.add("file", file: audio.data, name: "speech.wav", type: "audio/wav")
            var request = URLRequest(url: base.appending(path: "audio/transcriptions"))
            request.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
            return form.post(request)
        case .elevenlabs:
            var form = Multipart()
            form.add("model_id", model)
            if let language { form.add("language_code", language) }
            form.add("file", file: audio.data, name: "speech.wav", type: "audio/wav")
            var request = URLRequest(url: URL(string: "https://api.elevenlabs.io/v1/speech-to-text")!)
            request.setValue(key, forHTTPHeaderField: "xi-api-key")
            return form.post(request)
        case .deepgram:
            var parts = URLComponents(string: "https://api.deepgram.com/v1/listen")!
            parts.queryItems = [URLQueryItem(name: "model", value: model), URLQueryItem(name: "smart_format", value: "true")]
                + (language.map { [URLQueryItem(name: "language", value: $0)] } ?? [])
            var request = URLRequest(url: parts.url!)
            request.httpMethod = "POST"
            request.setValue("Token \(key)", forHTTPHeaderField: "Authorization")
            request.setValue("audio/wav", forHTTPHeaderField: "Content-Type")
            request.httpBody = audio.data
            return request
        case .google:
            // The key goes in a header, never in the address, which logs keep.
            var request = URLRequest(url: URL(string: "https://speech.googleapis.com/v1/speech:recognize")!)
            request.httpMethod = "POST"
            request.setValue(key, forHTTPHeaderField: "X-Goog-Api-Key")
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            let body: [String: Any] = [
                "config": [
                    "encoding": "LINEAR16",
                    "sampleRateHertz": audio.rate,
                    "languageCode": language ?? "en-US",
                    "enableAutomaticPunctuation": true,
                    "model": model,
                ] as [String: Any],
                "audio": ["content": audio.samples.base64EncodedString()],
            ]
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
            return request
        }
    }

    /// The words in a successful response from this account's service.
    public func text(from response: Data) throws -> String {
        let json = try JSONSerialization.jsonObject(with: response)
        let text: String? = switch provider {
        case .openai, .groq, .mistral, .compatible, .elevenlabs:
            (json as? [String: Any])?["text"] as? String
        case .deepgram:
            (((((json as? [String: Any])?["results"] as? [String: Any])?["channels"] as? [[String: Any]])?.first?["alternatives"]
                as? [[String: Any]])?.first?["transcript"]) as? String
        case .google:
            ((json as? [String: Any])?["results"] as? [[String: Any]] ?? [])
                .compactMap { ($0["alternatives"] as? [[String: Any]])?.first?["transcript"] as? String }
                .joined(separator: " ")
        }
        guard let text else { throw TranscriptionFailure.unreadable }
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Transcribes `audio` with `session`.
    public func transcribe(_ audio: WAV, language: String?, session: URLSession) async throws -> String {
        let (data, response) = try await session.data(for: request(audio: audio, language: language))
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else { throw TranscriptionFailure.response(status, ProviderMessage.read(data)) }
        return try text(from: data)
    }
}

public enum TranscriptionFailure: LocalizedError, Equatable {
    /// The provider refused, saying why when it did.
    case invalid, unreadable, response(Int, String?)

    public var errorDescription: String? {
        switch self {
        case .invalid: "Check the transcription provider's API key, model, and address."
        case .unreadable: "The transcription provider sent an answer Sheprd cannot read."
        case let .response(status, said):
            "The transcription provider returned HTTP \(status)" + (said.map { ": \($0)" } ?? ". Check the account's key and credits.")
        }
    }
}

/// 16-bit mono PCM audio, as a WAV file.
public struct WAV: Equatable, Sendable {
    public let rate: Int
    /// Little-endian 16-bit samples.
    public let samples: Data

    public init(rate: Int, samples: Data) {
        self.rate = rate
        self.samples = samples
    }

    /// From float samples between -1 and 1.
    public init(rate: Int, floats: [Float]) {
        var samples = Data(capacity: floats.count * 2)
        for value in floats {
            let clamped = max(-1, min(1, value))
            withUnsafeBytes(of: Int16(clamped * Float(Int16.max)).littleEndian) { samples.append(contentsOf: $0) }
        }
        self.init(rate: rate, samples: samples)
    }

    public var seconds: Double { Double(samples.count / 2) / Double(max(rate, 1)) }

    public var data: Data {
        var data = Data()
        func put<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }
        data.append(contentsOf: Array("RIFF".utf8))
        put(UInt32(36 + samples.count))
        data.append(contentsOf: Array("WAVEfmt ".utf8))
        put(UInt32(16))
        put(UInt16(1))
        put(UInt16(1))
        put(UInt32(rate))
        put(UInt32(rate * 2))
        put(UInt16(2))
        put(UInt16(16))
        data.append(contentsOf: Array("data".utf8))
        put(UInt32(samples.count))
        data.append(samples)
        return data
    }
}

/// A `multipart/form-data` body.
struct Multipart {
    let boundary = "sheprd-" + UUID().uuidString
    private(set) var body = Data()

    mutating func add(_ name: String, _ value: String) {
        body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(name)\"\r\n\r\n\(value)\r\n".utf8))
    }

    mutating func add(_ name: String, file: Data, name fileName: String, type: String) {
        body.append(Data("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(name)\"; filename=\"\(fileName)\"\r\nContent-Type: \(type)\r\n\r\n".utf8))
        body.append(file)
        body.append(Data("\r\n".utf8))
    }

    func post(_ request: URLRequest) -> URLRequest {
        var request = request
        request.httpMethod = "POST"
        request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
        request.httpBody = body + Data("--\(boundary)--\r\n".utf8)
        return request
    }
}
