/// The user's choice for new terminals. With no explicit
/// choice the older herdr_2_terminals setting still selects Herdr 1 or 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TerminalBackend {
    #[serde(rename = "herdr")]
    Herdr,
    #[serde(rename = "herdr-core")]
    Core,
    #[serde(rename = "tmux")]
    Tmux,
}

impl TerminalBackend {
    pub fn available(self, tmux: bool) -> bool {
        self != Self::Tmux || tmux
    }

    /// An unavailable backend falls back to the pre-selector preference.
    pub fn selected(choice: Option<Self>, legacy_core: bool, tmux: bool) -> Self {
        choice
            .filter(|backend| backend.available(tmux))
            .unwrap_or(if legacy_core { Self::Core } else { Self::Herdr })
    }

    pub fn owner(id: &crate::TerminalId) -> Self {
        if id.is_tmux() { Self::Tmux } else { Self::Core }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Herdr => "herdr",
            Self::Core => "herdr-core",
            Self::Tmux => "tmux",
        }
    }
}

/// The provider for the first pane of a new checkout. T3 starts a thread
/// served by sheprd-acp on the host's terminal transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WorktreeBackend {
    #[serde(rename = "t3code")]
    T3,
    #[serde(untagged)]
    Terminal(TerminalBackend),
}

impl WorktreeBackend {
    pub const HERDR: Self = Self::Terminal(TerminalBackend::Herdr);
    pub const CORE: Self = Self::Terminal(TerminalBackend::Core);
    pub const TMUX: Self = Self::Terminal(TerminalBackend::Tmux);

    pub fn parse(name: &str) -> Option<Self> {
        [Self::HERDR, Self::CORE, Self::TMUX, Self::T3]
            .into_iter()
            .find(|choice| match choice {
                Self::Terminal(terminal) => terminal.name() == name,
                Self::T3 => name == "t3code",
            })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::HERDR => "Herdr 1",
            Self::CORE => "Herdr 2",
            Self::TMUX => "tmux",
            Self::T3 => "T3 Code",
        }
    }
}
