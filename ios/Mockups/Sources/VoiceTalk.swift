import SwiftUI

// Talking with an agent by voice, the way moltis does it: a spoken message
// tells the agent it was spoken, the agent answers for the ear, and the
// phone reads the answer aloud. The chat keeps the words for later.
// Four layouts, each in four states: 0 you are talking, 1 the agent is
// working, 2 the agent is speaking, 3 the transcript afterwards.

enum TalkSample {
    static let asked = "Did CI pass on the relay branch? If it's only the flaky socket test, just rerun it."
    static let askedPartial = "Did CI pass on the relay branch? If it's only the flaky"
    static let working = "Checking pull request 1660"
    static let workingDetail = "gh pr checks 1660"
    static let reply = "Almost. Lint and the Linux tests passed. The macOS job failed on the socket test you mentioned, so I reran it, and it's about halfway through. I'll tell you when it's green."
    /// How far the phone has read `reply`, in characters.
    static let spokenUpTo = 104
    static let followUp = "Great, and open the PR on my phone when it's done."
    static let followReply = "Will do. I'll open it on your phone as soon as the macOS job finishes."

    static func karaoke(_ text: String, upTo: Int) -> Text {
        let index = text.index(text.startIndex, offsetBy: min(upTo, text.count))
        var said = AttributedString(String(text[..<index]))
        said.foregroundColor = .primary
        var rest = AttributedString(String(text[index...]))
        rest.foregroundColor = .secondary.opacity(0.45)
        return Text(said + rest)
    }
}

enum TalkPhase {
    case listening, working, speaking, transcript

    init(_ state: Int) {
        switch state {
        case 0: self = .listening
        case 1: self = .working
        case 2: self = .speaking
        default: self = .transcript
        }
    }

    var label: String {
        switch self {
        case .listening: "Listening"
        case .working: "Working"
        case .speaking: "Claude is speaking"
        case .transcript: ""
        }
    }

    var tint: Color {
        switch self {
        case .listening: .blue
        case .working: .orange
        case .speaking: Color(red: 0.85, green: 0.47, blue: 0.34)
        case .transcript: .secondary
        }
    }
}

/// Fixed levels, so screenshots are stable.
private let talkLevels: [CGFloat] = [
    0.18, 0.3, 0.52, 0.4, 0.7, 0.95, 0.8, 0.55, 0.75, 1, 0.85, 0.6, 0.42, 0.66, 0.9, 0.72,
    0.5, 0.35, 0.58, 0.82, 0.64, 0.44, 0.3, 0.48, 0.7, 0.56, 0.38, 0.26, 0.2, 0.14,
]

/// A mirrored bar wave, like Voice Memos. `played` greys out the rest.
struct TalkBars: View {
    var tint: Color
    var height: CGFloat
    var count = 30
    var barWidth: CGFloat = 5
    var spacing: CGFloat = 4
    var played: Double = 1
    var calm = false

    var body: some View {
        HStack(alignment: .center, spacing: spacing) {
            ForEach(0..<count, id: \.self) { index in
                let level = talkLevels[index % talkLevels.count] * (calm ? 0.18 : 1)
                Capsule()
                    .fill(Double(index) / Double(count) < played ? AnyShapeStyle(tint.gradient) : AnyShapeStyle(.tertiary))
                    .frame(width: barWidth, height: max(barWidth, height * level))
            }
        }
        .frame(height: height)
    }
}

/// Layered soft sine waves, the big ambient picture.
struct TalkWaves: View {
    var tint: Color
    var amplitude: CGFloat = 1

    var body: some View {
        Canvas { context, size in
            let layers: [(CGFloat, CGFloat, CGFloat, Double)] = [
                (1.0, 1.6, 0, 0.9), (0.75, 2.3, 1.2, 0.55), (0.55, 3.1, 2.4, 0.35), (0.4, 1.1, 3.3, 0.25),
            ]
            for (gain, frequency, phase, opacity) in layers {
                var path = Path()
                let mid = size.height / 2
                for step in 0...200 {
                    let x = size.width * CGFloat(step) / 200
                    let t = CGFloat(step) / 200
                    let envelope = sin(t * .pi)
                    let y = mid + sin(t * .pi * 2 * frequency + phase) * mid * 0.85 * gain * envelope * amplitude
                    step == 0 ? path.move(to: CGPoint(x: x, y: y)) : path.addLine(to: CGPoint(x: x, y: y))
                }
                context.stroke(path, with: .color(tint.opacity(opacity)), style: StrokeStyle(lineWidth: 3, lineCap: .round))
            }
        }
    }
}

private struct TalkHeader: View {
    var subtitle = "sheprd · studio"

    var body: some View {
        HStack(spacing: 10) {
            Button {} label: { Image(systemName: "chevron.left").frame(width: 36, height: 36) }
                .buttonStyle(.glass).buttonBorderShape(.circle)
            Spacer()
            VStack(spacing: 0) {
                Text("Relay standalone").font(.headline)
                Text(subtitle).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            Button {} label: { Image(systemName: "ellipsis").frame(width: 36, height: 36) }
                .buttonStyle(.glass).buttonBorderShape(.circle)
        }
        .padding(.horizontal, 16)
    }
}

/// A spoken message from you: the words, marked as heard, with a replay.
struct SpokenYou: View {
    var text: String
    var length = "0:06"

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            Text(text)
                .padding(14)
                .background(.tint.opacity(0.14), in: .rect(cornerRadius: 18))
            Label("Spoken · \(length)", systemImage: "waveform")
                .font(.caption).foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.leading, 40)
    }
}

/// An answer that was read aloud: the text, with a small player.
struct SpokenReply: View {
    var text: String
    var length = "0:11"

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(text)
            HStack(spacing: 8) {
                Image(systemName: "play.fill").font(.caption2)
                    .frame(width: 26, height: 26)
                    .background(.quaternary, in: .circle)
                TalkBars(tint: .secondary, height: 16, count: 22, barWidth: 2.5, spacing: 2.5)
                Text(length).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                Spacer()
                Text("Read aloud").font(.caption).foregroundStyle(.tertiary)
            }
        }
    }
}

private struct ToolLine: View {
    var done = true

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: done ? "checkmark.circle.fill" : "circle.dotted")
                .foregroundStyle(done ? .green : .orange)
            Text(TalkSample.workingDetail).font(.caption.monospaced())
            Spacer()
            Text("1.2s").font(.caption).foregroundStyle(.tertiary)
        }
        .padding(10)
        .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 12))
    }
}

/// The conversation afterwards, shared by the layouts that hand back to
/// the ordinary chat when you leave voice.
struct TalkTranscript: View {
    var body: some View {
        VStack(spacing: 0) {
            TalkHeader()
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    HStack {
                        Rectangle().fill(.quaternary).frame(height: 1)
                        Label("Voice · 2 min", systemImage: "waveform").font(.caption).foregroundStyle(.secondary).fixedSize()
                        Rectangle().fill(.quaternary).frame(height: 1)
                    }
                    SpokenYou(text: TalkSample.asked)
                    ToolLine()
                    SpokenReply(text: TalkSample.reply)
                    SpokenYou(text: TalkSample.followUp, length: "0:03")
                    SpokenReply(text: TalkSample.followReply, length: "0:04")
                    HStack {
                        Rectangle().fill(.quaternary).frame(height: 1)
                        Text("Voice ended").font(.caption).foregroundStyle(.secondary).fixedSize()
                        Rectangle().fill(.quaternary).frame(height: 1)
                    }
                }
                .padding(16)
            }
            TalkComposer()
        }
    }
}

/// The composer with a voice-mode button next to send.
private struct TalkComposer: View {
    var body: some View {
        HStack(spacing: 10) {
            Button {} label: { Image(systemName: "plus").font(.title3.weight(.medium)).frame(width: 36, height: 36) }
                .buttonStyle(.glass).buttonBorderShape(.circle)
            HStack {
                Text("Message Claude").foregroundStyle(.tertiary)
                Spacer()
                Image(systemName: "mic").foregroundStyle(.secondary)
            }
            .padding(.horizontal, 16).frame(height: 44)
            .glassEffect(.regular, in: .capsule)
            Button {} label: { Image(systemName: "waveform").font(.body.weight(.bold)).frame(width: 36, height: 36) }
                .buttonStyle(.glassProminent).buttonBorderShape(.circle)
        }
        .padding(.horizontal, 16).padding(.bottom, 6)
    }
}

private struct RoundControl: View {
    var symbol: String
    var prominent = false
    var tint: Color? = nil

    var body: some View {
        Group {
            if prominent {
                Button {} label: { Image(systemName: symbol).font(.title2.weight(.semibold)).frame(width: 64, height: 64) }
                    .buttonStyle(.glassProminent).tint(tint)
            } else {
                Button {} label: { Image(systemName: symbol).font(.title3).frame(width: 56, height: 56) }
                    .buttonStyle(.glass)
            }
        }
        .buttonBorderShape(.circle)
    }
}

// MARK: A: full screen, big waves (like ChatGPT's voice mode)

struct TalkFullScreen: View {
    var state: Int

    var body: some View {
        let phase = TalkPhase(state)
        if phase == .transcript {
            TalkTranscript()
        } else {
            VStack(spacing: 0) {
                TalkHeader(subtitle: "Voice · 0:42")
                Spacer()
                ZStack {
                    Circle().fill(phase.tint.opacity(0.10)).frame(width: 300, height: 300).blur(radius: 30)
                    switch phase {
                    case .working:
                        TalkWaves(tint: phase.tint, amplitude: 0.25).frame(height: 220)
                    default:
                        TalkWaves(tint: phase.tint, amplitude: phase == .listening ? 0.8 : 1).frame(height: 220)
                    }
                }
                .padding(.horizontal, 20)
                Text(phase.label).font(.subheadline.weight(.semibold)).foregroundStyle(phase.tint)
                    .padding(.top, 8)
                Group {
                    switch phase {
                    case .listening:
                        Text(TalkSample.askedPartial).foregroundStyle(.secondary)
                    case .working:
                        Label(TalkSample.working, systemImage: "terminal").foregroundStyle(.secondary)
                    default:
                        TalkSample.karaoke(TalkSample.reply, upTo: TalkSample.spokenUpTo)
                    }
                }
                .font(.title3).multilineTextAlignment(.center)
                .lineLimit(4)
                .padding(.horizontal, 28).padding(.top, 14)
                .frame(height: 150, alignment: .top)
                Spacer()
                HStack(spacing: 22) {
                    RoundControl(symbol: "mic.fill")
                        .opacity(phase == .listening ? 1 : 0.45)
                    RoundControl(symbol: phase == .speaking ? "hand.raised.fill" : (phase == .working ? "stop.fill" : "arrow.up"))
                    RoundControl(symbol: "xmark", prominent: true, tint: .red)
                }
                .padding(.bottom, 24)
            }
        }
    }
}

// MARK: B: the chat stays, the composer turns into a big wave dock

struct TalkDock: View {
    var state: Int

    var body: some View {
        let phase = TalkPhase(state)
        if phase == .transcript {
            TalkTranscript()
        } else {
            VStack(spacing: 0) {
                TalkHeader()
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        Text("Earlier: the relay now runs on its own, and the macOS tests use a shorter socket path.")
                            .foregroundStyle(.secondary)
                        if phase == .listening {
                            Text(TalkSample.askedPartial + "…")
                                .padding(14)
                                .background(.tint.opacity(0.07), in: .rect(cornerRadius: 18))
                                .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(.tint.opacity(0.35), style: StrokeStyle(lineWidth: 1, dash: [4, 4])))
                                .frame(maxWidth: .infinity, alignment: .trailing).padding(.leading, 40)
                        } else {
                            SpokenYou(text: TalkSample.asked)
                            ToolLine(done: phase != .working)
                        }
                        if phase == .speaking {
                            TalkSample.karaoke(TalkSample.reply, upTo: TalkSample.spokenUpTo)
                        }
                    }
                    .padding(16)
                }
                VStack(spacing: 12) {
                    HStack {
                        Circle().fill(phase.tint).frame(width: 8, height: 8)
                        Text(phase == .working ? TalkSample.working : phase.label)
                            .font(.subheadline.weight(.semibold))
                        Spacer()
                        Text("0:42").font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
                    }
                    TalkBars(tint: phase.tint, height: 92, count: 30, barWidth: 6, spacing: 4.5,
                             played: phase == .speaking ? 0.62 : 1, calm: phase == .working)
                    HStack(spacing: 12) {
                        Button {} label: { Label("Type", systemImage: "keyboard").lineLimit(1).frame(maxWidth: .infinity).frame(height: 44) }
                            .buttonStyle(.glass)
                        Button {} label: {
                            Label(phase == .speaking ? "Interrupt" : "Mute", systemImage: phase == .speaking ? "hand.raised.fill" : "mic.slash")
                                .frame(maxWidth: .infinity).frame(height: 44)
                        }
                        .buttonStyle(.glass)
                        Button {} label: { Image(systemName: "xmark").font(.body.weight(.bold)).frame(width: 44, height: 44) }
                            .buttonStyle(.glassProminent).tint(.red).buttonBorderShape(.circle)
                    }
                }
                .padding(18)
                .glassEffect(.regular, in: .rect(cornerRadius: 32))
                .padding(.horizontal, 10).padding(.bottom, 4)
            }
        }
    }
}

// MARK: C: live captions, the words big and the wave small

struct TalkCaptions: View {
    var state: Int

    var body: some View {
        let phase = TalkPhase(state)
        if phase == .transcript {
            TalkTranscript()
        } else {
            VStack(alignment: .leading, spacing: 0) {
                TalkHeader(subtitle: "Voice · 0:42")
                VStack(alignment: .leading, spacing: 22) {
                    Text(TalkSample.asked)
                        .font(.body).foregroundStyle(.secondary)
                        .opacity(phase == .listening ? 0 : 1)
                    switch phase {
                    case .listening:
                        Text(TalkSample.askedPartial)
                            .font(.system(size: 32, weight: .semibold))
                    case .working:
                        VStack(alignment: .leading, spacing: 12) {
                            Label(TalkSample.working, systemImage: "terminal")
                                .font(.title2.weight(.semibold))
                            ToolLine(done: false)
                        }
                    default:
                        TalkSample.karaoke(TalkSample.reply, upTo: TalkSample.spokenUpTo)
                            .font(.system(size: 30, weight: .semibold))
                    }
                }
                .padding(.horizontal, 22).padding(.top, 30)
                Spacer()
                HStack(spacing: 14) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(phase.label).font(.caption.weight(.semibold)).foregroundStyle(phase.tint)
                        TalkBars(tint: phase.tint, height: 34, count: 22, barWidth: 4, spacing: 3,
                                 calm: phase == .working)
                    }
                    Spacer()
                    RoundControl(symbol: "keyboard")
                    RoundControl(symbol: "xmark", prominent: true, tint: .red)
                }
                .padding(.horizontal, 18).padding(.vertical, 12)
                .glassEffect(.regular, in: .capsule)
                .padding(.horizontal, 12).padding(.bottom, 8)
            }
        }
    }
}

// MARK: D: voice notes, every turn a playable bubble with its words

struct TalkNotes: View {
    var state: Int

    var body: some View {
        let phase = TalkPhase(state)
        VStack(spacing: 0) {
            TalkHeader()
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if phase == .transcript {
                        NoteBubble(mine: true, length: "0:06", text: TalkSample.asked)
                        ToolLine()
                        NoteBubble(mine: false, length: "0:11", text: TalkSample.reply)
                        NoteBubble(mine: true, length: "0:03", text: TalkSample.followUp)
                        NoteBubble(mine: false, length: "0:04", text: TalkSample.followReply)
                    } else {
                        NoteBubble(mine: false, length: "0:05", text: "The relay now runs on its own. Want me to push it?")
                        if phase != .listening {
                            NoteBubble(mine: true, length: "0:06", text: TalkSample.asked)
                            ToolLine(done: phase != .working)
                        }
                        if phase == .speaking {
                            NoteBubble(mine: false, length: "0:11", text: TalkSample.reply, playing: true)
                        }
                        if phase == .working {
                            HStack(spacing: 6) {
                                ProgressView().controlSize(.small)
                                Text("Claude is working").font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .padding(16)
            }
            if phase == .listening {
                VStack(spacing: 10) {
                    Text(TalkSample.askedPartial).font(.callout).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    HStack(spacing: 12) {
                        Button {} label: { Image(systemName: "trash").frame(width: 44, height: 44) }
                            .buttonStyle(.glass).buttonBorderShape(.circle)
                        TalkBars(tint: .blue, height: 44, count: 26, barWidth: 4, spacing: 3)
                        Text("0:04").font(.subheadline.monospacedDigit())
                        Button {} label: { Image(systemName: "arrow.up").font(.body.weight(.bold)).frame(width: 44, height: 44) }
                            .buttonStyle(.glassProminent).buttonBorderShape(.circle)
                    }
                    Text("Hands-free: sends when you pause").font(.caption).foregroundStyle(.tertiary)
                }
                .padding(16)
                .glassEffect(.regular, in: .rect(cornerRadius: 28))
                .padding(.horizontal, 10).padding(.bottom, 4)
            } else {
                TalkComposer()
            }
        }
    }
}

private struct NoteBubble: View {
    var mine: Bool
    var length: String
    var text: String
    var playing = false

    var body: some View {
        let tint: Color = mine ? .blue : TalkPhase.speaking.tint
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Image(systemName: playing ? "pause.fill" : "play.fill")
                    .font(.subheadline)
                    .foregroundStyle(.white)
                    .frame(width: 34, height: 34)
                    .background(tint, in: .circle)
                TalkBars(tint: tint, height: 30, count: 24, barWidth: 3, spacing: 2.5, played: playing ? 0.62 : 1)
                Text(playing ? "0:07" : length).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
            if playing {
                TalkSample.karaoke(text, upTo: TalkSample.spokenUpTo).font(.callout)
            } else {
                Text(text).font(.callout).foregroundStyle(mine ? .primary : .primary)
            }
        }
        .padding(12)
        .background(tint.opacity(mine ? 0.14 : 0.10), in: .rect(cornerRadius: 20))
        .frame(maxWidth: .infinity, alignment: mine ? .trailing : .leading)
        .padding(mine ? .leading : .trailing, 36)
    }
}
