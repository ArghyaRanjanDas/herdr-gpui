import Foundation
import SheprdFleetLog
import Testing

struct PublicRelayDirectoryTests {
    // A snapshot of the published directory and detached signature from 2026-11-27.
    @Test func verifiesTheSignedDirectoryBeforeOfferingItsEndpoints() throws {
        func fixture(_ ext: String) throws -> Data {
            let file = try #require(Bundle.module.url(forResource: "relays", withExtension: ext, subdirectory: "Fixtures"))
            return try Data(contentsOf: file)
        }
        let bytes = try fixture("json")
        let signature = try fixture("json.asc")
        let now: UInt64 = 1_795_852_800
        let list = try PublicRelayDirectory.verify(bytes, openpgp: signature, ed25519: nil, now: now, kept: nil)
        #expect(list.relays.map(\.name) == ["San Francisco", "Amsterdam"])
        #expect(list.relays.first?.endpoint.description == "https://sfo3.relay.sheprd.org")
        for (payload, time, kept) in [(bytes + Data([10]), now, list.serial),
                                      (bytes, list.expires, list.serial),
                                      (bytes, now, list.serial + 1)] {
            #expect(throws: (any Error).self) {
                try PublicRelayDirectory.verify(payload, openpgp: signature, ed25519: nil, now: time, kept: kept)
            }
        }
    }
}
