import Foundation
import SheprdFleetLog

enum PublicRelayDownload {
    /// Runs outside the UI actor. Either signature can vouch for the directory.
    static func fetch(kept: UInt64?) async throws -> PublicRelayDirectory {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForResource = 10
        let session = URLSession(configuration: config, delegate: NoRedirects(), delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        async let pgp = try? download("relays.json.asc", limit: 16 * 1024, session: session)
        async let ed = try? download("relays.json.sig", limit: 64, session: session)
        let directory = try await download("relays.json", limit: 64 * 1024, session: session)
        return try await PublicRelayDirectory.verify(directory, openpgp: pgp, ed25519: ed,
                                                      now: UInt64(max(0, Date().timeIntervalSince1970)), kept: kept)
    }

    private static func download(_ file: String, limit: Int, session: URLSession) async throws -> Data {
        guard let url = URL(string: "https://sheprd.org/" + file) else { throw URLError(.badURL) }
        let (bytes, response) = try await session.bytes(from: url)
        defer { bytes.task.cancel() }
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
        guard response.expectedContentLength <= limit else { throw URLError(.dataLengthExceedsMaximum) }
        var body = Data()
        for try await byte in bytes {
            guard body.count < limit else { throw URLError(.dataLengthExceedsMaximum) }
            body.append(byte)
        }
        return body
    }

    private final class NoRedirects: NSObject, URLSessionTaskDelegate, Sendable {
        func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                        newRequest request: URLRequest) async -> URLRequest? { nil }
    }
}
