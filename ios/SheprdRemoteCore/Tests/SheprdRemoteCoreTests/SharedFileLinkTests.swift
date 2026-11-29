import Foundation
import Testing
@testable import SheprdRemoteCore

struct SharedFileLinkTests {
    let prefix = "sheprd://file/2593998d-e22d-4cb9-9784-ac478cb1e11f-"

    @Test func opensThePublishedFilenameFromMarkdown() throws {
        let runs = InlineMarkdown.attributed("[Watch recording](\(prefix)demo.mp4)").runs
        let url = try #require(runs.first?.link)
        #expect(SharedFileLink(url)?.filename == "demo.mp4")
    }

    @Test func rejectsPathsAndForeignOrigins() throws {
        for raw in [prefix + "..", prefix + "sub%2Ffilm.mov", prefix + "movie?q=1",
                    prefix + "movie#test", prefix + "dir/film", "sheprd://file/demo.mp4",
                    prefix.replacingOccurrences(of: "file/", with: "other/") + "file.pdf"] {
            let url = try #require(URL(string: raw))
            #expect(SharedFileLink(url) == nil)
        }
    }
}
