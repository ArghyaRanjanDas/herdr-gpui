import AudioToolbox
import Foundation

/// What `StreamingSpeech` reads speech with: MP3 frames, or a WAV file's
/// PCM, each turned into packets an output queue plays.
protocol SpeechPackets: AnyObject {
    var format: AudioStreamBasicDescription { get }
    /// The packets the last `parse` completed.
    var packets: Data { get }
    /// Empty for PCM, whose packets all have one size.
    var descriptions: [AudioStreamPacketDescription] { get }
    func open() throws
    func parse(_ data: Data) throws
    func close()
}

/// Reading the 16-bit PCM WAV files Gemini speaks in.
extension WAV {
    public static func matches(_ bytes: Data) -> Bool {
        bytes.count >= 12 && bytes.prefix(4).elementsEqual("RIFF".utf8)
            && bytes.dropFirst(8).prefix(4).elementsEqual("WAVE".utf8)
    }

    /// The header for 16-bit samples still to come, whose length is unknown.
    public static func header(rate: Int, channels: UInt16 = 1) -> Data {
        var data = Data("RIFF".utf8)
        func put<T: FixedWidthInteger>(_ value: T) { withUnsafeBytes(of: value.littleEndian) { data.append(contentsOf: $0) } }
        put(UInt32.max)
        data.append(contentsOf: "WAVEfmt ".utf8)
        put(UInt32(16)); put(UInt16(1)); put(channels); put(UInt32(rate))
        put(UInt32(rate) * UInt32(channels) * 2); put(channels * 2); put(UInt16(16))
        data.append(contentsOf: "data".utf8)
        put(UInt32.max)
        return data
    }

    /// The format and where the samples start, or `nil` until the header
    /// is complete. The data chunk runs to the end of the file, whatever
    /// its size says, as streamed files leave it unknown.
    static func header(_ bytes: [UInt8]) throws -> (format: AudioStreamBasicDescription, start: Int)? {
        func word(_ at: Int) -> UInt16 { UInt16(bytes[at]) | UInt16(bytes[at + 1]) << 8 }
        func long(_ at: Int) -> UInt32 { UInt32(word(at)) | UInt32(word(at + 2)) << 16 }
        var format: AudioStreamBasicDescription?
        var at = 12
        while at + 8 <= bytes.count {
            let id = String(decoding: bytes[at..<at + 4], as: UTF8.self)
            let size = Int(long(at + 4))
            let body = at + 8
            if id == "data" {
                guard let format else { throw StreamingSpeech.Failure.invalid }
                return (format, body)
            }
            if id == "fmt " {
                guard body + 16 <= bytes.count else { return nil }
                let channels = word(body + 2), rate = long(body + 4)
                // PCM, or the extensible format holding it.
                guard [1, 0xFFFE].contains(word(body)), word(body + 14) == 16,
                      (1...8).contains(channels), (8_000...192_000).contains(rate)
                else { throw StreamingSpeech.Failure.invalid }
                let frame = UInt32(channels) * 2
                format = AudioStreamBasicDescription(
                    mSampleRate: Double(rate), mFormatID: kAudioFormatLinearPCM,
                    mFormatFlags: kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked,
                    mBytesPerPacket: frame, mFramesPerPacket: 1, mBytesPerFrame: frame,
                    mChannelsPerFrame: UInt32(channels), mBitsPerChannel: 16, mReserved: 0)
            }
            // Chunks are padded to an even size.
            at = body + size + size % 2
        }
        return nil
    }
}

final class WAVPackets: SpeechPackets {
    private(set) var format = AudioStreamBasicDescription()
    private(set) var packets = Data()
    let descriptions: [AudioStreamPacketDescription] = []
    private var header: Data? = Data()
    /// The start of a frame the next bytes complete.
    private var partial = Data()

    func open() throws {}
    func close() {}

    func parse(_ data: Data) throws {
        packets.removeAll(keepingCapacity: true)
        var bytes = data
        if var pending = header {
            pending.append(data)
            guard pending.count <= 65_536 else { throw StreamingSpeech.Failure.invalid }
            guard let (format, start) = try WAV.header([UInt8](pending)) else {
                header = pending
                return
            }
            self.format = format
            header = nil
            bytes = Data(pending.dropFirst(start))
        }
        partial.append(bytes)
        let whole = partial.count - partial.count % Int(format.mBytesPerFrame)
        packets.append(partial.prefix(whole))
        partial = Data(partial.dropFirst(whole))
    }
}
