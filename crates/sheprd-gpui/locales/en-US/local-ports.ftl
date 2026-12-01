# The activity bar's Ports section: every TCP port a process of this
# computer's user listens on, with buttons to open, pause, resume, or stop
# that process.

local-ports-title = Ports
local-ports-summary = { $dev } dev · { $total } total
local-ports-search = Filter port, process, workspace…
local-ports-search-clear = Clear search
local-ports-no-match = No listening ports match that filter.
local-ports-refresh = Refresh
# Scope filter tabs over the Ports table.
local-ports-scope-smart = Smart View
local-ports-scope-dev = Dev & Services
local-ports-scope-exposed = Exposed (LAN *)
local-ports-scope-apps = Desktop Apps
local-ports-scope-system = System
# Table column headings and sort orders.
local-ports-sort-port = Port
local-ports-sort-cpu = CPU
local-ports-sort-memory = Memory
local-ports-column-process = Process
local-ports-column-context = Workspace / Path
local-ports-column-uptime = Uptime
local-ports-column-actions = Actions
# Collapsible group headings in Smart View.
local-ports-group-apps = Desktop & Background Apps
local-ports-group-apps-hint = Hidden from badge count
local-ports-collapsed-hint = Collapsed by default
# The heading over listeners the operating system and its services run,
# set apart from the user's own servers.
local-ports-system = System
local-ports-unsupported = Listing and signalling this computer's ports needs macOS or Linux.
local-ports-reading = Reading this computer's ports…
local-ports-empty = Nothing on this computer is listening for connections.
# $error is why the list could not be read, in English.
local-ports-failed = Could not read the ports: { $error }
local-ports-paused = Paused
local-ports-lan = LAN
# $workspace is the name of the Herdr workspace whose terminal started it.
local-ports-workspace = Herdr: { $workspace }
# Fallback category labels when a listener has neither a workspace nor a non-root directory.
local-ports-kind-dev = Local service
local-ports-kind-app = Desktop app
local-ports-kind-system = System daemon
local-ports-uptime-minutes = { $minutes }m
local-ports-uptime-hours = { $hours }h { $minutes }m
local-ports-uptime-days = { $days }d { $hours }h
local-ports-open = Open
local-ports-pause = Pause
local-ports-resume = Resume
local-ports-stop = Stop
local-ports-copy = Copy
local-ports-copy-url = Copy URL
local-ports-copied = Copied to clipboard
# Right-hand inspector pane for a selected listener.
local-ports-inspector-close = Close inspector
local-ports-exposed-detail = Exposed on LAN ({ $address })
local-ports-local-only = Local only
local-ports-details = Process details
local-ports-field-bind = Bind address
local-ports-field-pid = PID
local-ports-field-process = Process
local-ports-field-category = Category
local-ports-field-directory = Directory
local-ports-command = Command line
local-ports-report-stop = { $count ->
    [one] Stopped one process.
   *[other] Stopped { $count } processes.
}
local-ports-report-pause = { $count ->
    [one] Paused one process.
   *[other] Paused { $count } processes.
}
local-ports-report-resume = { $count ->
    [one] Resumed one process.
   *[other] Resumed { $count } processes.
}
local-ports-report-killed = { $count ->
    [one] One ignored the request to quit and was killed.
   *[other] { $count } ignored the request to quit and were killed.
}
local-ports-report-gone = { $count ->
    [one] One had already exited.
   *[other] { $count } had already exited.
}
local-ports-report-failed = { $count ->
    [one] One could not be signalled.
   *[other] { $count } could not be signalled.
}

# The question before stopping or pausing processes from the Ports section,
# or from `sheprd ports stop|pause`.
local-ports-confirm-stop-title = { $count ->
    [one] Stop this process?
   *[other] Stop these { $count } processes?
}
local-ports-confirm-pause-title = { $count ->
    [one] Pause this process?
   *[other] Pause these { $count } processes?
}
local-ports-confirm-stop-note = Each is asked to quit, and killed if it is still running a few seconds later. Unsaved work in it may be lost.
local-ports-confirm-pause-note = Each keeps its port but stops answering until you resume it.
# $process is the process's name, $address where it listens (*:3000).
local-ports-confirm-row = { $process } (pid { $pid }) on { $address }
local-ports-confirm-cancel = Cancel
local-ports-confirm-stop = Stop
local-ports-confirm-pause = Pause
