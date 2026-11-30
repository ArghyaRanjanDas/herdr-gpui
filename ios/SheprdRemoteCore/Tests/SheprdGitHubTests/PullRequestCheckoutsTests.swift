import Foundation
import Testing
@testable import SheprdGitHub
@testable import SheprdRemoteCore

/// The pull request screen finds every workspace on its pull request, on
/// any paired computer, and the checkout a new worktree of it comes from.
struct PullRequestCheckoutsTests {
    private let target = PullRequestTarget(host: GitHubFixtures.host, owner: "Sheprd-Labs", repo: "Sheprd", number: 1783)

    private var head: GitHubBranch {
        GitHubBranch(host: GitHubFixtures.host, owner: "sheprd-labs", repo: "sheprd", headOwner: "sheprd-labs", branch: "ci/runners")
    }

    private func workspace(
        _ id: String, branch: String? = "ci/runners", repo: String = "sheprd", headOwner: String? = nil,
        badge: UInt64? = nil, linked: Bool? = true
    ) -> Home.Workspace {
        var workspace = GitHubFixtures.workspace(
            id: id, github: .init(host: "github.com", owner: "sheprd-labs", repo: repo, branch: branch, headOwner: headOwner)
        )
        workspace.pullRequest = badge.map { Home.PullRequest(number: $0, url: "https://github.com/sheprd-labs/sheprd/pull/\($0)", tone: .ready) }
        workspace.worktree = linked.map { Home.Worktree(key: "/repo", label: repo, linked: $0) }
        return workspace
    }

    private func computer(_ device: String, _ workspaces: Home.Workspace...) -> ComputerWorkspaces {
        ComputerWorkspaces(device: device, computer: device, workspaces: workspaces)
    }

    @Test func workspacesOnTheHeadBranchAreFoundPerComputer() {
        let checkouts = PullRequestCheckouts(target: target, head: head)
        let places = checkouts.places(in: [
            computer("mbp", workspace("a"), workspace("main", branch: "main")),
            computer("air", workspace("other", branch: "feat/x")),
            computer("studio", workspace("b"), workspace("c")),
        ])
        #expect(places.map(\.device) == ["mbp", "studio"])
        #expect(places.map { $0.workspaces.map(\.id) } == [["a"], ["b", "c"]])
    }

    @Test func aBadgeFindsItWhenTheHeadIsNotKnown() {
        let checkouts = PullRequestCheckouts(target: target, head: nil)
        let places = checkouts.places(in: [
            computer("mbp", workspace("a", branch: "pr/1783", badge: 1783), workspace("b", badge: 1782)),
            computer("studio", workspace("c", repo: "other", badge: 1783)),
        ])
        #expect(places.map { $0.workspaces.map(\.id) } == [["a"]])
    }

    @Test func aForksBranchOfTheSameNameIsAnotherPullRequest() {
        let checkouts = PullRequestCheckouts(target: target, head: head)
        #expect(!checkouts.carries(workspace("fork", headOwner: "octocat")))
    }

    @Test func theHeadComesFromGitHubWhenRead() throws {
        let detail = PullRequestDetail(
            number: 1783, title: "t", url: "", repository: "sheprd-labs/sheprd", state: .open, isDraft: false,
            reviewDecision: .none, author: nil, body: "", baseRef: "main", headRef: "ci/runners", headOwner: "octocat",
            createdAt: nil, additions: 0, deletions: 0, changedFiles: 0, reviewers: [], timeline: [], earlierItems: 0
        )
        let checkouts = PullRequestCheckouts(target: target, detail: detail, computers: [])
        #expect(checkouts.head?.headOwner == "octocat")
        #expect(checkouts.source == .pull(number: 1783, head: "ci/runners", headOwner: "octocat"))
    }

    @Test func withoutGitHubABadgedWorkspacesBranchFindsTheOthersButIsNotTheHead() {
        let checkouts = PullRequestCheckouts(target: target, detail: nil, computers: [
            computer("mbp", workspace("other", branch: "feat/x")),
            computer("studio", workspace("b", badge: 1783)),
        ])
        #expect(checkouts.head == nil)
        #expect(checkouts.branch == "ci/runners")
        #expect(checkouts.carries(workspace("unbadged")))
        // The real branch is fetched, so the new worktree shows its badge.
        #expect(checkouts.source == .pull(number: 1783, head: "ci/runners", headOwner: "sheprd-labs"))
    }

    @Test func aForkCheckedOutOnItsPullRefIsNotTakenForTheHead() {
        // A computer that fetched a fork's pull request is on `pr/1783`,
        // and reports the repository's owner as its owner.
        let checkouts = PullRequestCheckouts(target: target, detail: nil, computers: [
            computer("studio", workspace("fork", branch: "pr/1783", badge: 1783)),
        ])
        #expect(checkouts.source == .pull(number: 1783, head: "pr/1783", headOwner: nil))
    }

    @Test func withNoBranchKnownNothingIsSent() {
        // A blind pull-ref fetch of a same-repository pull request would
        // land on `pr/1783`, which its computer never badges.
        let checkouts = PullRequestCheckouts(target: target, detail: nil, computers: [])
        #expect(checkouts.branch == nil)
        #expect(checkouts.source == nil)
    }

    @Test func aNewWorktreeComesFromTheRepositorysOwnCheckout() {
        let checkouts = PullRequestCheckouts(target: target, head: head)
        let own = workspace("own", branch: "main", linked: false)
        #expect(checkouts.checkout(on: computer("mbp", workspace("wt", branch: "feat/y"), own))?.id == "own")
        #expect(checkouts.checkout(on: computer("mbp", workspace("wt", branch: "feat/y")))?.id == "wt")
        #expect(checkouts.checkout(on: computer("mbp", workspace("x", repo: "other"))) == nil)
    }
}
