use super::*;

#[test]
fn every_built_in_sample_loads_and_plans() {
    assert!(!crate::samples::ALL.is_empty());
    let mut ids = Vec::new();
    for sample in crate::samples::ALL {
        assert!(!sample.id.is_empty());
        assert!(sample.filename.ends_with(".luau"), "{}", sample.filename);
        assert_eq!(crate::samples::find(sample.id), Some(sample));
        assert!(
            !sample.source.to_ascii_lowercase().contains("herdr"),
            "sample {} source should use sheprd.*, not herdr: {}",
            sample.id,
            sample.source
        );
        assert!(
            !sample.description.to_ascii_lowercase().contains("herdr"),
            "sample {} description should not mention herdr: {}",
            sample.id,
            sample.description
        );
        assert!(
            sample.source.contains("sheprd.caps"),
            "sample {} should declare sheprd.caps",
            sample.id
        );
        ids.push(sample.id);
        let source = Source::new(sample.id, sample.source);
        let plan = Plan::build(&source, Limits::default())
            .unwrap_or_else(|error| panic!("sample {} failed to plan: {error}", sample.id));
        assert!(
            !plan.triggers.is_empty(),
            "sample {} has no triggers",
            sample.id
        );
        let rendered = plan.to_string();
        assert!(rendered.contains("caps:"), "{rendered}");
    }
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), crate::samples::ALL.len());
}

#[test]
fn new_agent_pr_and_issue_steps_parse_and_render_in_plans() {
    let source = Source::new(
        "showcase",
        r#"
sheprd.caps { agents_per_run = 4, tokens_per_day = 4_000_000, wall_time = "3h" }

sheprd.every("15m", { name = "greptile" }, function()
  pr_agents {
    when = "greptile_below_5",
    prompt = "Make greptile 5/5, resolve all conversations, trigger greptile manually and proceed until it is 5/5",
    limit = 4,
    idle_only = true,
    once_per = "review",
  }
end)

sheprd.manual({ name = "issues" }, function()
  issue_agents {
    harness = "claude",
    mode = "chat",
    sort = "importance",
    labels = { "bug", "priority:high" },
    exclude_labels = { "wontfix" },
    limit = 2,
    prompts = {
      "Plan a fix for #{issue_number}",
      "Implement, test, commit, push, and open a PR",
    },
  }
end)

sheprd.manual({ name = "follow-up" }, function()
  local a = agent { harness = "claude", mode = "chat", prompt = "Start", wait = true }
  prompt_agent { target = a.run_id, prompt = "Continue", idle_only = true, wait = true }
end)
"#,
    );
    let plan = Plan::build(&source, Limits::default()).unwrap();
    let text = plan.to_string();
    assert!(
        text.contains("pr_agents when Greptile below 5/5, up to 4 idle agents, once per review"),
        "{text}"
    );
    assert!(
        text.contains("issue_agents claude (chat) up to 2, sorted by importance, once per issue"),
        "{text}"
    );
    assert!(text.contains("follow-up prompt:"), "{text}");
    assert!(text.contains("prompt_agent {run_id:1}"), "{text}");
}

#[test]
fn new_steps_refuse_invalid_options() {
    let bad = [
        r#"pr_agents { when = "bogus", prompt = "hi" }"#,
        r#"pr_agents { when = "ci_failed", prompt = "hi", limit = 0 }"#,
        r#"pr_agents { when = "ci_failed", prompt = "hi", once_per = "issue" }"#,
        r#"issue_agents { harness = "claude", prompt = "hi", sort = "random" }"#,
        r#"issue_agents { harness = "claude", prompt = "a", prompts = { "b" } }"#,
        r#"issue_agents { harness = "claude", mode = "gui", prompt = "hi" }"#,
        r#"agent { harness = "claude", prompts = {} }"#,
        r#"prompt_agent { prompt = "missing target" }"#,
    ];
    for handler in bad {
        let script = load(&format!("sheprd.manual(function()\n{handler}\nend)")).unwrap();
        let err = script.run::<Infallible>(0, |_| Verdict::Succeeded);
        assert!(err.is_err(), "expected refusal for: {handler}");
    }
}
