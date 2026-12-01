# The sidebar beside the terminals: its headings, rows, footer, and the
# compact rail. Names of workspaces, branches, agents, and devices are the
# user's and the daemon's, never messages.

# Headings over the lists. Lowercase in English; a layout with title case
# capitalizes the first letter.
sidebar-header-spaces = spaces
sidebar-header-devices = devices
sidebar-header-agents = agents
# What a screen reader calls each list.
sidebar-label = Sidebar
sidebar-workspaces-label = Workspaces
sidebar-devices-label = Devices
sidebar-agents-label = Agents
# After a paused device's name: it is listed, but not connected.
sidebar-host-paused = paused
# The heading's button that folds every host, or unfolds them all when
# they all are; its tooltip and its name for screen readers.
sidebar-collapse-all-hosts = Collapse all hosts
sidebar-expand-all-hosts = Expand all hosts
# Shown in place of the agents list when it is empty.
sidebar-no-agents = no agents
sidebar-no-matching-agents = no matching agents

# The footer's buttons, lowercase like the headings, and their names for
# screen readers and tooltips.
sidebar-new = new
sidebar-new-workspace = New workspace
sidebar-menu = menu
sidebar-menu-label = Menu

# The agents header's sort, which a click toggles: by workspace, or the
# agents that want attention first.
sidebar-sort-grouped = grouped
sidebar-sort-priority = priority
# A screen reader's name for the sort button; $sort is one of the above.
sidebar-agents-sort = Sort agents: { $sort }
# A plugin's agents view, which names itself; $view is the plugin's name.
sidebar-agents-view = Agents: { $view }

# An agent's or workspace's status, as its row's state text shows it.
# Lowercase in English, matching what the terminal client prints.
sidebar-status-working = working
sidebar-status-blocked = blocked
sidebar-status-done = done
sidebar-status-idle = idle
sidebar-status-unknown = unknown

# A row's name for screen readers is its parts joined by this separator.
sidebar-spoken-separator = {", "}
sidebar-spoken-linked-worktree = linked worktree
# What a screen reader adds for a workspace on a main checkout another one
# shares, and while agents work in both at once.
sidebar-spoken-shared-checkout = shares a main checkout
sidebar-spoken-shared-checkout-contended = shares a main checkout with a working agent
sidebar-spoken-connected = connected
sidebar-spoken-disconnected = disconnected
# How many of a device's agents work; $count reads like "2/5".
sidebar-spoken-working = { $count } working

# The compact rail's tooltips. Each wraps the one before it: an agent or
# workspace $name, then where it is, its status, and the device it runs on.
sidebar-rail-in = { $name } in { $place }
sidebar-rail-status = { $text } ({ $status })
sidebar-rail-host = { $host }: { $text }
# A device's letter whose rows are folded away; $host is its name.
sidebar-rail-collapsed = { $host } (collapsed)

# The tooltip on the mark before a device's name: where it runs and how it
# is reached. $provider is a cloud provider's name. $noun is a key naming
# what the provider calls its machines; translate each variant, not the keys.
sidebar-origin-local = This machine
sidebar-origin-ssh = SSH host
sidebar-origin-tailscale = Tailscale host over SSH
sidebar-origin-wsl = WSL distribution
sidebar-origin-cloud = { $provider } { $noun ->
        [VM] VM
        [container] container
        [sandbox] sandbox
        [sprite] sprite
        [workspace] workspace
       *[machine] machine
    }
sidebar-origin-cloud-ssh = { $provider } { $noun ->
        [VM] VM
        [container] container
        [sandbox] sandbox
        [sprite] sprite
        [workspace] workspace
       *[machine] machine
    } over SSH

# $error is why the daemon refused to reorder the workspaces.
sidebar-workspace-move-not-sent = Workspace move not sent: { $error }

# The badge on a repository's own checkout, the first card of its group in
# the Orca layout.
sidebar-primary = primary
sidebar-spoken-muted = notifications muted
# A row's badge, in place of a pull request number: its branch has commits and
# no pull request yet. Keep it about as short as "#123".
sidebar-pull-request-unopened = +PR
# A stacked pull request's number and its layer: $position of $size, from the bottom.
sidebar-pull-request-stacked = { $number } { $position }/{ $size }

# The agents header's coordinator group filter, which a click steps through;
# a group's own name stands in for this label once one is picked.
sidebar-group-all = all groups
# A screen reader's name for that button; $group is the label it shows.
sidebar-agents-group = Agent group: { $group }
# A screen reader's name for a coordinator's row; $row is its usual name.
sidebar-coordinator-row = Coordinator: { $row }
# The clickable line beneath a space row showing the issue, pull request, or
# task it was created from; $identifier is its number or ID (such as "#377")
# and $title is its title.
sidebar-origin-created-from = Created from { $identifier }: { $title }
sidebar-origin-created-from-id = Created from { $identifier }

# The pill on a workspace row whose folder is a repository's main checkout
# that an earlier workspace already works in: not a linked worktree of its
# own. Keep it one short word.
sidebar-shared-checkout = checkout
# The same pill while agents work in this workspace and in another one on the
# same checkout at once, so their changes can overwrite each other's.
sidebar-shared-checkout-contended = shared
# Hovering the pill; $workspace is the other workspace's name.
sidebar-shared-checkout-hint = Not a linked worktree: this works in the same folder as { $workspace }, so both see the same files and branch. Right-click it for a worktree of its own.
sidebar-shared-checkout-contended-hint = Agents work here and in { $workspace } at once, in the same folder: their changes can overwrite each other's. Right-click it for a worktree of its own.
