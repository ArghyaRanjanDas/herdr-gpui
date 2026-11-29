//! Built-in sample automations so users can see what Sheprd automations can do
//! and install any of them into a repository with one click before approving.

/// One built-in sample automation script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub id: &'static str,
    pub name: &'static str,
    pub filename: &'static str,
    pub category: &'static str,
    pub schedule: &'static str,
    pub summary: &'static str,
    pub description: &'static str,
    pub source: &'static str,
}

/// Every built-in sample automation, in display order.
pub const ALL: &[Sample] = &[
    Sample {
        id: "pr-greptile-five",
        name: "PR Greptile 5/5",
        filename: "pr-greptile-five.luau",
        category: "Pull requests",
        schedule: "every 15m",
        summary: "Prompt opened PR agents until Greptile reaches 5/5.",
        description: "Checks every open pull request that has an opened agent tab. When Greptile's review score is below 5/5, sends a prompt to that opened agent asking it to reach 5/5, resolve all conversations, re-trigger Greptile, and iterate until 5/5.",
        source: r#"sheprd.caps { agents_per_run = 4, tokens_per_day = 4_000_000, wall_time = "2h" }

sheprd.every("15m", function()
  pr_agents {
    when = "greptile_below_5",
    prompt = "Make greptile 5/5, resolve all conversations, trigger greptile manually and proceed until it is 5/5",
    limit = 4,
    idle_only = true,
    once_per = "review",
  }
end)
"#,
    },
    Sample {
        id: "pr-fix-ci",
        name: "Fix PR CI failures",
        filename: "pr-fix-ci.luau",
        category: "Pull requests",
        schedule: "every 15m",
        summary: "Prompt opened PR agents whenever CI checks fail.",
        description: "Checks every open pull request that has an opened agent tab. Whenever a CI check fails on the current commit, sends the failing check names to that opened agent so it can inspect the logs, fix the failure, and push.",
        source: r#"sheprd.caps { agents_per_run = 4, tokens_per_day = 4_000_000, wall_time = "2h" }

sheprd.every("15m", function()
  pr_agents {
    when = "ci_failed",
    prompt = "CI failed on PR #{pr_number} ({pr_url}). Failing checks: {failed_checks}. Inspect the failure logs, fix the root cause, verify tests pass, and push your fix.",
    limit = 4,
    idle_only = true,
    once_per = "commit",
  }
end)
"#,
    },
    Sample {
        id: "triage-issues",
        name: "Triage issues to PRs",
        filename: "triage-issues.luau",
        category: "Issues",
        schedule: "weekdays at 09:00",
        summary: "Rank open issues by importance and launch agent chats to plan, fix, and open PRs.",
        description: "Pulls open repository issues, ranks them by importance (priority labels, reactions, and activity), skips issues already worked on, creates a new workspace and worktree with a native agent chat for each top issue, asks it to plan a fix, and then proceeds to implement, commit, push, and open a PR.",
        source: r#"sheprd.caps { agents_per_run = 3, tokens_per_day = 6_000_000, wall_time = "4h" }

sheprd.at("09:00", { days = "weekdays" }, function()
  issue_agents {
    harness = "claude",
    mode = "chat",
    sort = "importance",
    limit = 3,
    once_per = "issue",
    prompts = {
      "Look at issue #{issue_number}: {issue_title}\nURL: {issue_url}\nLabels: {issue_labels}\n\n{issue_body}\n\nInvestigate the codebase and write a concrete plan for fixing this issue.",
      "Proceed with your plan to fix issue #{issue_number}. Implement the fix, add regression tests, verify they pass, commit and push your branch, and create a pull request referencing Closes #{issue_number}.",
    },
  }
end)
"#,
    },
    Sample {
        id: "nightly-ci",
        name: "Nightly main CI fixer",
        filename: "nightly-ci.luau",
        category: "Validation",
        schedule: "mon-fri at 03:00",
        summary: "Pull main overnight, run validation, and open an agent chat if it fails.",
        description: "Fast-forwards main on weekday nights, runs the repository's validation command, and starts an agent chat in a fresh worktree with the failure tail whenever validation fails.",
        source: r#"sheprd.caps { agents_per_run = 1, tokens_per_day = 2_000_000, wall_time = "3h" }

sheprd.at("03:00", { days = "mon-fri" }, function(fire)
  pull("main")
  local v = sh("just ci", { check = false, timeout = "45m" })
  if not v.ok then
    agent {
      harness = "claude",
      mode = "chat",
      worktree = "fix-ci-" .. fire.date,
      prompt = "Nightly validation failed on main:\n" .. v.log_tail .. "\nFind the root cause, fix it, and verify `just ci` passes.",
    }
  end
end)
"#,
    },
];

/// Looks up a built-in sample by its identifier.
pub fn find(id: &str) -> Option<&'static Sample> {
    ALL.iter().find(|sample| sample.id == id)
}
