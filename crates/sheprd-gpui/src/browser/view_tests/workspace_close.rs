use super::*;

#[gpui::test]
fn tabs_of_a_closed_workspace_are_forgotten_but_a_restart_keeps_them(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let open = |cx: &mut VisualTestContext, workspace: &str| {
        cx.update(|_, cx| {
            Store::update(cx, |store| {
                store.open(
                    tab_scope.clone(),
                    workspace,
                    Some(url("https://a.test/")),
                    None,
                )
            })
            .unwrap()
        })
    };
    let (kept, closed) = (open(cx, "w0"), open(cx, "w2"));
    let exists =
        |cx: &mut VisualTestContext, id| cx.update(|_, cx| cx.global::<Store>().get(id).is_some());
    let poll = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, boot: &str, count| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let mut next = snapshot(count);
                next.boot_id = boot.into();
                next.focused_workspace_id = Some("w0".into());
                view.live.snapshot = Some(Arc::new(next));
                view.poll_browser(window, cx);
            })
        });
    };
    poll(&view, cx, "boot-1", 3);
    // A daemon that restarted without w2 proves nothing about w2.
    poll(&view, cx, "boot-2", 2);
    assert!(exists(cx, closed));
    poll(&view, cx, "boot-2", 3);
    // The same daemon dropping w2 means it was closed.
    poll(&view, cx, "boot-2", 2);
    assert!(!exists(cx, closed));
    assert!(exists(cx, kept));
}

fn core_terminal(id: &str) -> Location {
    Location::core_terminal(
        crate::core_terminals::panes::Panes::single(sheprd_backend::TerminalId::new(id).unwrap()),
        false,
    )
}

#[gpui::test]
fn closing_last_herdr_1_pane_promotes_workspace_with_herdr_2_tabs_and_keeps_focus(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let (core_tab, web_tab) = cx.update(|_, cx| {
        Store::update(cx, |store| {
            let core_tab = store
                .open(tab_scope.clone(), "w2", Some(core_terminal("t1jjs")), None)
                .unwrap();
            let web_tab = store
                .open(tab_scope.clone(), "w2", Some(url("https://a.test/")), None)
                .unwrap();
            (core_tab, web_tab)
        })
    });

    // Observe w2 in front with a worktree folder and custom name.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(3);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w2".into());
            next.focused_tab_id = Some("t2".into());
            let w2 = next
                .workspaces
                .iter_mut()
                .find(|w| w.workspace_id == "w2")
                .unwrap();
            w2.label = "lucky-valley".into();
            w2.custom_label = true;
            w2.new_workspace_cwd = "/work/lucky-valley".into();
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
            view.follow_removed_front(cx);
        });
    });

    // Herdr 1 drops w2 (its last Herdr 1 pane closed) and shifts its focus to w0.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            next.focused_tab_id = Some("t0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
            view.follow_removed_front(cx);
        });
    });

    let kept_id = view.read_with(cx, |view, cx| {
        let kept_id = view.kept_in_front().unwrap().to_owned();
        assert_eq!(
            view.browser_key(),
            Some((tab_scope.clone(), kept_id.clone())),
            "focus must stay in the promoted worktree rather than jumping to w0"
        );
        let store = cx.global::<Store>();
        let saved = store.kept_workspace(&tab_scope, &kept_id).unwrap();
        assert_eq!(saved.label, "lucky-valley");
        assert_eq!(saved.cwd, "/work/lucky-valley");
        assert!(saved.custom);
        assert_eq!(store.get(core_tab).unwrap().workspace_id, kept_id);
        assert_eq!(store.get(web_tab).unwrap().workspace_id, kept_id);
        assert!(
            !store.has_ending(),
            "the surviving Herdr 2 terminal must not be killed"
        );
        kept_id
    });
    assert!(crate::browser::is_kept_id(&kept_id));
}

#[gpui::test]
fn background_herdr_1_workspace_with_herdr_2_tabs_promotes_without_stealing_focus(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let core_tab = cx.update(|_, cx| {
        Store::update(cx, |store| {
            store
                .open(tab_scope.clone(), "w2", Some(core_terminal("t_bg")), None)
                .unwrap()
        })
    });

    // User is focused on w0 while background w2 has a Herdr 2 tab.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(3);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            next.focused_tab_id = Some("t0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });

    // Background w2 disappears from Herdr 1.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            next.focused_tab_id = Some("t0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });

    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.kept_in_front(),
            None,
            "background promotion must not steal focus"
        );
        assert_eq!(view.browser_key(), Some((tab_scope.clone(), "w0".into())));
        let store = cx.global::<Store>();
        let moved = store.get(core_tab).unwrap();
        assert!(crate::browser::is_kept_id(&moved.workspace_id));
        assert!(!store.has_ending());
    });
}

#[gpui::test]
fn explicitly_closed_herdr_1_workspace_still_ends_its_herdr_2_tabs(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let core_tab = cx.update(|_, cx| {
        Store::update(cx, |store| {
            store
                .open(tab_scope.clone(), "w2", Some(core_terminal("t_end")), None)
                .unwrap()
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(3);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w2".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
            Store::update(cx, |store| {
                store.mark_closing_herdr_workspaces(&tab_scope, &["w2".into()])
            });
        });
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });

    cx.update(|_, cx| {
        Store::update(cx, |store| {
            assert!(store.get(core_tab).is_none());
            assert!(store.kept_workspaces(&tab_scope).next().is_none());
            let ending = store.take_ending();
            assert_eq!(ending.len(), 1);
            assert_eq!(ending[0].1.as_str(), "t_end");
        });
    });
}

#[gpui::test]
fn archive_script_removal_tears_down_herdr_2_tabs_instead_of_promoting(
    cx: &mut gpui::TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let removed_checkout = dir.path().join("removed-worktree");
    let checkout_str = removed_checkout.to_string_lossy().into_owned();
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let core_tab = cx.update(|_, cx| {
        Store::update(cx, |store| {
            store
                .open(tab_scope.clone(), "w2", Some(core_terminal("t_arch")), None)
                .unwrap()
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(3);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w2".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
            Store::update(cx, |store| {
                store.mark_archiving_herdr_workspace(
                    &tab_scope,
                    "boot-1",
                    "w2",
                    "t2",
                    &checkout_str,
                )
            });
        });
    });

    // Archive script succeeds and `herdr worktree remove` deletes the checkout
    // before dropping w2.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });
    cx.run_until_parked();

    cx.update(|_, cx| {
        Store::update(cx, |store| {
            assert!(store.get(core_tab).is_none());
            assert!(store.kept_workspaces(&tab_scope).next().is_none());
            let ending = store.take_ending();
            assert_eq!(ending.len(), 1);
            assert_eq!(ending[0].1.as_str(), "t_arch");
        });
    });
}

#[gpui::test]
fn failed_archive_script_exit_of_last_herdr_1_tab_promotes_and_keeps_herdr_2_tabs(
    cx: &mut gpui::TestAppContext,
) {
    // Checkout stays on disk because the archive script failed or was cancelled.
    let checkout = tempfile::tempdir().unwrap();
    let checkout_str = checkout.path().to_string_lossy().into_owned();
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let core_tab = cx.update(|_, cx| {
        Store::update(cx, |store| {
            store
                .open(
                    tab_scope.clone(),
                    "w2",
                    Some(core_terminal("t_survive")),
                    None,
                )
                .unwrap()
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(3);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w2".into());
            next.focused_tab_id = Some("t2".into());
            let w2 = next
                .workspaces
                .iter_mut()
                .find(|w| w.workspace_id == "w2")
                .unwrap();
            w2.label = "failed-archive".into();
            w2.custom_label = true;
            w2.new_workspace_cwd = checkout_str.clone();
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
            view.follow_removed_front(cx);
            Store::update(cx, |store| {
                store.mark_archiving_herdr_workspace(
                    &tab_scope,
                    "boot-1",
                    "w2",
                    "t2",
                    &checkout_str,
                )
            });
        });
    });

    // User exits the failed archive shell, closing the last Herdr 1 tab and
    // dropping w2 while the checkout still exists on disk. Even when
    // follow_removed_front runs before the checkout check finishes, successor
    // navigation defers so the promoted workspace regains focus.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            next.focused_tab_id = Some("t0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
            view.follow_removed_front(cx);
            assert!(
                view.pending_navigation.is_none(),
                "automatic successor navigation must defer while archive check runs"
            );
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |view, cx| view.follow_removed_front(cx)));

    view.read_with(cx, |view, cx| {
        let kept_id = view.kept_in_front().unwrap().to_owned();
        let store = cx.global::<Store>();
        let saved = store.kept_workspace(&tab_scope, &kept_id).unwrap();
        assert_eq!(saved.label, "failed-archive");
        assert_eq!(saved.cwd, checkout_str);
        assert_eq!(store.get(core_tab).unwrap().workspace_id, kept_id);
        assert!(
            !store.has_ending(),
            "closing a failed archive tab must never terminate surviving Herdr 2 terminals"
        );
        assert_eq!(
            store.archiving_herdr_checkout(&tab_scope, "boot-1", "w2"),
            None
        );
    });
}

#[gpui::test]
fn delayed_archive_check_promotes_without_stealing_focus_after_navigation(
    cx: &mut gpui::TestAppContext,
) {
    let checkout = tempfile::tempdir().unwrap();
    let checkout_str = checkout.path().to_string_lossy().into_owned();
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let core_tab = cx.update(|_, cx| {
        Store::update(cx, |store| {
            store
                .open(
                    tab_scope.clone(),
                    "w2",
                    Some(core_terminal("t_delayed")),
                    None,
                )
                .unwrap()
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(3);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w2".into());
            next.focused_tab_id = Some("t2".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
            Store::update(cx, |store| {
                store.mark_archiving_herdr_workspace(
                    &tab_scope,
                    "boot-1",
                    "w2",
                    "t2",
                    &checkout_str,
                )
            });
        });
    });

    // w2 disappears while its archive check starts in the background, shifting
    // Herdr 1's focus to w0.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            next.focused_tab_id = Some("t0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });

    // Before the background check settles, the user navigates to w1.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w1".into());
            next.focused_tab_id = Some("t1".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });

    // Now the background check finishes: tabs promote, but focus stays on w1
    // even after follow_removed_front runs.
    cx.run_until_parked();
    cx.update(|_, cx| view.update(cx, |view, cx| view.follow_removed_front(cx)));
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.kept_in_front(),
            None,
            "delayed promotion must not pull focus back after the user navigated"
        );
        assert_eq!(view.browser_key(), Some((tab_scope.clone(), "w1".into())));
        let store = cx.global::<Store>();
        let moved = store.get(core_tab).unwrap();
        assert!(crate::browser::is_kept_id(&moved.workspace_id));
        assert!(!store.has_ending());
    });
}

#[gpui::test]
fn full_workspace_limit_rescues_herdr_2_tabs_without_killing_them(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(cx);
    let tab_scope = view.read_with(cx, |view, _| scope(&view.endpoints[0]));
    let other_scope = crate::browser::Scope::endpoint("ssh:other");
    let core_tab = cx.update(|_, cx| {
        Store::update(cx, |store| {
            for _ in 0..64 {
                store
                    .keep_workspace(&other_scope, "other", "", false)
                    .unwrap();
            }
            store
                .open(tab_scope.clone(), "w2", Some(core_terminal("t_cap")), None)
                .unwrap()
        })
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(3);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w2".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });

    // w2 closes while all 64 kept-workspace slots are full on another host.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let mut next = snapshot(2);
            next.boot_id = "boot-1".into();
            next.focused_workspace_id = Some("w0".into());
            view.live.snapshot = Some(Arc::new(next));
            view.poll_browser(window, cx);
        });
    });

    cx.update(|_, cx| {
        let store = cx.global::<Store>();
        let rescued = store.get(core_tab).unwrap();
        assert_eq!(rescued.workspace_id, "w0");
        assert!(
            !store.has_ending(),
            "full-capacity fallback must never terminate live Herdr 2 terminals"
        );
    });
}
