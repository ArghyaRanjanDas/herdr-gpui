import Foundation
import Testing
@testable import SheprdRemoteCore

/// A chat row names the terminal backend it runs on, as the desktop does.
struct ChatBackendTests {
    @Test func decodesTheBackendFromHome() throws {
        guard case let .home(home) = try WireTests.event("home") else { Issue.record("not home"); return }
        let chat = try #require(home.workspaces.first?.chats.first)
        #expect(chat.backend == "herdr")
        #expect(chat.backendName == "Herdr 1")
    }

    @Test func namesEachBackendAndKeepsAnUnknownOne() throws {
        let names = try ["herdr-core", "tmux", "zellij"].map { backend in
            let json = #"{"pane":"p","tab":"t","title":"x","status":"idle","backend":"\#(backend)"}"#
            return try JSONDecoder().decode(Home.ChatRow.self, from: Data(json.utf8)).backendName
        }
        #expect(names == ["Herdr 2", "tmux", "zellij"])
    }

    @Test func anOlderComputerSendsNone() throws {
        let json = #"{"pane":"p","tab":"t","title":"x","status":"idle"}"#
        let chat = try JSONDecoder().decode(Home.ChatRow.self, from: Data(json.utf8))
        #expect(chat.backendName == nil)
    }
}
