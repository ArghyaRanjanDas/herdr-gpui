import Foundation

/// What one computer lists: `GET /api/v2/home` and the live socket's
/// `home` message (`crates/sheprd-remote-control/src/native/model.rs`).
public struct Home: Codable, Hashable, Sendable {
    /// The `api` this app relies on: `API_LEVEL` in the daemon's `model.rs`
    /// raised to something new means raising this with it.
    public static let requiredAPI = 1

    /// What the computer's daemon offers phones; older computers leave it out.
    public var api: Int?
    public var computer: String
    public var fingerprint: String
    /// Standalone GitHub reads explicitly enabled on this computer.
    /// Absence means an older daemon; it does not imply support.
    public var github: Bool?
    /// Whether the computer's Herdr daemon is reachable.
    public var connected: Bool
    /// Agents waiting for an answer or with a reply no one read: the badge.
    public var waiting: Int
    /// The computer's CPU and memory; absent until it first read them, and
    /// from older computers.
    public var load: Load?
    /// Agents working now, counted one by one, as a terminal tab lists only
    /// its most pressing agent; older computers leave it out.
    public var working: Int?
    /// The release serving, to show; older computers leave it out.
    public var version: String?
    public var workspaces: [Workspace]
    /// The tags this computer keeps; older computers leave them out.
    public var tags: Tags?
    /// When this computer's text shortcuts were last edited, so the list is
    /// fetched only when it changes (`ShortcutSync`); older computers leave
    /// it out.
    public var shortcutsMs: UInt64?
    /// The GitHub accounts this computer lends this phone, one per host
    /// (`GitHubLeases`); older computers leave it out, and lend none.
    public var githubHosts: [GitHubAccount]?

    enum CodingKeys: String, CodingKey {
        case api, computer, fingerprint, github, connected, waiting, load, working, version, workspaces, tags
        case shortcutsMs = "shortcuts_ms"
        case githubHosts = "github_hosts"
    }

    public init(api: Int? = nil, computer: String, fingerprint: String, connected: Bool, waiting: Int, load: Load? = nil, working: Int? = nil, version: String? = nil, workspaces: [Workspace], tags: Tags? = nil, shortcutsMs: UInt64? = nil, githubHosts: [GitHubAccount]? = nil) {
        self.api = api
        self.computer = computer
        self.fingerprint = fingerprint
        self.connected = connected
        self.waiting = waiting
        self.load = load
        self.working = working
        self.version = version
        self.workspaces = workspaces
        self.tags = tags
        self.shortcutsMs = shortcutsMs
        self.githubHosts = githubHosts
    }

    /// A computer's tags and when they were last edited, also the body and
    /// answer of `PUT /api/v2/tags`.
    public struct Tags: Codable, Hashable, Sendable {
        public var tags: [String]
        public var updatedMs: UInt64

        public init(tags: [String], updatedMs: UInt64) {
            self.tags = tags
            self.updatedMs = updatedMs
        }

        enum CodingKeys: String, CodingKey {
            case tags
            case updatedMs = "updated_ms"
        }
    }

    /// Whether the computer runs a Sheprd too old for this app.
    public var needsUpdate: Bool { (api ?? 0) < Self.requiredAPI }

    /// CPU and memory in whole percentages, 0 to 100. Older computers
    /// send neither `cores` nor `load5Tenths`, and a computer whose OS
    /// keeps no load average leaves that out.
    public struct Load: Codable, Hashable, Sendable {
        public var cores: Int?
        public var cpu: Int
        /// The 5 minute load average, in tenths.
        public var load5Tenths: Int?
        public var memory: Int

        enum CodingKeys: String, CodingKey {
            case cores, cpu, memory
            case load5Tenths = "load5_tenths"
        }
    }

    public struct Workspace: Codable, Hashable, Sendable, Identifiable {
        public var labels: [String]? = nil
        public var id: String
        public var label: String
        public var branch: String?
        public var cwd: String
        /// The repository checkout it is; older computers leave it out.
        public var worktree: Worktree?
        /// The Herdr session it is in, when its computer names one; older
        /// computers, and Herdr 2 workspaces, leave it out.
        public var session: String?
        public var pullRequest: PullRequest?
        /// Commits on its branch that no pull request carries yet; older
        /// computers leave it out.
        public var unopenedCommits: Int?
        /// Its checkout has uncommitted changes, untracked files included,
        /// as the desktop marks it with a pencil; older computers leave it out.
        public var uncommitted: Bool? = nil
        public var chats: [ChatRow]
        public var terminals: [TerminalRow]
        /// The GitHub repository and branch its pull request would be on,
        /// which the phone reads directly with a leased token; older
        /// computers, and checkouts of other hosts, leave it out.
        public var github: GitHubRepository? = nil
        /// Its browser tabs on the desktop, in tab order; older computers
        /// leave them out (`browserTabs` reads that as none).
        public var browsers: [Browser]? = nil

        /// Its browser tabs, none from an older computer.
        public var browserTabs: [Browser] { browsers ?? [] }

        /// Agent-specific labels first, followed by labels shared by the checkout.
        public func rowLabels(agent: [String]?) -> [String] {
            var seen = Set<String>()
            return ((agent ?? []) + (labels ?? [])).filter { seen.insert($0.lowercased()).inserted }
        }

        /// Its pull request is merged, so the work here is done.
        public var merged: Bool { pullRequest?.tone == .merged }

        enum CodingKeys: String, CodingKey {
            case id, label, labels, branch, cwd, worktree, session, chats, terminals, github, browsers
            case pullRequest = "pull_request"
            case unopenedCommits = "unopened_commits"
            case uncommitted
        }
    }

    /// The repository a workspace's checkout belongs to, as Herdr reports
    /// it: every checkout of one repository shares `key`.
    public struct Worktree: Codable, Hashable, Sendable {
        public var key: String
        /// The repository's name.
        public var label: String
        /// A linked worktree rather than the repository's own checkout.
        public var linked: Bool

        enum CodingKeys: String, CodingKey {
            case key, label
            case linked = "is_linked_worktree"
        }
    }

    public struct PullRequest: Codable, Hashable, Sendable {
        public var number: UInt64
        public var url: String
        public var tone: Tone

        public init(number: UInt64, url: String, tone: Tone) {
            self.number = number
            self.url = url
            self.tone = tone
        }

        /// What the badge says, before a theme colors it.
        public enum Tone: String, Codable, Hashable, Sendable {
            case attention, held, merged, queued, ready, waiting, other

            public init(from decoder: Decoder) throws {
                self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .other
            }
        }
    }

    public struct ChatRow: Codable, Hashable, Sendable, Identifiable {
        public var labels: [String]? = nil
        public var pane: String
        public var tab: String
        public var title: String
        /// Herdr's name for the agent, such as `claude`.
        public var agent: String?
        public var status: AgentStatus
        /// Starred on some device; lists show it first. Older computers
        /// leave it out, and so does an unstarred chat.
        public var favorite: Bool? = nil
        /// It replied since anyone last read it, on any device. Older
        /// computers leave it out, and so does a chat read.
        public var unread: Bool? = nil
        /// The terminal backend its pane runs on (`herdr`, `herdr-core`,
        /// `tmux`); absent from older computers.
        public var backend: String? = nil
        /// Absent until the daemon has linked the chat.
        public var summary: Summary?

        public var id: String { pane }

        /// The backend as the desktop names it, such as `Herdr 2`; a
        /// backend this app does not know shows as sent.
        public var backendName: String? {
            backend.map { backend in
                switch backend {
                case "herdr": "Herdr 1"
                case "herdr-core": "Herdr 2"
                case "tmux": "tmux"
                default: backend
                }
            }
        }
    }

    /// A chat as a row shows it, from the daemon's live transcript.
    public struct Summary: Codable, Hashable, Sendable {
        public var connected: Bool
        public var status: Status
        /// The oldest question waiting.
        public var question: Permission?
        public var questions: Int
        /// The start of the agent's latest answer, on one line.
        public var lastText: String?
        /// The start of the first prompt, for a chat its agent has not
        /// titled; absent before one is sent, and from older computers.
        public var firstPrompt: String? = nil
        /// What the chat's agent said of where it stands when the person
        /// asked; absent until then, and from older computers.
        public var rowSummary: RowSummary? = nil
        public var turnStartedMs: UInt64?
        /// When the latest turn ended; absent from older computers.
        public var lastTurnEndedMs: UInt64?
        public var usagePercent: Int?

        enum CodingKeys: String, CodingKey {
            case connected, status, question, questions
            case lastText = "last_text"
            case firstPrompt = "first_prompt"
            case rowSummary = "row_summary"
            case turnStartedMs = "turn_started_ms"
            case lastTurnEndedMs = "last_turn_ended_ms"
            case usagePercent = "usage_percent"
        }
    }

    public struct TerminalRow: Codable, Hashable, Sendable, Identifiable {
        public var tab: String
        public var label: String
        public var cwd: String?
        public var zoomed: Bool
        /// What its menu may do besides closing (`rename`, `split`,
        /// `zoom`): a Herdr desktop space's tab keeps its layout and names
        /// there. Older computers send none and allow them all.
        public var actions: [String]? = nil
        public var panes: [Pane]
        /// The agent Herdr detects in it, the most pressing first.
        public var agent: DetectedAgent?
        /// What the tab's menu may move into a chat
        /// (`POST /api/v2/term/{pane}/convert`); absent when nothing can,
        /// and from older computers.
        public var convert: ConvertOffer?

        public var id: String { tab }

        /// A terminal agent that may move into a chat: its pane, and which
        /// agent it is, which the request names back so a computer refuses
        /// one replaced since.
        public struct ConvertOffer: Codable, Hashable, Sendable {
            /// Herdr's name for the agent, such as `claude`.
            public var agent: String
            public var pane: String
        }

        /// The pane a phone opens first: the focused one, else the first.
        public var firstPane: Pane? { panes.first { $0.focused } ?? panes.first }

        /// What a terminal tab's menu may do with it.
        public enum Action: String, Sendable {
            case rename, split, zoom
        }

        /// Whether the computer would do `action` with this tab.
        public func offers(_ action: Action) -> Bool {
            actions?.contains(action.rawValue) ?? true
        }

        public struct Pane: Codable, Hashable, Sendable, Identifiable {
            public var pane: String
            public var label: String?
            public var cwd: String?
            public var focused: Bool
            /// What runs in front of its shell; absent when the computer's
            /// Herdr does not say, as Herdr 1 does not, and from older
            /// computers.
            public var job: Job? = nil
            public var id: String { pane }
        }

        /// What a terminal pane runs in front of its shell.
        public enum Job: Codable, Hashable, Sendable {
            /// Its shell waits at a prompt.
            case idle
            /// A program runs: its command line, on one bounded line.
            case running(command: String)
            /// A state this app does not know yet, from a newer computer.
            case other

            private enum CodingKeys: String, CodingKey { case state, command }

            public init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: CodingKeys.self)
                switch try container.decode(String.self, forKey: .state) {
                case "idle": self = .idle
                case "running": self = .running(command: try container.decode(String.self, forKey: .command))
                default: self = .other
                }
            }

            public func encode(to encoder: Encoder) throws {
                var container = encoder.container(keyedBy: CodingKeys.self)
                switch self {
                case .idle: try container.encode("idle", forKey: .state)
                case let .running(command):
                    try container.encode("running", forKey: .state)
                    try container.encode(command, forKey: .command)
                case .other: try container.encode("other", forKey: .state)
                }
            }
        }

        public struct DetectedAgent: Codable, Hashable, Sendable {
            public var labels: [String]? = nil
            public var name: String?
            public var status: AgentStatus
            /// The pane it runs in; older computers leave it out.
            public var pane: String?
            /// What it works on, from its terminal title.
            public var title: String?
            /// When the computer saw it last change state; unknown until
            /// it does, and from older computers.
            public var changedMs: UInt64?
            /// What it last said, read off its screen: its latest
            /// paragraph, one item to a line. Absent until read, and from
            /// older computers.
            public var preview: String?
            /// Whether its conversation opens as a read-only chat on its
            /// pane, beside the terminal; older computers leave it out.
            public var transcript: Bool?
            /// Its pane was starred on some device; absent when not, and
            /// from older computers.
            public var favorite: Bool? = nil
            /// It finished since anyone last looked at it, on any device;
            /// absent when not, and from older computers.
            public var unread: Bool? = nil

            enum CodingKeys: String, CodingKey {
                case name, status, pane, title, labels, preview, transcript, favorite, unread
                case changedMs = "changed_ms"
            }

            /// Whether the computer shows its conversation as a chat.
            public var opensAsChat: Bool { transcript == true && pane != nil }
        }

        /// The pane a phone opens for the tab's agent: its own, else the
        /// first.
        public var agentPane: Pane? {
            agent?.pane.flatMap { pane in panes.first { $0.pane == pane } } ?? firstPane
        }
    }

    /// Herdr's own status for a pane's agent.
    public enum AgentStatus: String, Codable, Hashable, Sendable {
        case unknown, idle, working, blocked, done

        public init(from decoder: Decoder) throws {
            self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .unknown
        }
    }
}
