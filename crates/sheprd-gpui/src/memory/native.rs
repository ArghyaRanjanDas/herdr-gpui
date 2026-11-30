//! Native captures with synthetic repository memories; never reads a person's
//! real memory databases.
use super::model::{EditorTab, RepoMemory};
use crate::{SheprdWindow, sidebar::ActivityPanel};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyWindowHandle, AsyncApp, WindowHandle, px, size};
use sheprd_memory::{Entry, Kind};
use std::{collections::HashSet, path::PathBuf, time::Duration};

pub(crate) fn start(handle: WindowHandle<SheprdWindow>, cx: &mut gpui::App) {
    cx.spawn(async move |cx| match run(handle, cx).await {
        Ok(()) => {
            eprintln!("MEMORY native PASS");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("MEMORY native FAIL: {error:#}");
            std::process::exit(1);
        }
    })
    .detach();
}

async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    let fixture = sample_repos();
    // i18n: data
    for (theme, label) in [("Catppuccin Mocha", "dark"), ("Catppuccin Latte", "light")] {
        let repos = fixture.clone();
        handle.update(cx, |view, window, cx| -> Result<()> {
            view.config.theme = theme.into();
            view.theme = view.config.theme(label == "light")?;
            view.config.sidebar_style.activity_bar = true;
            view.show_activity_panel(ActivityPanel::Memory, window, cx);
            view.install_memory_fixture(repos, cx);
            window.resize(size(px(1280.), px(800.)));
            cx.notify();
            Ok(())
        })??;
        capture(handle, label, cx).await?;
    }

    // Agent index preview tab (dark).
    handle.update(cx, |view, window, cx| -> Result<()> {
        view.config.theme = "Catppuccin Mocha".into(); // i18n: data
        view.theme = view.config.theme(false)?;
        view.ensure_memory_page(cx);
        if let Some(page) = &mut view.memory.page {
            page.tab = EditorTab::Index;
        }
        window.resize(size(px(1280.), px(800.)));
        cx.notify();
        Ok(())
    })??;
    capture(handle, "index", cx).await?;

    // Deferred delete Undo toast (dark, Entry tab).
    let undo_repo = fixture[0].common_dir.clone();
    let undo_entry = fixture[0].entries[3].clone();
    handle.update(cx, |view, window, cx| -> Result<()> {
        if let Some(page) = &mut view.memory.page {
            page.tab = EditorTab::Entry;
        }
        view.stage_memory_delete(undo_repo.clone(), vec![undo_entry.clone()], false, cx);
        window.resize(size(px(1280.), px(800.)));
        cx.notify();
        Ok(())
    })??;
    capture(handle, "undo", cx).await?;

    // Narrow layout at Sheprd's minimum main window width (640px).
    handle.update(cx, |view, window, cx| -> Result<()> {
        view.undo_memory_delete(cx);
        window.resize(size(px(640.), px(740.)));
        cx.notify();
        Ok(())
    })??;
    capture(handle, "narrow", cx).await?;

    // Drop any pending delete cleanly so Drop never touches synthetic paths.
    handle.update(cx, |view, _, _| {
        view.memory.pending_delete = None;
    })?;
    Ok(())
}

async fn capture(handle: WindowHandle<SheprdWindow>, label: &str, cx: &mut AsyncApp) -> Result<()> {
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    AnyWindowHandle::from(handle).update(cx, |root, window, cx| -> Result<()> {
        let view = root
            .downcast::<SheprdWindow>()
            .map_err(|_| anyhow::anyhow!("unexpected root"))?;
        ensure!(view.read(cx).activity_section() == Some(ActivityPanel::Memory));
        window.draw(cx).clear(cx);
        window.refresh();
        Ok(())
    })??;
    cx.background_executor()
        .timer(Duration::from_millis(250))
        .await;
    #[cfg(feature = "mockup")]
    if let Some(path) = std::env::var_os("HERDR_TEST_MEMORY_CAPTURE") {
        let path = PathBuf::from(path).with_extension(format!("{label}.png"));
        ensure!(path.is_absolute(), "capture destination must be absolute");
        let image =
            AnyWindowHandle::from(handle).update(cx, |_, window, _| window.render_to_image())??;
        cx.background_executor()
            .spawn(async move {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                image
                    .save(&path)
                    .with_context(|| format!("save native Memory capture {}", path.display()))
            })
            .await?;
    }
    #[cfg(not(feature = "mockup"))]
    let _ = label;
    Ok(())
}

fn sample_repos() -> Vec<RepoMemory> {
    let now = super::io::now_unix();
    let entry = |id: i64,
                 kind: Kind,
                 branch: Option<&str>,
                 name: Option<&str>,
                 text: &str,
                 details: Option<&str>,
                 pinned: bool,
                 uses: i64,
                 ago_secs: i64| Entry {
        id,
        branch: branch.map(str::to_owned),
        name: name.map(str::to_owned),
        kind,
        text: text.to_owned(),
        details: details.map(str::to_owned),
        pinned,
        uses,
        created: now - ago_secs * 3,
        used: now - ago_secs,
        updated: now - ago_secs * 2,
    };

    let primary_entries = vec![
        entry(
            14,
            Kind::Gotcha,
            None,
            Some("test-core-path"),
            "just test-core needs an absolute path to herdr-core; relative paths fail inside worktrees.", // i18n: data
            Some(
                "Worktrees live under ~/.herdr/worktrees/<repo>/<name>, so ../herdr-core resolves outside the checkout.\nPass an explicit absolute path to the compiled herdr-core binary.", // i18n: data
            ),
            true,
            19,
            840,
        ),
        entry(
            19,
            Kind::Preference,
            None,
            Some("file-size-limit"),
            "Keep every Rust, Python, shell, and Swift file under 1,000 lines; split by responsibility in the same change.", // i18n: data
            Some("Enforced by just check-file-size in CI with no allowlist."), // i18n: data
            true,
            31,
            7_200,
        ),
        entry(
            23,
            Kind::Command,
            None,
            Some("quick-check"),
            "Run cargo test -p sheprd-memory (~1.6s) before running broader workspace checks.", // i18n: data
            None,
            false,
            11,
            2_700,
        ),
        entry(
            27,
            Kind::Decision,
            None,
            Some("separate-memory-db"),
            "Memory uses its own memory.sqlite3 beside state.sqlite3 so schema bumps never leave older builds read-only.", // i18n: data
            Some("Both databases share the repository UUID v5 directory keyed by git_common_dir."), // i18n: data
            false,
            6,
            86_400,
        ),
        entry(
            31,
            Kind::Handoff,
            Some("feat/memory-ui"),
            Some("ui-handoff"),
            "Three-column Memory browser and Memory::update(id) wired; next step is native screenshot QA.", // i18n: data
            Some("Remaining:\n- Verify dark, light, index preview, undo toast, and narrow layouts"), // i18n: data
            false,
            3,
            1_200,
        ),
        entry(
            29,
            Kind::Handoff,
            Some("fix/pty-resize"),
            None,
            "Merged PR #482 — verified zero flicker on split drag. Safe to prune this branch handoff.", // i18n: data
            None,
            false,
            1,
            432_000,
        ),
    ];

    let billing_entries = vec![
        entry(
            4,
            Kind::Gotcha,
            None,
            Some("stripe-fixtures"),
            "Webhook signature tests read the system clock directly; freeze time with TEST_NOW=1730000000.", // i18n: data
            Some("Without TEST_NOW, Stripe's 300s timestamp tolerance rejects canned payloads."), // i18n: data
            true,
            14,
            10_800,
        ),
        entry(
            8,
            Kind::Fact,
            Some("fix/idempotency"),
            Some("ledger-lock"),
            "Postgres advisory locks on (tenant_id, invoice_id) serialize retries without holding open row locks.", // i18n: data
            None,
            false,
            4,
            3_600,
        ),
    ];

    let docs_entries = vec![entry(
        2,
        Kind::Command,
        None,
        Some("preview-port"),
        "Use pnpm dev --port 4321 so docs previews do not collide with local relay dashboards on port 3000.", // i18n: data
        None,
        false,
        5,
        172_800,
    )];

    vec![
        RepoMemory {
            common_dir: PathBuf::from("/demo/sheprd/.git"),
            db_path: PathBuf::from("/demo/sheprd/memory.sqlite3"),
            label: "sheprd".into(),
            active_branch: Some("feat/memory-ui".into()),
            focused: true,
            local_branches: HashSet::from(["main".into(), "feat/memory-ui".into()]),
            total: primary_entries.len(),
            pinned: primary_entries.iter().filter(|e| e.pinned).count(),
            entries: primary_entries,
            error: None,
        },
        RepoMemory {
            common_dir: PathBuf::from("/demo/billing-api/.git"),
            db_path: PathBuf::from("/demo/billing-api/memory.sqlite3"),
            label: "billing-api".into(),
            active_branch: Some("fix/idempotency".into()),
            focused: false,
            local_branches: HashSet::from(["main".into(), "fix/idempotency".into()]),
            total: billing_entries.len(),
            pinned: billing_entries.iter().filter(|e| e.pinned).count(),
            entries: billing_entries,
            error: None,
        },
        RepoMemory {
            common_dir: PathBuf::from("/demo/docs-site/.git"),
            db_path: PathBuf::from("/demo/docs-site/memory.sqlite3"),
            label: "docs-site".into(),
            active_branch: Some("main".into()),
            focused: false,
            local_branches: HashSet::from(["main".into()]),
            total: docs_entries.len(),
            pinned: docs_entries.iter().filter(|e| e.pinned).count(),
            entries: docs_entries,
            error: None,
        },
    ]
}
