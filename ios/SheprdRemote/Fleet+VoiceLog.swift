import Foundation
import os

private let log = Logger(subsystem: "so.pen.herdr.remote", category: "voice")

extension Fleet {
    /// Writes a voice failure, such as a provider refusing a key, to the
    /// `daemon.log` of every computer this phone reaches now: the phone's
    /// own log needs a cable and root to read. Never pass a key in `line`.
    func reportVoice(_ line: String) {
        log.error("\(line, privacy: .public)")
        for machine in machines {
            guard case let .online(origin) = machine.status else { continue }
            let fingerprint = machine.computer.fingerprint
            Task {
                try? await RemoteClient(origin: origin, fingerprint: fingerprint)
                    .report(context: "ios voice", message: line)
            }
        }
    }
}
