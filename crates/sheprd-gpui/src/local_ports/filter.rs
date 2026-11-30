//! Scope tabs, search filtering, and 3-tier classification (Dev & Services,
//! Desktop Apps, System) for the Ports section.
// i18n: migrated

use super::{Listener, home_relative, section::Owned};
use crate::{
    SheprdWindow, i18n::fl, listening_ports::Bind, processes::Identity, search_input::SearchInput,
};
use gpui::{Context, Entity, Subscription, prelude::*};
use std::path::Path;

/// Uniquely names one listening row across refreshes even as rows reorder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PortKey {
    pub number: u16,
    pub identity: Identity,
}

/// The three tiers of listeners shown in Smart View: developer servers and
/// local services first, desktop apps apart, and OS daemons last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Category {
    #[default]
    Dev,
    App,
    System,
}

/// Which subset of listeners the Ports table shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Dev & Services on top, then collapsible Desktop Apps and System groups.
    #[default]
    Smart,
    /// Only developer servers, Herdr workspace processes, and local services.
    Dev,
    /// Listeners bound beyond loopback (`*:port` or a specific LAN address).
    Exposed,
    /// Desktop and background macOS app bundles.
    Apps,
    /// Operating-system listeners.
    System,
}

impl Scope {
    pub(crate) const ALL: [Self; 5] = [
        Self::Smart,
        Self::Dev,
        Self::Exposed,
        Self::Apps,
        Self::System,
    ];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Smart => "smart",
            Self::Dev => "dev",
            Self::Exposed => "exposed",
            Self::Apps => "apps",
            Self::System => "system",
        }
    }

    pub(crate) fn label(self) -> String {
        match self {
            Self::Smart => fl!("local-ports-scope-smart"),
            Self::Dev => fl!("local-ports-scope-dev"),
            Self::Exposed => fl!("local-ports-scope-exposed"),
            Self::Apps => fl!("local-ports-scope-apps"),
            Self::System => fl!("local-ports-scope-system"),
        }
    }
}

/// Known developer tools or local infrastructure that run from inside a macOS
/// `.app` bundle and belong under Dev & Services rather than Desktop Apps.
const DEV_BUNDLE_HINTS: &[&str] = &[
    "sheprd",
    "orbstack",
    "docker",
    "podman",
    "postgres",
    "postgresql",
    "redis",
    "mysql",
    "mariadb",
    "mongodb",
    "dbngin",
    "herd",
    "mamp",
    "caddy",
    "nginx",
];

/// Whether `executable` (or `argv[0]` when the OS gave no executable path)
/// lives inside a macOS `.app` or `.appex` bundle that is a desktop/background
/// app rather than a developer tool or bundled CLI server. Arguments after
/// `argv[0]` are never searched for bundle paths so a server passed an `.app`
/// path as an argument stays in Dev & Services.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn is_desktop_app_executable(
    executable: Option<&Path>,
    process: &str,
    name: &str,
    arguments: &[String],
) -> bool {
    let exe = executable.or_else(|| arguments.first().map(Path::new));
    let Some(exe) = exe else {
        return false;
    };
    let outermost_bundle = exe
        .ancestors()
        .filter(|ancestor| {
            ancestor
                .extension()
                .is_some_and(|ext| ext == "app" || ext == "appex")
        })
        .last();
    let Some(bundle) = outermost_bundle else {
        return false;
    };
    let bundle_stem = bundle
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let exe_name = exe
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let lower_name = name.to_ascii_lowercase();
    let lower_proc = process.to_ascii_lowercase();
    if DEV_BUNDLE_HINTS.iter().any(|hint| {
        lower_name.contains(hint)
            || lower_proc.contains(hint)
            || bundle_stem.contains(hint)
            || exe_name.contains(hint)
    }) {
        return false;
    }
    // Bundled CLI servers like `/Applications/Ollama.app/Contents/Resources/ollama serve`.
    let in_resources = exe
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|dir| dir.to_string_lossy().eq_ignore_ascii_case("resources"));
    if in_resources && arguments.get(1).is_some_and(|arg| arg == "serve") {
        return false;
    }
    true
}

/// Classifies `listener` into Dev & Services, Desktop Apps, or System.
/// Listeners started inside a Herdr workspace are always Dev & Services.
pub(crate) fn classify(listener: &Listener, owned: bool) -> Category {
    if listener.system {
        Category::System
    } else if owned || !listener.desktop_app {
        Category::Dev
    } else {
        Category::App
    }
}

/// Whether `listener` listens beyond loopback (`*` or a specific interface IP).
pub(crate) fn is_exposed(listener: &Listener) -> bool {
    !matches!(listener.bind, Bind::Loopback)
}

/// Formats `path` relative to `home`, hiding bare `/` (LaunchServices default
/// for macOS apps) which would otherwise render as `/ · /`.
pub(crate) fn clean_directory(path: &Path, home: Option<&Path>) -> Option<String> {
    if path == Path::new("/") {
        return None;
    }
    Some(home_relative(path, home))
}

/// The Ports section's search field and parsed lowercase words.
pub(crate) struct LocalPortsSearch {
    pub(super) input: Entity<SearchInput>,
    /// Every word must match at least one field of a listener.
    words: Vec<String>,
    _changed: Subscription,
}

impl LocalPortsSearch {
    pub(crate) fn new(cx: &mut Context<SheprdWindow>) -> Self {
        let input = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(|| fl!("local-ports-search"), cx);
            input.set_frameless(cx);
            input
        });
        let changed = cx.subscribe(
            &input,
            |this, input, _: &crate::search_input::Changed, cx| {
                this.local_ports_search.words = split_words(input.read(cx).text());
                cx.notify();
            },
        );
        Self {
            input,
            words: Vec::new(),
            _changed: changed,
        }
    }

    pub(crate) fn active(&self) -> bool {
        !self.words.is_empty()
    }

    pub(crate) fn matches(
        &self,
        listener: &Listener,
        owner: Option<&Owned>,
        home: Option<&Path>,
    ) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let port = listener.number.to_string();
        let pid = listener.identity.pid.to_string();
        let address = listener.address();
        let dir = listener
            .directory
            .as_deref()
            .and_then(|path| clean_directory(path, home));
        let fields = [
            port.as_str(),
            pid.as_str(),
            address.as_str(),
            listener.name.as_str(),
            listener.process.as_str(),
            listener.command.as_str(),
            listener.project.as_deref().unwrap_or_default(),
            dir.as_deref().unwrap_or_default(),
            owner.map_or("", |owned| owned.label.as_str()),
        ];
        self.words.iter().all(|word| {
            fields
                .iter()
                .any(|field| field.to_lowercase().contains(word.as_str()))
        })
    }
}

fn split_words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_lowercase).collect()
}

/// Counts for each scope tab after applying the search query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ScopeCounts {
    pub total: usize,
    pub dev: usize,
    pub exposed: usize,
    pub apps: usize,
    pub system: usize,
}

impl ScopeCounts {
    pub(crate) fn of(self, scope: Scope) -> usize {
        match scope {
            Scope::Smart => self.total,
            Scope::Dev => self.dev,
            Scope::Exposed => self.exposed,
            Scope::Apps => self.apps,
            Scope::System => self.system,
        }
    }
}
