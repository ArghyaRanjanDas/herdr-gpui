import Foundation
import SheprdRemoteCore

/// Where one pull request is checked out across the paired computers, and
/// where it could be: the pull request screen's "Checked out on" sheet.
public struct PullRequestCheckouts: Hashable, Sendable {
    public var target: PullRequestTarget
    /// Its head branch as GitHub named it: the branch and who owns it.
    public var head: GitHubBranch?
    /// The branch a workspace showing it on its badge is on, when GitHub
    /// was not read. It finds the pull request's other workspaces; it is
    /// its head unless it is the local `pr/NUMBER` a fork's pull request
    /// is fetched into (see `source`).
    public var seen: GitHubBranch?

    public init(target: PullRequestTarget, head: GitHubBranch?, seen: GitHubBranch? = nil) {
        self.target = target
        self.head = head
        self.seen = seen
    }

    /// The pull request `target`, its head from `detail` when GitHub was
    /// read, else the branch a workspace whose badge shows it is on.
    public init(target: PullRequestTarget, detail: PullRequestDetail?, computers: [ComputerWorkspaces]) {
        self.target = target
        if let detail, detail.number == target.number,
           let branch = PullRequestSearchAnswer.branch(detail.headRef), let owner = detail.headOwner {
            head = GitHubBranch(host: target.host, owner: target.owner, repo: target.repo, headOwner: owner, branch: branch)
            return
        }
        let probe = PullRequestCheckouts(target: target, head: nil)
        seen = computers.lazy.flatMap(\.workspaces)
            .filter(probe.badged)
            .compactMap { $0.github.flatMap(GitHubBranch.init) }
            .first
    }

    /// The branch to name it by: its head, else the one a workspace is on.
    public var branch: String? { (head ?? seen)?.branch }

    /// The workspaces on it, per computer in `computers`' order; computers
    /// holding none are left out.
    public func places(in computers: [ComputerWorkspaces]) -> [ComputerCheckouts] {
        computers.compactMap { computer in
            let found = computer.workspaces.filter(carries)
            return found.isEmpty ? nil : ComputerCheckouts(device: computer.device, workspaces: found)
        }
    }

    /// Whether `workspace` is on it: on its head branch (or, unread, the
    /// branch another of its workspaces is on), or showing its number for
    /// its repository on the badge.
    public func carries(_ workspace: Home.Workspace) -> Bool {
        if let branch = head ?? seen, let github = workspace.github, GitHubBranch(github) == branch { return true }
        return badged(workspace)
    }

    /// The checkout on `computer` a new worktree of it would come from: the
    /// repository's own checkout, else any of its worktrees; nil when the
    /// computer holds none of the repository.
    public func checkout(on computer: ComputerWorkspaces) -> Home.Workspace? {
        let same = computer.workspaces.filter { inRepository($0) }
        return same.first { $0.worktree?.linked == false } ?? same.first
    }

    /// What creating a worktree of it on a computer sends; nil when
    /// neither GitHub nor a computer said what its branch is.
    ///
    /// With its head known, or a workspace on its real branch, the computer
    /// fetches that branch from its owner, and its badge finds the pull
    /// request. A workspace on `pr/NUMBER` holds a fork's pull request
    /// fetched through GitHub's pull ref: then no owner is named, and the
    /// computer fetches that ref again. It is not sent for every unknown
    /// head, as a same-repository pull request checked out on `pr/NUMBER`
    /// would never show its badge.
    public var source: NewWorkspaceRequest.Source? {
        guard let number = Int(exactly: target.number), let branch = head ?? seen else { return nil }
        if head == nil, branch.branch == Self.pullRefBranch(number) {
            return .pull(number: number, head: branch.branch, headOwner: nil)
        }
        return .pull(number: number, head: branch.branch, headOwner: branch.headOwner)
    }

    /// The branch a computer names a fork's pull request it fetched
    /// through GitHub's pull ref (`pull_refs` in `sheprd-remote-control`).
    static func pullRefBranch(_ number: Int) -> String { "pr/\(number)" }

    private func badged(_ workspace: Home.Workspace) -> Bool {
        workspace.pullRequest?.number == target.number && inRepository(workspace)
    }

    private func inRepository(_ workspace: Home.Workspace) -> Bool {
        guard let github = workspace.github, GitHubHost(github.host) == target.host else { return false }
        return github.owner.lowercased() == target.owner.lowercased() && github.repo.lowercased() == target.repo.lowercased()
    }
}
