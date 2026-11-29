use super::{OriginKind, OriginTarget, SpaceOrigin, WorktreeOriginCache, cache::MAX_ENTRIES};
use crate::{
    orchestrator::{Item, ItemKey, Provider, SourceKey},
    repo_items::{Kind, SavedContext},
};

fn saved(number: u64) -> SavedContext {
    SavedContext {
        kind: Kind::Issue,
        forge: "github".into(),
        repository: "penso/app".into(),
        number,
        title: format!("Issue {number}"),
        url: format!("https://github.com/penso/app/issues/{number}"),
    }
}

#[test]
fn cache_evicts_old_misses_and_never_stalls_discovery() {
    let mut cache = WorktreeOriginCache::default();
    for i in 0..(MAX_ENTRIES + 32) {
        let path = format!("/tmp/old-{i}");
        let pending = cache.take_unprobed("local", std::slice::from_ref(&path));
        assert_eq!(pending, vec![("local".to_owned(), path.clone())]);
        cache.finish_probe("local".into(), path, None);
    }

    // Even after exceeding capacity, a new active checkout is still scheduled
    // and discovered.
    let fresh = "/tmp/fresh-checkout".to_owned();
    let pending = cache.take_unprobed("local", std::slice::from_ref(&fresh));
    assert_eq!(pending, vec![("local".to_owned(), fresh.clone())]);
    cache.finish_probe("local".into(), fresh.clone(), Some(saved(42)));
    assert_eq!(cache.get("local", &fresh).map(|c| c.number), Some(42));
}

#[test]
fn late_none_probe_does_not_overwrite_seeded_origin() {
    let mut cache = WorktreeOriginCache::default();
    let path = "/tmp/new-worktree".to_owned();
    let pending = cache.take_unprobed("local", std::slice::from_ref(&path));
    assert_eq!(pending.len(), 1);

    // Note writer seeds the origin while the background probe is in flight.
    cache.insert("local".into(), path.clone(), Some(saved(99)));
    // Background probe finishes with None (read before context.json landed).
    cache.finish_probe("local".into(), path.clone(), None);

    assert_eq!(cache.get("local", &path).map(|c| c.number), Some(99));
}

#[test]
fn local_cache_pressure_evicts_local_misses_before_remote_origins() {
    let mut cache = WorktreeOriginCache::default();
    let remote_path = "/remote/worktree".to_owned();
    cache.insert("ssh-devbox".into(), remote_path.clone(), Some(saved(500)));

    // Fill every remaining slot with active local misses.
    let mut active_local: Vec<String> = (0..(MAX_ENTRIES - 1))
        .map(|i| format!("/local/ws-{i}"))
        .collect();
    for path in &active_local {
        cache.finish_probe("local".into(), path.clone(), None);
    }

    // Adding one more active local checkout exceeds capacity; eviction must
    // drop a recoverable local miss rather than the seeded remote origin.
    let extra = "/local/ws-extra".to_owned();
    active_local.push(extra.clone());
    let pending = cache.take_unprobed("local", &active_local);
    assert_eq!(pending, vec![("local".to_owned(), extra)]);
    assert_eq!(
        cache.get("ssh-devbox", &remote_path).map(|c| c.number),
        Some(500)
    );
}

#[test]
fn unlisted_pull_request_stand_in_preserves_pr_kind_and_derives_web_url() {
    let gh_pr = Item::stand_in(ItemKey {
        source: SourceKey {
            provider: Provider::Github,
            host: "github.com".into(),
            repository: "sheprd-labs/sheprd".into(),
        },
        native_id: "pr/1738".into(),
    });
    let origin = SpaceOrigin::from_orchestrator_item(&gh_pr);
    assert_eq!(origin.kind, OriginKind::PullRequest);
    assert_eq!(origin.identifier, "#1738");
    assert_eq!(origin.title, None);
    assert_eq!(
        origin.target,
        OriginTarget::ExternalItem {
            url: "https://github.com/sheprd-labs/sheprd/pull/1738".into(),
        }
    );

    let gl_mr = Item::stand_in(ItemKey {
        source: SourceKey {
            provider: Provider::Gitlab,
            host: "gitlab.com".into(),
            repository: "group/project".into(),
        },
        native_id: "pr/77".into(),
    });
    let origin = SpaceOrigin::from_orchestrator_item(&gl_mr);
    assert_eq!(origin.kind, OriginKind::PullRequest);
    assert_eq!(origin.identifier, "!77");
    assert_eq!(
        origin.target,
        OriginTarget::ExternalItem {
            url: "https://gitlab.com/group/project/-/merge_requests/77".into(),
        }
    );

    // Beads tasks have no web URL, so unlisted stand-ins still target Orchestrator.
    let bead = Item::stand_in(ItemKey {
        source: SourceKey {
            provider: Provider::Beads,
            host: "local".into(),
            repository: "/repo".into(),
        },
        native_id: "bd-42".into(),
    });
    let origin = SpaceOrigin::from_orchestrator_item(&bead);
    assert_eq!(origin.kind, OriginKind::Task);
    assert!(matches!(
        origin.target,
        OriginTarget::OrchestratorItem { .. }
    ));
}
