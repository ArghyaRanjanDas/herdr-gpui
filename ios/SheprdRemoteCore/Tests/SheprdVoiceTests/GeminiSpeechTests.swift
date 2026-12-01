import Foundation
import Testing
@testable import SheprdVoice

/// Serves Gemini's events from `body`.
private final class GeminiEvents: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var body = Data()
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil,
                             headerFields: ["Content-Type": "text/event-stream"])!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Self.body)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}

@Suite(.serialized)
struct GeminiSpeechTests {
    private func event(_ mime: String, _ audio: Data) throws -> String {
        let json = try JSONSerialization.data(withJSONObject: ["candidates": [["content": ["parts": [
            ["inlineData": ["mimeType": mime, "data": audio.base64EncodedString()]],
        ]]]]])
        return "data: " + String(decoding: json, as: UTF8.self) + "\r\n\r\n"
    }

    private func fetch(_ events: String) async throws -> Data {
        GeminiEvents.body = Data(events.utf8)
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [GeminiEvents.self]
        let request = URLRequest(url: URL(string: GeminiSpeech.endpoint)!)
        var all = Data()
        for try await piece in GeminiSpeech.fetch(request, session: URLSession(configuration: config)) { all += piece }
        return all
    }

    @Test func asksForAStreamInTheChosenVoice() throws {
        #expect(GeminiSpeech.endpoint.hasSuffix("/models/gemini-3.8-flash-lite-tts:streamGenerateContent?alt=sse"))
        let body = try #require(JSONSerialization.jsonObject(with: GeminiSpeech.body("Hi.", voice: "Puck")) as? [String: Any])
        let config = try #require(body["generationConfig"] as? [String: Any])
        #expect(config["responseModalities"] as? [String] == ["AUDIO"])
        let speech = config["speechConfig"] as? [String: [String: [String: String]]]
        #expect(speech?["voiceConfig"]?["prebuiltVoiceConfig"]?["voiceName"] == "Puck")
    }

    @Test func eventsBecomeOneWAVStreamAtTheirRate() async throws {
        let mime = "audio/L16;codec=pcm;rate=16000"
        let wav = try await fetch(event(mime, Data([1, 0])) + ": keep-alive\n\n" + event(mime, Data([2, 0])))
        #expect(wav == WAV.header(rate: 16_000) + Data([1, 0, 2, 0]))
        let (format, start) = try #require(try WAV.header([UInt8](wav)))
        #expect(format.mSampleRate == 16_000 && format.mChannelsPerFrame == 1 && format.mBytesPerFrame == 2)
        #expect(start == 44)
        #expect(GeminiSpeech.rate("audio/pcm") == 24_000)
    }

    @Test func aWAVPieceKeepsItsOwnHeader() async throws {
        let file = WAV(rate: 24_000, samples: Data([5, 0])).data
        #expect(try await fetch(event("audio/wav", file)) == file)
    }

    @Test func anErrorEventOrNoAudioFails() async {
        await #expect(throws: StreamingSpeech.Failure.self) {
            try await fetch(#"data: {"error":{"code":400,"message":"API key not valid."}}"# + "\n\n")
        }
        await #expect(throws: StreamingSpeech.Failure.self) {
            try await fetch(#"data: {"promptFeedback":{"blockReason":"OTHER"}}"# + "\n\n")
        }
    }

    @Test func wavPacketsSplitAcrossChunksKeepWholeFrames() throws {
        var file = WAV.header(rate: 24_000) + Data([1, 0, 2, 0, 3, 0])
        // A LIST chunk of odd size, with its pad byte, before "data".
        file.insert(contentsOf: Data("LIST".utf8) + Data([3, 0, 0, 0]) + Data("abc\0".utf8), at: 36)
        let packets = WAVPackets()
        var played = Data()
        for start in stride(from: 0, to: file.count, by: 7) {
            try packets.parse(file.subdata(in: start..<min(start + 7, file.count)))
            #expect(packets.packets.count % 2 == 0)
            played += packets.packets
        }
        #expect(played == Data([1, 0, 2, 0, 3, 0]))
        #expect(packets.format.mSampleRate == 24_000)
        #expect(packets.descriptions.isEmpty)
    }

    @Test func refusesWAVItCannotPlay() {
        var float = WAV(rate: 24_000, samples: Data([0, 0])).data
        float[20] = 3
        #expect(throws: StreamingSpeech.Failure.self) { try WAVPackets().parse(float) }
    }

    // The real output queue is muted, but still requires an audio device.
    private static var hasOutputDevice: Bool {
        #if targetEnvironment(simulator)
        true
        #else
        ProcessInfo.processInfo.environment["SHEPRD_AUDIO_TEST"] == "1"
        #endif
    }

    @Test(.enabled(if: hasOutputDevice))
    @MainActor func aWAVClipPlaysToItsEnd() async throws {
        let tone = (0..<24_000).map { Float(sin(Double($0) * 0.1)) * 0.5 }
        let samples = WAV(rate: 24_000, floats: tone).samples
        let player = StreamingSpeech(volume: 0)
        let start = ContinuousClock.now
        // Streamed as the providers send it: a header of unknown length,
        // then pieces that need not end on a whole sample.
        try await player.play(AsyncThrowingStream { sink in
            sink.yield(WAV.header(rate: 24_000) + samples.prefix(1001))
            sink.yield(samples.dropFirst(1001))
            sink.finish()
        })
        #expect(player.started)
        // A second of audio, drained before play returns.
        #expect(ContinuousClock.now - start >= .milliseconds(800))
    }
}
