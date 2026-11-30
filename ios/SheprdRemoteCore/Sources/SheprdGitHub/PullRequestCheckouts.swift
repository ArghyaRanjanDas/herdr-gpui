import Foundation
import SheprdRemoteCore

/// Where one pull request is checked out across the paired computers, and
/// where it could be: the pull request screen's "Checked out on" sheet.
public struct PullRequestCheckouts: Hashable, Sendable {
    public var target: PullRequestTarget
    /// Its head branch, when GitHub or a computer named it.
    public var head: GitHubBranch?

    public init(target: PullRequestTarget, head: GitHubBranch?) {
        self.target = target
        self.head = head
    }

    /// The pull request `target`, its head from `detail` when GitHub was
    /// read and it is on `target`'s repository, else from a workspace whose
    /// badge shows it.
    public init(target: PullRequestTarget, detail: PullRequestDetail?, computers: [ComputerWorkspaces]) {
        self.target = target
        if let detail, detail.number == target.number,
           let branch = PullRequestSearchAnswer.branch(detail.headRef), let owner = detail.headOwner {
            head = GitHubBranch(host: target.host, owner: target.owner, repo: target.repo, headOwner: owner, branch: branch)
            return
        }
        let probe = PullRequestCheckouts(target: target, head: nil)
        head = computers.lazy.flatMap(\.workspaces)
            .first { probe.badged($0) && $0.github.flatMap(GitHubBranch.init) != nil }
            .flatMap { $0.github.flatMap(GitHubBranch.init) }
    }

    /// The workspaces on it, per computer in `computers`' order; computers
    /// holding none are left out.
    public func places(in computers: [ComputerWorkspaces]) -> [ComputerCheckouts] {
        computers.compactMap { computer in
            let found = computer.workspaces.filter(carries)
            return found.isEmpty ? nil : ComputerCheckouts(device: computer.device, workspaces: found)
        }
    }

    /// Whether `workspace` is on it: on its head branch, or showing its
    /// number for its repository on the badge when the head is not known.
    public func carries(_ workspace: Home.Workspace) -> Bool {
        if let head, let github = workspace.github, GitHubBranch(github) == head { return true }
        return badged(workspace)
    }

    /// The checkout on `computer` a new worktree of it would come from: the
    /// repository's own checkout, else any of its worktrees; nil when the
    /// computer holds none of the repository.
    public func checkout(on computer: ComputerWorkspaces) -> Home.Workspace? {
        let same = computer.workspaces.filter { inRepository($0) }
        return same.first { $0.worktree?.linked == false } ?? same.first
    }

    /// What creating a worktree of it on a computer sends; nil until its
    /// head is known, which the computer needs to fetch it.
    public var source: NewWorkspaceRequest.Source? {
        guard let head, let number = Int(exactly: target.number) else { return nil }
        return .pull(number: number, head: head.branch, headOwner: head.headOwner)
    }

    private func badged(_ workspace: Home.Workspace) -> Bool {
        workspace.pullRequest?.number == target.number && inRepository(workspace)
    }

    private func inRepository(_ workspace: Home.Workspace) -> Bool {
        guard let github = workspace.github, GitHubHost(github.host) == target.host else { return false }
        return github.owner.lowercased() == target.owner.lowercased() && github.repo.lowercased() == target.repo.lowercased()
    }
}
