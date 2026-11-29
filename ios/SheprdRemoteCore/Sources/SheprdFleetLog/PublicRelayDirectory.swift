import Foundation
import SheprdRemoteCore

/// The directory accepted by the Rust verifier shared with desktop Settings.
public struct PublicRelayDirectory: Decodable, Sendable {
    public struct Entry: Decodable, Sendable {
        public let endpoint: RelayEndpoint
        public let name: String?
    }

    public let relays: [Entry]
    public let expires: UInt64
    public let serial: UInt64

    public static func verify(
        _ bytes: Data, openpgp: Data?, ed25519: Data?, now: UInt64, kept: UInt64?
    ) throws -> Self {
        struct Request: Encodable {
            let call = "verify_relay_directory"
            let directory: String
            let openpgp: String?
            let ed25519: String?
            let now: UInt64
            let kept: UInt64?
        }
        let request = Request(directory: Base64URL.encode(bytes), openpgp: openpgp.map(Base64URL.encode),
                              ed25519: ed25519.map(Base64URL.encode), now: now, kept: kept)
        return try JSONDecoder().decode(Self.self, from: FleetLogFFI.call(request))
    }
}
