# Activity bar > Memory: view, create, edit, pin, and forget repository agent
# memories shared across worktrees, terminals, and chats.

memory-title = Memory
memory-refresh = Refresh
memory-reading = Reading memory…
memory-empty-repos = Open a local Git workspace to view and edit its repository memory.
memory-empty-entries = No memory entries match this view.
memory-empty-select = Select an entry or press + to add one.
memory-search = Filter entries…
memory-new-button = New
memory-back = Back

# Left rail navigation
memory-rail-views = Views
memory-rail-pinned = All pinned
memory-rail-handoffs = Branch handoffs
memory-rail-repositories = Repositories
memory-rail-repo-wide = Repo-wide
memory-rail-focused = focused

# Kind filters & labels
memory-kind-all = All
memory-kind-fact = Fact
memory-kind-gotcha = Gotcha
memory-kind-command = Command
memory-kind-decision = Decision
memory-kind-preference = Preference
memory-kind-handoff = Handoff

# Entry metadata & badges
memory-entry-id = #{ $id }
memory-entry-details-badge = +details
memory-entry-uses = { $count ->
    [one] 1 use
   *[other] { $count } uses
}
memory-entry-used = used { $ago }
memory-entry-updated = updated { $ago }
memory-entry-created = created { $ago }
memory-repo-stats = { $total } / { $max } · { $pinned } / { $maxPinned } pinned

# Editor pane
memory-tab-entry = Entry #{ $id }
memory-tab-new = New entry
memory-tab-index = Agent index
memory-field-repository = Repository
memory-field-kind = Kind
memory-field-scope = Scope
memory-scope-repo = Whole repository
memory-scope-branch = Branch only
memory-field-branch = Branch
memory-field-branch-placeholder = e.g. feat/memory-ui
memory-field-name = Name (optional)
memory-field-name-placeholder = lowercase slug, e.g. test-commands
memory-field-text = Summary text
memory-field-text-placeholder = One or two sentences shown in listings and recall…
memory-field-details = Details (optional)
memory-field-details-placeholder = Longer rationale, commands, or caveats…
memory-field-pinned = Pin entry (shown first to every agent, never evicted)
memory-bytes-counter = { $used } / { $max } B
memory-kb-counter = { $used } / { $max } KB
memory-save = Save
memory-create = Create
memory-revert = Revert
memory-cancel = Cancel
memory-forget = Forget #{ $id }
memory-pin = Pin
memory-unpin = Unpin

# Agent index preview
memory-index-heading = Exact `sheprd memory index` lines for { $repo } on { $branch } (pinned, branch handoffs, then recent):
memory-index-heading-detached = Exact `sheprd memory index` lines for { $repo } (detached HEAD; pinned, then recent):
memory-index-empty = No entries would be shown in this repository's agent index yet.
memory-index-budget = Showing { $shown } of { $total } · { $chars } / { $budget } chars

# Prune merged branch handoffs & undo toast
memory-prune-banner = { $count ->
    [one] 1 branch handoff belongs to a deleted or merged branch.
   *[other] { $count } branch handoffs belong to deleted or merged branches.
}
memory-prune-action = Prune merged handoffs
memory-undo-forgot-one = Forgot #{ $id }
memory-undo-forgot-many = { $count ->
    [one] Forgot 1 merged branch handoff
   *[other] Forgot { $count } merged branch handoffs
}
memory-undo = Undo

# Errors
memory-error-save = Could not save memory: { $error }
memory-error-delete = Could not delete memory: { $error }
memory-error-read = Could not read memory: { $error }
memory-error-branch-empty = Enter a branch name or switch scope to Whole repository.
