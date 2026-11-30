-- The right pane: the focused worktree and the agents in it. Open it from
-- Details in the title bar.
local function choice(text, message, to)
	return ui.row { align = "center", msg = message, to = to, padding = "small", ui.text { text, truncate = true } }
end

local function local_pane(tab, focused, data)
	if not focused.local_folder then return ui.text { "No local checkout", tone = "muted" } end
	if not data or data.scope ~= focused.local_folder then return ui.text { "Loading…", tone = "muted" } end
	local rows = {}
	local provider = "provider:sheprd_details"
	if tab == "files" then
		if data.parent then table.insert(rows, choice("↑ Parent folder", { directory = data.parent, scope = data.scope }, provider)) end
		for _, file in data.files or {} do
			table.insert(rows, if file.dir then choice(`▸ {file.name}`, { directory = file.relative, scope = data.scope }, provider)
				else ui.text { file.name, truncate = true })
		end
		if #rows == 0 then table.insert(rows, ui.text { "No files to show", tone = "muted" }) end
	else
		local git = data.git
		if not git then return ui.text { "No checkout found", tone = "muted" } end
		if #data.repos > 1 then
			for _, repo in data.repos do table.insert(rows, choice(repo, { repository = repo, scope = data.scope }, provider)) end
		end
		table.insert(rows, ui.text { git.path, weight = "bold", truncate = true })
		table.insert(rows, ui.text { git.branch or "Unknown branch", tone = "muted" })
		table.insert(rows, ui.text { "Changes", weight = "semibold" })
		for _, change in git.changes or {} do
			table.insert(rows, ui.row { gap = "small", ui.text { change.status }, ui.row { grow = true, ui.text { change.path, truncate = true } },
				if change.counts then ui.text { `+{change.counts[1]} −{change.counts[2]}` } else false })
		end
		if not git.changes or #git.changes == 0 then table.insert(rows, ui.text { if git.changes then "Clean" else "Status unavailable", tone = "muted" }) end
		table.insert(rows, ui.text { "History", weight = "semibold" })
		for _, commit in git.commits or {} do table.insert(rows, ui.text { commit, truncate = true }) end
	end
	return ui.column { grow = true, scroll = true, gap = "small", table.unpack(rows) }
end

return mod {
	init = function(previous)
		return previous or {}
	end,

	update = function(state, msg)
		if type(msg) == "table" and msg.tab then state.tab = msg.tab end
	end,

	view = function(state, app)
		local sheprd = app.sheprd or { workspaces = {}, agents = {} }
		local theme = app.sheprd_theme or {}
		local focused
		for _, workspace in sheprd.workspaces do
			if workspace.focused then
				focused = workspace
			end
		end
		if not focused then
			return ui.column { class = "sheprd-right", grow = true, padding = "normal", ui.text { "No worktree in focus", tone = "muted" } }
		end
		local rows = {}
		for _, agent in sheprd.agents do
			-- Agents come from every listed device; the focused worktree is the
			-- selected device's, and another may use the same workspace id.
			if agent.workspace == focused.id and agent.endpoint == focused.endpoint then
				table.insert(rows, ui.row {
					class = "details-agent",
					align = "center",
					gap = "small",
					msg = { focus_pane = agent.pane, endpoint = agent.endpoint },
					to = "provider:sheprd",
					ui.text { agent.name or "agent", truncate = true },
					ui.spacer(),
					ui.badge { agent.status },
				})
			end
		end
		return ui.column {
			class = "sheprd-right",
			grow = true,
			gap = "normal",
			padding = "normal",
			style = { background = theme.sidebar },
			ui.row { choice("Files", { tab = "files" }), choice("Git", { tab = "git" }), choice("Agents", { tab = "agents" }) },
			ui.text { focused.label, class = "details-title", size = "large", weight = "bold", truncate = true },
			if state.tab == "agents"
				then (if #rows > 0 then ui.column { grow = true, scroll = true, table.unpack(rows) } else ui.text { "No agents here", tone = "muted" })
				else local_pane(state.tab or "git", focused, app.sheprd_details),
		}
	end,
}
