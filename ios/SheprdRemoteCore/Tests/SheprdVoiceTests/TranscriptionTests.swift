import Foundation
import Testing
@testable import SheprdVoice

/// Turning what was said into text with a cloud provider.
struct TranscriptionTests {
    private let audio = WAV(rate: 16000, floats: [0, 0.5, -0.5, 1, -1])

    @Test func theWAVHeaderDescribesItsSamples() {
        let data = audio.data
        #expect(data.count == 44 + 10)
        #expect(String(decoding: data.prefix(4), as: UTF8.self) == "RIFF")
        #expect(data[24..<28].withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) } == 16000)
        #expect(data[40..<44].withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) } == 10)
        #expect(audio.samples[6..<8].withUnsafeBytes { $0.loadUnaligned(as: Int16.self) } == Int16.max)
    }

    @Test func openAIStyleProvidersPostAFormWithTheModel() throws {
        for (provider, host) in [(TranscriptionProvider.openai, "api.openai.com"), (.groq, "api.groq.com"), (.mistral, "api.mistral.ai")] {
            let request = try TranscriptionAccount(provider: provider, key: "sk-1").request(audio: audio, language: "fr")
            #expect(request.url?.host() == host)
            #expect(request.url?.path().hasSuffix("/audio/transcriptions") == true)
            #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer sk-1")
            let body = String(decoding: request.httpBody ?? Data(), as: UTF8.self)
            #expect(body.contains("name=\"model\"\r\n\r\n\(provider.defaultModel)\r\n"))
            #expect(body.contains("name=\"language\"\r\n\r\nfr\r\n"))
            #expect(body.contains("filename=\"speech.wav\""))
        }
    }

    @Test func eachProviderAuthenticatesItsOwnWay() throws {
        let eleven = try TranscriptionAccount(provider: .elevenlabs, key: "k").request(audio: audio, language: nil)
        #expect(eleven.value(forHTTPHeaderField: "xi-api-key") == "k")
        #expect(String(decoding: eleven.httpBody ?? Data(), as: UTF8.self).contains("name=\"model_id\"\r\n\r\nscribe_v2"))

        let deepgram = try TranscriptionAccount(provider: .deepgram, key: "k").request(audio: audio, language: "en")
        #expect(deepgram.value(forHTTPHeaderField: "Authorization") == "Token k")
        #expect(deepgram.url?.query()?.contains("model=nova-3") == true)
        #expect(deepgram.httpBody == audio.data)

        let google = try TranscriptionAccount(provider: .google, key: "k").request(audio: audio, language: nil)
        #expect(google.value(forHTTPHeaderField: "X-Goog-Api-Key") == "k")
        #expect(google.url?.query() == nil)
        let json = try JSONSerialization.jsonObject(with: google.httpBody ?? Data()) as? [String: Any]
        #expect((json?["config"] as? [String: Any])?["sampleRateHertz"] as? Int == 16000)
    }

    @Test func aCompatibleServiceNeedsAnHTTPSAddress() throws {
        var account = TranscriptionAccount(provider: .compatible, key: "k", address: "http://box.local/v1")
        #expect(!account.valid)
        account.address = "https://box.example/v1"
        let request = try account.request(audio: audio, language: nil)
        #expect(request.url?.absoluteString == "https://box.example/v1/audio/transcriptions")
        #expect(!TranscriptionAccount(provider: .openai, model: "a&b", key: "k").valid)
        #expect(!TranscriptionAccount(provider: .openai, key: "").valid)
    }

    @Test func answersAreReadPerProvider() throws {
        let openai = TranscriptionAccount(provider: .openai, key: "k")
        #expect(try openai.text(from: Data(#"{"text":" Did CI pass? "}"#.utf8)) == "Did CI pass?")
        let deepgram = TranscriptionAccount(provider: .deepgram, key: "k")
        #expect(try deepgram.text(from: Data(#"{"results":{"channels":[{"alternatives":[{"transcript":"hello"}]}]}}"#.utf8)) == "hello")
        let google = TranscriptionAccount(provider: .google, key: "k")
        #expect(try google.text(from: Data(#"{"results":[{"alternatives":[{"transcript":"one"}]},{"alternatives":[{"transcript":"two"}]}]}"#.utf8)) == "one two")
        #expect(try google.text(from: Data("{}".utf8)) == "")
        #expect(throws: TranscriptionFailure.unreadable) { try openai.text(from: Data("{}".utf8)) }
    }
}

/// Why a provider refused, from its error body.
struct ProviderMessageTests {
    @Test func eachProvidersErrorShapeIsRead() {
        func read(_ json: String) -> String? { ProviderMessage.read(Data(json.utf8)) }
        #expect(read(#"{"detail":{"status":"invalid_uid","message":"An invalid ID has been received"}}"#) == "An invalid ID has been received")
        #expect(read(#"{"detail":"Not found"}"#) == "Not found")
        #expect(read(#"{"error":{"message":"Invalid file format."}}"#) == "Invalid file format.")
        #expect(read(#"{"err_code":"INVALID_AUTH","err_msg":"Invalid credentials."}"#) == "Invalid credentials.")
        #expect(read("plain words") == "plain words")
        #expect(read("<html>bad gateway</html>") == nil)
        #expect(read("") == nil)
    }
}

struct ElevenLabsKeyTests {
    @Test func onlyAKeyStartingWithSkIsTakenForAKey() {
        #expect(!ElevenLabsKey.looksLikeID("sk_0123abcd"))
        #expect(!ElevenLabsKey.looksLikeID(""))
        #expect(ElevenLabsKey.looksLikeID("5f2c0e1a9b7d4c3e8f6a1b2c3d4e5f60"))
    }
}
