//! The Settings panes (10 macOS-style sidebar destinations) and the leaf
//! sections (pages and drill-down sub-pages) they organize.
// i18n: migrated
use crate::i18n;

/// One top-level destination in the Settings sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    General,
    Appearance,
    Workspace,
    Agents,
    Code,
    Notifications,
    #[cfg(any(feature = "cloud", target_os = "macos"))]
    Cloud,
    Remote,
    Labs,
    Configuration,
}

impl Pane {
    /// Sidebar order: grouped into four logical clusters separated by subtle
    /// dividers (Core, Agents & Tools, Machines & Remote, System).
    pub(super) const ALL: &[Self] = &[
        Self::General,
        Self::Appearance,
        Self::Workspace,
        Self::Agents,
        Self::Code,
        Self::Notifications,
        #[cfg(any(feature = "cloud", target_os = "macos"))]
        Self::Cloud,
        Self::Remote,
        Self::Labs,
        Self::Configuration,
    ];

    /// The leaf page shown when clicking this pane directly.
    pub(super) const fn root(self) -> Section {
        match self {
            Self::General => Section::General,
            Self::Appearance => Section::Theme,
            Self::Workspace => Section::Sidebar,
            Self::Agents => Section::Chat,
            Self::Code => Section::Code,
            Self::Notifications => Section::Notifications,
            #[cfg(feature = "cloud")]
            Self::Cloud => Section::CloudDevices,
            #[cfg(all(not(feature = "cloud"), target_os = "macos"))]
            Self::Cloud => Section::Machines,
            Self::Remote => Section::RemoteControl,
            Self::Labs => Section::Labs,
            Self::Configuration => Section::Configuration,
        }
    }

    /// Logical sidebar cluster (0..=3); a thin divider renders when the
    /// cluster changes between consecutive panes.
    pub(super) const fn cluster(self) -> u8 {
        match self {
            Self::General | Self::Appearance | Self::Workspace => 0,
            Self::Agents | Self::Code | Self::Notifications => 1,
            #[cfg(any(feature = "cloud", target_os = "macos"))]
            Self::Cloud => 2,
            Self::Remote => 2,
            Self::Labs | Self::Configuration => 3,
        }
    }

    pub(super) fn label(self) -> String {
        i18n::message(self.message(), &[])
    }

    pub(super) const fn message(self) -> &'static str {
        match self {
            Self::General => "settings-section-general",
            Self::Appearance => "settings-pane-appearance",
            Self::Workspace => "settings-pane-workspace",
            Self::Agents => "settings-pane-agents",
            Self::Code => "settings-pane-code",
            Self::Notifications => "settings-section-notifications",
            #[cfg(any(feature = "cloud", target_os = "macos"))]
            Self::Cloud => "settings-pane-cloud",
            Self::Remote => "settings-pane-remote",
            Self::Labs => "settings-section-labs",
            Self::Configuration => "settings-section-configuration",
        }
    }

    pub(super) const fn icon(self) -> &'static str {
        match self {
            Self::General => "icons/settings.svg",
            Self::Appearance => "icons/theme.svg",
            Self::Workspace => "icons/panel-left.svg",
            Self::Agents => "icons/chat.svg",
            Self::Code => "icons/vscode.svg",
            Self::Notifications => "icons/bell.svg",
            #[cfg(any(feature = "cloud", target_os = "macos"))]
            Self::Cloud => "icons/globe.svg",
            Self::Remote => "icons/phone.svg",
            Self::Labs => "icons/sparkles.svg",
            Self::Configuration => "icons/file.svg",
        }
    }

    /// macOS-inspired saturated squircle fill color for this pane's icon badge.
    pub(super) const fn squircle_color(self) -> u32 {
        match self {
            Self::General => 0x6e6e73,
            Self::Appearance => 0x9b51e0,
            Self::Workspace => 0x0a84ff,
            Self::Agents => 0x5e5ce6,
            Self::Code => 0x0284c7,
            Self::Notifications => 0xe11d48,
            #[cfg(any(feature = "cloud", target_os = "macos"))]
            Self::Cloud => 0xea580c,
            Self::Remote => 0x16a34a,
            Self::Labs => 0xd97706,
            Self::Configuration => 0x475569,
        }
    }

    pub(super) fn selector(self) -> String {
        self.root().selector()
    }

    /// Child index in `#settings-sections`, accounting for inter-cluster
    /// divider elements so `scroll_to_item` lands directly on this pane.
    pub(super) fn nav_item(self) -> usize {
        let mut item = 0;
        let mut prev_cluster = None;
        for &pane in Self::ALL {
            if let Some(prev) = prev_cluster
                && prev != pane.cluster()
            {
                item += 1;
            }
            if pane == self {
                return item;
            }
            item += 1;
            prev_cluster = Some(pane.cluster());
        }
        item
    }
}

/// One addressable Settings page or drill-down sub-page. Every existing page
/// stays directly addressable by CLI (`sheprd ui settings <name>`), agent
/// guidance, and search while the sidebar presents the consolidated 10 panes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Section {
    General,
    #[default]
    Theme,
    Fonts,
    Sidebar,
    Tabs,
    StatusBar,
    Indicators,
    Chat,
    Voice,
    TextShortcuts,
    Code,
    Integrations,
    Plugins,
    Notifications,
    #[cfg(feature = "cloud")]
    CloudDevices,
    #[cfg(target_os = "macos")]
    Machines,
    RemoteControl,
    Fleet,
    Labs,
    Configuration,
}

impl Section {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Fleet => "fleet",
            Self::Tabs => "tabs",
            Self::TextShortcuts => "text-shortcuts",
            _ => self
                .message()
                .strip_prefix("settings-section-")
                .unwrap_or(self.message()),
        }
    }

    /// Every addressable Settings page, grouped under its owning [`Pane`].
    pub(super) const ALL: &[Self] = &[
        Self::General,
        Self::Theme,
        Self::Fonts,
        Self::Sidebar,
        Self::Tabs,
        Self::StatusBar,
        Self::Indicators,
        Self::Chat,
        Self::Voice,
        Self::TextShortcuts,
        Self::Code,
        Self::Integrations,
        Self::Plugins,
        Self::Notifications,
        #[cfg(feature = "cloud")]
        Self::CloudDevices,
        #[cfg(target_os = "macos")]
        Self::Machines,
        Self::RemoteControl,
        Self::Fleet,
        Self::Labs,
        Self::Configuration,
    ];

    /// The top-level sidebar [`Pane`] that owns this section.
    pub(super) const fn pane(self) -> Pane {
        match self {
            Self::General => Pane::General,
            Self::Theme | Self::Fonts => Pane::Appearance,
            Self::Sidebar | Self::Tabs | Self::StatusBar | Self::Indicators => Pane::Workspace,
            Self::Chat | Self::Voice | Self::TextShortcuts => Pane::Agents,
            Self::Code | Self::Integrations | Self::Plugins => Pane::Code,
            Self::Notifications => Pane::Notifications,
            #[cfg(feature = "cloud")]
            Self::CloudDevices => Pane::Cloud,
            #[cfg(target_os = "macos")]
            Self::Machines => Pane::Cloud,
            Self::RemoteControl | Self::Fleet => Pane::Remote,
            Self::Labs => Pane::Labs,
            Self::Configuration => Pane::Configuration,
        }
    }

    /// Whether this section is the root view of its owning sidebar [`Pane`].
    pub(super) fn is_pane_root(self) -> bool {
        self.pane().root() == self
    }

    pub(super) fn label(self) -> String {
        i18n::message(self.message(), &[])
    }

    /// The message naming the page, which search also matches.
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Theme => "settings-section-theme",
            Self::Sidebar => "settings-section-sidebar",
            Self::Indicators => "settings-section-indicators",
            Self::Fonts => "settings-section-fonts",
            Self::StatusBar => "settings-section-status-bar",
            Self::General => "settings-section-general",
            Self::Tabs => "settings-section-tabs-and-panes",
            Self::Chat => "settings-section-chat",
            Self::Code => "settings-section-code",
            Self::Notifications => "settings-section-notifications",
            Self::Voice => "settings-section-voice",
            Self::TextShortcuts => "settings-text-shortcuts-section",
            Self::Integrations => "settings-section-integrations",
            Self::Plugins => "settings-section-plugins",
            #[cfg(feature = "cloud")]
            Self::CloudDevices => "settings-section-cloud-devices",
            #[cfg(target_os = "macos")]
            Self::Machines => "settings-section-machines",
            Self::RemoteControl => "settings-section-remote-control",
            Self::Fleet => "settings-fleet-section",
            Self::Labs => "settings-section-labs",
            Self::Configuration => "settings-section-configuration",
        }
    }

    pub(super) fn lead(self) -> Option<String> {
        let id = match self {
            Self::General => "settings-lead-general",
            Self::Theme => "settings-lead-theme",
            Self::Sidebar => "settings-lead-sidebar",
            Self::Indicators => "settings-lead-indicators",
            Self::Fonts => "settings-lead-fonts",
            Self::StatusBar => "settings-lead-status-bar",
            Self::Chat => "settings-lead-chat",
            Self::Code => "settings-lead-code",
            Self::Integrations => "settings-lead-integrations",
            Self::Plugins => "settings-lead-plugins",
            Self::Voice => "settings-voice-lead",
            Self::TextShortcuts => "settings-text-shortcuts-lead",
            #[cfg(feature = "cloud")]
            Self::CloudDevices => "settings-lead-cloud-devices",
            #[cfg(target_os = "macos")]
            Self::Machines => "settings-lead-machines",
            Self::RemoteControl => "settings-lead-remote-control",
            Self::Fleet => "settings-fleet-lead",
            Self::Labs => "settings-lead-labs",
            Self::Configuration => "settings-lead-configuration",
            Self::Tabs | Self::Notifications => return None,
        };
        Some(i18n::message(id, &[]))
    }

    pub(super) const fn icon(self) -> &'static str {
        match self {
            Self::Theme => "icons/theme.svg",
            Self::Sidebar => "icons/panel-left.svg",
            Self::Indicators => "icons/pulse.svg",
            Self::Fonts => "icons/pencil.svg",
            Self::StatusBar => "icons/status-bar.svg",
            Self::General => "icons/settings.svg",
            Self::Tabs => "icons/tabs.svg",
            Self::Chat => "icons/chat.svg",
            Self::Code => "icons/vscode.svg",
            Self::Notifications => "icons/bell.svg",
            Self::Voice => "icons/pulse.svg",
            Self::TextShortcuts => "icons/note.svg",
            Self::Integrations => "icons/agent-generic.svg",
            Self::Plugins => "icons/plug.svg",
            #[cfg(feature = "cloud")]
            Self::CloudDevices => "icons/globe.svg",
            #[cfg(target_os = "macos")]
            Self::Machines => "icons/computer.svg",
            Self::RemoteControl => "icons/phone.svg",
            Self::Fleet => "icons/globe.svg",
            Self::Labs => "icons/sparkles.svg",
            Self::Configuration => "icons/file.svg",
        }
    }

    pub(super) const fn squircle_color(self) -> u32 {
        self.pane().squircle_color()
    }

    /// The page's selector, the same in every language: its message ID.
    pub(super) fn selector(self) -> String {
        self.message().to_owned()
    }

    /// The owning pane's index in `#settings-sections`.
    pub(super) fn nav_item(self) -> usize {
        self.pane().nav_item()
    }
}
