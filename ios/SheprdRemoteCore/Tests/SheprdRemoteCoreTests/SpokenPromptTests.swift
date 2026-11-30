import Foundation
@testable import SheprdRemoteCore
import Testing

/// A prompt the person said aloud, and the transcript marking it later.
struct SpokenPromptTests {
    @Test func aSpokenPromptSaysSoInItsOrigin() throws {
        let data = try JSONEncoder().encode(ChatCommand.prompt(text: "hi", spoken: true))
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        let origin = try #require(json["origin"] as? [String: Any])
        #expect(origin["spoken"] as? Bool == true)
        #expect(origin["device"] as? String == "phone_app")
    }

    @Test func aTypedPromptSendsNoOrigin() throws {
        let data = try JSONEncoder().encode(ChatCommand.prompt(text: "hi"))
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(json["origin"] == nil)
    }

    @Test func theNoteTagMarksAnEntrySpokenAndTheCacheKeepsIt() throws {
        let note = #"<sheprd device=\"phone_app\" paths=\"elsewhere\" spoken=\"yes\" sum=\"0\">\nbody</sheprd>"#
        let json = #"{"id":3,"kind":{"type":"user","text":"hi","note":"\#(note)"}}"#
        let entry = try JSONDecoder().decode(Entry.self, from: Data(json.utf8))
        #expect(entry.spoken)
        let cached = try JSONDecoder().decode(Entry.self, from: JSONEncoder().encode(entry))
        #expect(cached == entry)

        let typed = #"{"id":4,"kind":{"type":"user","text":"hi","note":"<sheprd device=\"phone_app\" sum=\"0\">\nspoken=\"yes\"</sheprd>"}}"#
        #expect(try !JSONDecoder().decode(Entry.self, from: Data(typed.utf8)).spoken)
        let agent = #"{"id":5,"kind":{"type":"agent","text":"ok"}}"#
        #expect(try !JSONDecoder().decode(Entry.self, from: Data(agent.utf8)).spoken)
    }
}
