//! The Ports section and its confirmation against a headless window.
use super::*;
use crate::{
    SheprdWindow,
    menu::Page,
    sidebar::{
        ActivityPanel,
        layout_tests::{SidebarFixture, fixture_window, full_draw},
    },
};
use gpui::{AppContext as _, Entity, Modifiers, VisualTestContext, px, size};

fn fixture(
    cx: &mut gpui::TestAppContext,
    listing: Vec<Listener>,
) -> (Entity<SheprdWindow>, &mut VisualTestContext, Channels) {
    let (ports, updates, commands) = LocalPorts::fake();
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.config.sidebar_style.activity_bar = true;
            view.local_ports = ports;
            view.local_ports.seed(listing);
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(1100.), px(700.)));
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Ports, window, cx)
        });
        window.refresh();
        full_draw(window, cx).clear(cx);
    });
    (
        view,
        cx,
        Channels {
            commands,
            _updates: updates,
        },
    )
}

/// The fake worker's ends: its commands, and the answers it never sends,
/// kept open so the window does not take it for stopped.
struct Channels {
    commands: mpsc::Receiver<Command>,
    _updates: mpsc::SyncSender<Update>,
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        full_draw(window, cx).clear(cx);
    });
}

#[gpui::test]
fn ports_list_each_listener_across_the_window(cx: &mut gpui::TestAppContext) {
    let mut paused = listener(8080, 4343, 20);
    paused.paused = true;
    let (_, cx, _channels) = fixture(cx, vec![listener(3000, 4242, 10), paused]);
    let section = cx.debug_bounds("local-ports-section").unwrap();
    assert_eq!(
        section.left(),
        cx.debug_bounds("activity-bar").unwrap().right()
    );
    assert!(cx.debug_bounds("local-ports-refresh").is_some() || !SUPPORTED);
    for selector in [
        "local-port-0",
        "local-port-0-open",
        "local-port-0-pause",
        "local-port-0-stop",
        "local-port-1",
        "local-port-1-resume",
        "local-port-1-stop",
    ] {
        let bounds = cx.debug_bounds(selector);
        assert!(bounds.is_some(), "{selector}");
        assert!(section.contains(&bounds.unwrap().origin), "{selector}");
    }
    assert!(cx.debug_bounds("local-port-1-pause").is_none());
    assert!(cx.debug_bounds("local-port-0-resume").is_none());
}

#[gpui::test]
fn nothing_listening_says_so(cx: &mut gpui::TestAppContext) {
    let (_, cx, _channels) = fixture(cx, Vec::new());
    assert!(cx.debug_bounds("local-ports-empty").is_some());
    assert!(cx.debug_bounds("local-port-0").is_none());
}

#[gpui::test]
fn stopping_asks_first_and_signals_only_once_confirmed(cx: &mut gpui::TestAppContext) {
    let (view, cx, channels) = fixture(cx, vec![listener(3000, 4242, 10)]);
    let stop = cx.debug_bounds("local-port-0-stop").unwrap().center();
    cx.simulate_click(stop, Modifiers::default());
    redraw(cx);
    assert!(view.read_with(cx, |v, _| v.menu.page == Some(Page::PortSignal)));
    assert!(cx.debug_bounds("port-signal-row-0").is_some());
    assert!(channels.commands.try_recv().is_err());
    let cancel = cx.debug_bounds("port-signal-cancel").unwrap().center();
    cx.simulate_click(cancel, Modifiers::default());
    redraw(cx);
    assert!(view.read_with(cx, |v, _| v.menu.page.is_none()));
    assert!(channels.commands.try_recv().is_err());

    cx.simulate_click(stop, Modifiers::default());
    redraw(cx);
    let confirm = cx.debug_bounds("port-signal-confirm").unwrap().center();
    cx.simulate_click(confirm, Modifiers::default());
    assert_eq!(
        channels.commands.try_recv().unwrap(),
        Command::Signal(
            PortAction::Stop,
            vec![Identity {
                pid: 4242,
                started: 10
            }]
        )
    );
    assert!(view.read_with(cx, |v, _| v.menu.page.is_none() && v.local_ports.acting()));
}

#[gpui::test]
fn resuming_needs_no_question(cx: &mut gpui::TestAppContext) {
    let mut paused = listener(3000, 4242, 10);
    paused.paused = true;
    let (view, cx, channels) = fixture(cx, vec![paused]);
    let resume = cx.debug_bounds("local-port-0-resume").unwrap().center();
    cx.simulate_click(resume, Modifiers::default());
    assert!(view.read_with(cx, |v, _| v.menu.page.is_none()));
    assert_eq!(
        channels.commands.try_recv().unwrap(),
        Command::Signal(
            PortAction::Resume,
            vec![Identity {
                pid: 4242,
                started: 10
            }]
        )
    );
}

#[gpui::test]
fn the_systems_listeners_follow_the_users_and_sorting_reorders(cx: &mut gpui::TestAppContext) {
    let system = Listener {
        name: "ControlCenter".into(),
        process: "ControlCenter".into(),
        system: true,
        ..listener(5000, 100, 1)
    };
    let busy = Listener {
        cpu: Some(40.),
        memory: 300 << 20,
        ..listener(8080, 4343, 20)
    };
    let (view, cx, _channels) = fixture(cx, vec![system, listener(3000, 4242, 10), busy]);
    let heading = cx.debug_bounds("local-ports-system").unwrap();
    assert!(cx.debug_bounds("local-port-1").unwrap().bottom() <= heading.top());
    // System listeners start collapsed by default and expand when clicked.
    assert!(cx.debug_bounds("local-port-2").is_none());
    cx.simulate_click(heading.center(), Modifiers::default());
    redraw(cx);
    let heading = cx.debug_bounds("local-ports-system").unwrap();
    assert!(heading.bottom() <= cx.debug_bounds("local-port-2").unwrap().top());
    let first = |cx: &mut VisualTestContext| {
        view.read_with(cx, |v, _| {
            order(v.local_ports.listing().unwrap(), v.local_ports.sort)[0].number
        })
    };
    assert_eq!(first(cx), 3000);
    let cpu = cx.debug_bounds("local-ports-sort-cpu").unwrap().center();
    cx.simulate_click(cpu, Modifiers::default());
    redraw(cx);
    assert_eq!(view.read_with(cx, |v, _| v.local_ports.sort), Sort::Cpu);
    assert_eq!(first(cx), 8080);
    assert!(cx.debug_bounds("local-port-0-usage").is_some());
}

#[gpui::test]
fn clicking_a_row_opens_and_closes_the_inspector_pane(cx: &mut gpui::TestAppContext) {
    let (_, cx, _channels) = fixture(cx, vec![listener(3000, 4242, 10)]);
    assert!(cx.debug_bounds("local-ports-inspector").is_none());

    let row = cx.debug_bounds("local-port-0").unwrap().center();
    cx.simulate_click(row, Modifiers::default());
    redraw(cx);
    for selector in [
        "local-ports-inspector",
        "local-ports-inspector-open",
        "local-ports-inspector-copy",
        "local-ports-inspector-copy-cmd",
        "local-ports-inspector-stop",
        "local-ports-inspector-close",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }

    let close = cx
        .debug_bounds("local-ports-inspector-close")
        .unwrap()
        .center();
    cx.simulate_click(close, Modifiers::default());
    redraw(cx);
    assert!(cx.debug_bounds("local-ports-inspector").is_none());
}

#[gpui::test]
fn inspector_clamps_wide_saved_width_and_goes_solo_at_640px(cx: &mut gpui::TestAppContext) {
    let (view, cx, _channels) = fixture(cx, vec![listener(3000, 4242, 10)]);
    let row = cx.debug_bounds("local-port-0").unwrap().center();
    cx.simulate_click(row, Modifiers::default());
    cx.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.local_ports.pane_width = 950.;
            cx.notify();
        });
    });
    redraw(cx);

    let section = cx.debug_bounds("local-ports-section").unwrap();
    let pane = cx.debug_bounds("local-ports-inspector-pane").unwrap();
    let row_bounds = cx.debug_bounds("local-port-0").unwrap();
    let stop_bounds = cx.debug_bounds("local-port-0-stop").unwrap();
    assert!(pane.right() <= section.right(), "{pane:?} {section:?}");
    assert!(
        row_bounds.right() <= pane.left(),
        "{row_bounds:?} overlaps {pane:?}"
    );
    assert!(
        stop_bounds.right() <= pane.left(),
        "{stop_bounds:?} overflows table into {pane:?}"
    );

    // At 640px (native minimum window width), both panes cannot fit so the
    // inspector renders alone without crowding out the table.
    cx.simulate_resize(size(px(640.), px(700.)));
    redraw(cx);
    let section = cx.debug_bounds("local-ports-section").unwrap();
    let inspector = cx.debug_bounds("local-ports-inspector").unwrap();
    assert!(cx.debug_bounds("local-port-0").is_none());
    assert!(inspector.left() >= section.left() && inspector.right() <= section.right());

    let close = cx
        .debug_bounds("local-ports-inspector-close")
        .unwrap()
        .center();
    cx.simulate_click(close, Modifiers::default());
    redraw(cx);
    assert!(cx.debug_bounds("local-ports-inspector").is_none());
    assert!(cx.debug_bounds("local-port-0").is_some());
}

#[gpui::test]
fn scope_tabs_and_search_filter_listeners(cx: &mut gpui::TestAppContext) {
    let discord = Listener {
        name: "Discord".into(),
        process: "Discord Helper".into(),
        command: "/Applications/Discord.app/Contents/MacOS/Discord".into(),
        directory: Some(PathBuf::from("/")),
        project: Some("/".into()),
        desktop_app: true,
        ..listener(6463, 200, 5)
    };
    let exposed = Listener {
        name: "Sheprd".into(),
        process: "sheprd-remote-control".into(),
        command: "/Applications/Sheprd.app/Contents/MacOS/sheprd-remote-control serve".into(),
        bind: Bind::Any,
        ..listener(7443, 300, 6)
    };
    let system = Listener {
        name: "ControlCenter".into(),
        process: "ControlCenter".into(),
        system: true,
        ..listener(5000, 100, 1)
    };
    let (view, cx, _channels) =
        fixture(cx, vec![listener(3000, 4242, 10), discord, exposed, system]);

    // Smart View shows Dev rows and separates Desktop Apps + collapsed System.
    assert!(cx.debug_bounds("local-ports-apps").is_some());
    assert!(cx.debug_bounds("local-ports-system").is_some());
    assert!(cx.debug_bounds("local-port-2").is_some());
    assert!(cx.debug_bounds("local-port-3").is_none());

    // Switching to Exposed shows only the *:7443 listener.
    let exposed_tab = cx
        .debug_bounds("local-ports-scope-exposed")
        .unwrap()
        .center();
    cx.simulate_click(exposed_tab, Modifiers::default());
    redraw(cx);
    assert_eq!(
        view.read_with(cx, |v, _| v.local_ports.scope),
        Scope::Exposed
    );
    assert!(cx.debug_bounds("local-port-0").is_some());
    assert!(cx.debug_bounds("local-port-1").is_none());

    // Switching to Desktop Apps shows only Discord.
    let apps_tab = cx.debug_bounds("local-ports-scope-apps").unwrap().center();
    cx.simulate_click(apps_tab, Modifiers::default());
    redraw(cx);
    assert_eq!(view.read_with(cx, |v, _| v.local_ports.scope), Scope::Apps);
    assert!(cx.debug_bounds("local-port-0").is_some());
    assert!(cx.debug_bounds("local-port-1").is_none());

    // Search narrows across fields and shows a no-match note when empty.
    // On Windows the search input is hidden because local port scanning is
    // unsupported, so update the SearchInput entity directly there.
    if SUPPORTED {
        cx.update(|window, cx| {
            let focus = view
                .read(cx)
                .local_ports_search
                .input
                .read(cx)
                .focus
                .clone();
            window.focus(&focus, cx);
        });
        cx.simulate_input("no-such-port");
    } else {
        assert!(cx.debug_bounds("local-ports-search").is_none());
        let input = view.read_with(cx, |v, _| v.local_ports_search.input.clone());
        cx.update(|_, cx| {
            input.update(cx, |input, cx| {
                input.set_text_at("no-such-port", "no-such-port".len(), cx);
            });
        });
    }
    redraw(cx);
    assert!(cx.debug_bounds("local-ports-no-match").is_some());
    assert!(cx.debug_bounds("local-port-0").is_none());
    assert_eq!(
        cx.debug_bounds("local-ports-search-clear").is_some(),
        SUPPORTED
    );
}

#[test]
fn desktop_app_classification_and_clean_directory_filter_noise() {
    use crate::local_ports::filter::is_desktop_app_executable;

    let args = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();

    // Desktop & background .app/.appex executables classify as Desktop Apps.
    assert!(is_desktop_app_executable(
        Some(Path::new(
            "/Applications/Discord.app/Contents/Frameworks/Discord Helper.app/Contents/MacOS/Discord Helper"
        )),
        "Discord Helper",
        "Discord",
        &args(
            "/Applications/Discord.app/Contents/Frameworks/Discord Helper.app/Contents/MacOS/Discord Helper"
        ),
    ));
    assert!(is_desktop_app_executable(
        Some(Path::new("/Applications/Ollama.app/Contents/MacOS/Ollama")),
        "Ollama",
        "Ollama",
        &args("/Applications/Ollama.app/Contents/MacOS/Ollama"),
    ));
    assert!(is_desktop_app_executable(
        Some(Path::new(
            "/Applications/Tailscale.app/Contents/PlugIns/IPNExtension.appex/Contents/MacOS/IPNExtension"
        )),
        "IPNExtension",
        "Tailscale",
        &args(
            "/Applications/Tailscale.app/Contents/PlugIns/IPNExtension.appex/Contents/MacOS/IPNExtension"
        ),
    ));

    // Bundled CLI servers and dev infrastructure stay in Dev & Services.
    assert!(!is_desktop_app_executable(
        Some(Path::new(
            "/Applications/Ollama.app/Contents/Resources/ollama"
        )),
        "ollama",
        "Ollama",
        &args("/Applications/Ollama.app/Contents/Resources/ollama serve"),
    ));
    assert!(!is_desktop_app_executable(
        Some(Path::new(
            "/Applications/OrbStack.app/Contents/Frameworks/OrbStack Helper.app/Contents/MacOS/OrbStack Helper"
        )),
        "OrbStack Helper",
        "OrbStack",
        &args(
            "/Applications/OrbStack.app/Contents/Frameworks/OrbStack Helper.app/Contents/MacOS/OrbStack Helper vmgr"
        ),
    ));
    assert!(!is_desktop_app_executable(
        Some(Path::new(
            "/Applications/Sheprd.app/Contents/MacOS/sheprd-remote-control"
        )),
        "sheprd-remote-control",
        "Sheprd",
        &args("/Applications/Sheprd.app/Contents/MacOS/sheprd-remote-control serve"),
    ));

    // Arguments referencing an .app path must never reclassify a CLI server.
    let python_args = args(
        "python3 -m http.server 8000 --directory /Applications/Foo.app/Contents/Resources/site",
    );
    assert!(!is_desktop_app_executable(
        Some(Path::new("/usr/bin/python3")),
        "python3",
        "http.server 8000",
        &python_args,
    ));
    assert!(!is_desktop_app_executable(
        None,
        "python3",
        "http.server 8000",
        &python_args,
    ));

    let discord = Listener {
        name: "Discord".into(),
        desktop_app: true,
        ..listener(6463, 10, 1)
    };
    assert_eq!(discord.category(false), Category::App);
    assert_eq!(discord.category(true), Category::Dev);
    assert_eq!(clean_directory(Path::new("/"), None), None);
    assert_eq!(
        clean_directory(Path::new("/Users/dev/app"), Some(Path::new("/Users/dev"))).as_deref(),
        Some("~/app")
    );
}

#[gpui::test]
fn rows_wrap_inside_a_narrow_window(cx: &mut gpui::TestAppContext) {
    let (_, cx, _channels) = fixture(cx, vec![listener(3000, 4242, 10)]);
    cx.simulate_resize(size(px(480.), px(700.)));
    redraw(cx);
    let section = cx.debug_bounds("local-ports-section").unwrap();
    for selector in [
        "local-ports-header",
        "local-port-0",
        "local-port-0-usage",
        "local-port-0-open",
        "local-port-0-stop",
    ] {
        let bounds = cx.debug_bounds(selector).unwrap();
        assert!(
            bounds.left() >= section.left() && bounds.right() <= section.right(),
            "{selector} {bounds:?} overflows {section:?}"
        );
    }
}

#[gpui::test]
fn a_narrow_window_keeps_a_paused_process_named(cx: &mut gpui::TestAppContext) {
    let paused = Listener {
        name: "Python".into(),
        paused: true,
        ..listener(3000, 44632, 10)
    };
    let (_, cx, _channels) = fixture(cx, vec![paused]);
    redraw(cx);
    let whole = cx.debug_bounds("local-port-0-name").unwrap().size.width;
    cx.simulate_resize(size(px(480.), px(700.)));
    redraw(cx);
    let narrow = cx.debug_bounds("local-port-0-name").unwrap().size.width;
    assert_eq!(narrow, whole);
}

/// Windows lists nothing and says why, with nothing to refresh.
#[cfg(not(unix))]
#[gpui::test]
fn windows_says_the_section_is_unsupported(cx: &mut gpui::TestAppContext) {
    let (_, cx, _channels) = fixture(cx, Vec::new());
    assert!(cx.debug_bounds("local-ports-unsupported").is_some());
    assert!(cx.debug_bounds("local-ports-refresh").is_none());
    assert!(cx.debug_bounds("local-ports-error").is_none());
}

#[cfg(unix)]
#[gpui::test]
fn macos_and_linux_never_say_unsupported(cx: &mut gpui::TestAppContext) {
    let (_, cx, _channels) = fixture(cx, Vec::new());
    assert!(cx.debug_bounds("local-ports-unsupported").is_none());
    assert!(cx.debug_bounds("local-ports-refresh").is_some());
}
