use super::*;
use serde_json::json;

#[test]
fn parses_github_remote_urls() {
    assert_eq!(
        parse_github_slug("https://github.com/org/sheprd.git"),
        Some(("org".into(), "sheprd".into()))
    );
    assert_eq!(
        parse_github_slug("git@github.com:org/sheprd.git"),
        Some(("org".into(), "sheprd".into()))
    );
    assert_eq!(
        parse_github_slug("ssh://git@github.com/org/sheprd"),
        Some(("org".into(), "sheprd".into()))
    );
    assert_eq!(parse_github_slug("https://gitlab.com/org/sheprd.git"), None);
}

#[test]
fn parses_greptile_scores_and_rejects_impersonators() {
    assert_eq!(
        parse_greptile_score("<h3>Confidence Score: 4/5</h3>\nSome notes."),
        Some(4)
    );
    assert_eq!(
        parse_greptile_score("Greptile review: 5/5 - looks great!"),
        Some(5)
    );
    assert_eq!(parse_greptile_score("Not a score: 14/5 or 3/50"), None);

    let payload = json!({
        "data": {
            "repository": {
                "pullRequests": {
                    "pageInfo": { "hasNextPage": true, "endCursor": "cursor-2" },
                    "nodes": [
                        {
                            "number": 10,
                            "title": "Needs work",
                            "url": "https://github.com/org/app/pull/10",
                            "headRefName": "feat/a",
                            "headRefOid": "abc123",
                            "isCrossRepository": false,
                            "headRepositoryOwner": { "login": "org" },
                            "baseRepository": { "owner": { "login": "org" } },
                            "reviewDecision": "REVIEW_REQUIRED",
                            "mergeStateStatus": "CLEAN",
                            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": [
                                { "__typename": "CheckRun", "name": "ci / test", "status": "COMPLETED", "conclusion": "FAILURE" }
                            ] } } } }] },
                            "comments": { "nodes": [
                                { "id": "c1", "updatedAt": "2026-10-01T10:00:00Z", "body": "Confidence Score: 3/5", "author": { "__typename": "Bot", "login": "greptile-apps" } },
                                // Regular users cannot spoof Greptile to suppress a real 3/5 review.
                                { "id": "c_spoof_1", "updatedAt": "2026-10-01T12:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "User", "login": "greptile-fan" } },
                                { "id": "c_spoof_2", "updatedAt": "2026-10-01T13:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "User", "login": "greptile-apps" } },
                                { "id": "c_spoof_3", "updatedAt": "2026-10-01T14:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "Bot", "login": "greptile-helper" } }
                            ] },
                            "reviews": { "nodes": [] }
                        },
                        {
                            "number": 11,
                            "title": "Already 5/5",
                            "url": "https://github.com/org/app/pull/11",
                            "headRefName": "feat/b",
                            "headRefOid": "def456",
                            "reviewDecision": "APPROVED",
                            "mergeStateStatus": "CLEAN",
                            "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": [] } } } }] },
                            "comments": { "nodes": [
                                { "id": "c2", "updatedAt": "2026-10-01T10:00:00Z", "body": "Confidence Score: 3/5", "author": { "__typename": "Bot", "login": "greptile-apps" } },
                                { "id": "c3", "updatedAt": "2026-10-01T11:00:00Z", "body": "Confidence Score: 5/5", "author": { "__typename": "Bot", "login": "greptile-apps" } }
                            ] },
                            "reviews": { "nodes": [] }
                        }
                    ]
                }
            }
        }
    });
    let (prs, cursor) = parse_open_prs_page(&payload);
    assert_eq!(cursor.as_deref(), Some("cursor-2"));
    assert_eq!(prs.len(), 2);
    assert_eq!(prs[0].greptile.as_ref().map(|g| g.score), Some(3));
    assert!(matches_pr_condition(&prs[0], PrCondition::GreptileBelow5).is_some());
    assert!(matches_pr_condition(&prs[0], PrCondition::CiFailed).is_some());
    assert_eq!(prs[0].failed_checks, vec!["ci / test"]);
    assert!(prs[0].is_same_repository());
    // Missing repository fields fail closed as a fork.
    assert!(prs[1].cross_repository);
    assert!(!prs[1].is_same_repository());

    assert_eq!(prs[1].greptile.as_ref().map(|g| g.score), Some(5));
    assert!(matches_pr_condition(&prs[1], PrCondition::GreptileBelow5).is_none());
    assert!(matches_pr_condition(&prs[1], PrCondition::CiFailed).is_none());
}

#[test]
fn ranks_issues_by_importance_and_filters_labels() {
    let mut issues = vec![
        Issue {
            number: 1,
            title: "Minor typo".into(),
            body: String::new(),
            url: "u1".into(),
            labels: vec!["low".into()],
            comments: 1,
            reactions: 0,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-03T00:00:00Z".into(),
        },
        Issue {
            number: 2,
            title: "Production crash".into(),
            body: String::new(),
            url: "u2".into(),
            labels: vec!["P0".into(), "bug".into()],
            comments: 2,
            reactions: 5,
            created_at: "2026-01-02T00:00:00Z".into(),
            updated_at: "2026-01-02T00:00:00Z".into(),
        },
        Issue {
            number: 3,
            title: "Ignored backlog".into(),
            body: String::new(),
            url: "u3".into(),
            labels: vec!["P0".into(), "wontfix".into()],
            comments: 0,
            reactions: 0,
            created_at: "2026-01-04T00:00:00Z".into(),
            updated_at: "2026-01-04T00:00:00Z".into(),
        },
    ];
    filter_and_sort_issues(&mut issues, &[], &["wontfix".into()], IssueSort::Importance);
    let numbers: Vec<u64> = issues.iter().map(|i| i.number).collect();
    assert_eq!(numbers, vec![2, 1]);
    assert_eq!(issue_branch_name(&issues[0]), "agent/gh-2-production-crash");
    assert_eq!(
        issue_number_from_branch("agent/gh-2-production-crash"),
        Some(2)
    );
}
