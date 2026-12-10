# Rich chat

Sheprd renders Markdown, equations, code and native interactive cards in ACP
chats. It can also show existing Codex and Claude CLI conversations above their
original terminal input, without restarting, resuming or replacing the agent.

## Enable and configure

**ACP chats** are on by default; Settings > General turns them off. Configure
them in the [GUI configuration](../crates/sheprd-gpui/README.md#configuration):

```toml
[chat]
layout = "bubbles"
render_existing = true
```

`[chat] auto_accept = true` opts into auto-accepting permission requests once per session when writable chats attach in this window (default off); later manual toggles win, and read-only observers are skipped.

`render_existing` opts into discovery of running Codex and Claude sessions.
It is disabled by default. The chat header cycles
through **Timeline**, **Bubbles**, **Terminal**, **Document**, **Cards**,
**iMessage**, **iA**, and **OpenCode**. **iA** sets the chat like iA Writer: one
column at about 70 characters a line, your prompts and the agent's steps as quiet
notes hung from a gutter mark, the agent's prose in full ink, and earlier turns
muted until you point at them. **OpenCode** uses the terminal's font, draws
prompts and open tool calls as tinted blocks behind a bar, folds finished calls
to one line, and adds a status row under the composer.

Once your prompt scrolls away, every layout pins it over the top of the
conversation, drawn in that layout's style and cut to two lines. Reading back
through earlier turns pins the prompt of the turn you are in. Click it to go to
the prompt.

Pick one from **View > Agent Layout**, or select a layout directly with:

```sh
sheprd config set chat.layout bubbles
```

In **Settings > Chat**, turn on **Full-width chat** to use the available
conversation area, or set **Chat width** with the slider or numeric field.
The default is 800 logical pixels; custom widths range from 320 to 4,000 and
shrink to fit narrower windows. The transcript and native composer use the
same width. At the default, the agent's prose keeps to about 70 characters a
line, the length that reads most easily, while code, tables, and pictures use
the whole column; a width you choose is followed as set. This applies to every
layout, including **Terminal**. The equivalent commands are:

```sh
sheprd config set chat.max_width 0     # full width
sheprd config set chat.max_width 1200  # custom width
sheprd config unset chat.max_width    # restore the default
```

The Terminal layout keeps its composer controls on one row below the input.
Model and effort choices use short labels, and long model names truncate to
leave room for context usage and Send/Stop. In exceptionally narrow panes,
the settings scroll horizontally while context usage and Send/Stop stay visible.

The Terminal layout still renders chat. The terminal button and
`sheprd chat hide` show the agent's actual terminal;
`sheprd chat show` restores the chat view. These commands change presentation
without starting or stopping the agent. See the [CLI guide](cli.md#existing-agent-rendering).

## Choosing the agent

The tab strip's **Agent** button (`[chat] launcher = "agent"`, the default)
starts a chat with the agent you used last, unless plan usage says it is
short: when its plan has hit a limit, is 80% used, or is half used and on
pace to run out before it resets, the button starts the installed agent with
the most room instead, and its tooltip says why. Usage comes from the status
bar's last reading of the selected host, matched by name (Claude, Codex,
Copilot, Gemini, Kimi Code, Muse Code, OpenCode, Pi); every window counts, so a weekly limit
running out matters even when a session window is fuller. An agent without
a reading, or whose limits have reset since, counts as having room, and one
tight plan never replaces another. With usage turned off
(`[usage] show = false`), the agent you used last is always kept. Starting another agent this
way does not change your preference: the next chat goes back to the agent
you used once its plan has room. `sheprd usage pick` shows the same choice
and each agent's room. The composer's first button names the running agent
and opens a menu of the others installed on the same machine. Picking one
stops the running agent and starts the chosen one in the same folder;
anything you typed while the first agent was still starting waits for the
new one. Once the conversation has started, it stays: the agent taking over
gets it with your next prompt, quoted ahead of what you write (the first
prompt, the latest exchange, and as much of the rest as fits in about 16,000
tokens), and a line in the chat says how much it got. Switching back to an
agent continues its own earlier session, and it gets only what happened
since. An agent cannot be switched while it is working. The in-pane view
offers the same choice as the first row of **Ctrl+O**.

Until the first prompt, a line over the composer says why the chat started
with another agent than the one you used last. Whenever the running agent's
plan is short and another's is not, the line offers to switch to it in one
click, which hands that agent the conversation. The
model stays the agent's own default; pick it from the composer as before.

Chats on an SSH host keep the agent they start with, because the host's own
`sheprd-acp` may predate switching. So do chats run by an older `sheprd-acp`
found on this machine's `PATH`: Sheprd asks for the choice only when the
program's `--help` offers `--choose`. The other launcher placements put a
button per agent in the strip instead, and those chats can switch too.
## Reading older CLI history

Existing CLI conversations use bounded pages so long sessions do not fill
memory. Scroll upward at the top of the retained page, or choose **Load older**,
to read earlier messages. **Load newer** moves forward one page. Earlier pages
pause live updates; **Jump to latest** returns to the current conversation and
follows new output. A refreshed page keeps the entry you were reading when it
still exists. If retention drops that entry, the view stays at the oldest
retained entry instead of jumping to the end. Moving to an adjacent page keeps
the boundary in view: the end of the older page or the start of the newer page.
The page controls remain available when a page has no displayable messages.

For an existing Codex CLI, plain F8/F9 reach that CLI after selecting rich text.
Other typing stays owned by the transcript reader. Audio remains provided by
the machine running Codex; this does not forward a microphone to an SSH host.
A pending question or approval exposes half the pane's original terminal by
default; the caret stays visible and **Expand input** reveals the full dialog.
Manual Compact, Expand and dragged input heights stay manual.

To see only the agents you use, turn the others off in **Settings > Chat >
Agents**, or name them in `[chat] agents` (`sheprd config set chat.agents
'["pi"]'`). Left out, every installed agent is offered. The list narrows the
tab strip's launcher, the group menu, the composer's agent menu (the running
agent still shows there), and the new worktree dialog's chat row; at least
one agent stays on. A chat started by name, as `sheprd chat new codex` does,
still starts. The phone's agent menu comes from the chat's own program and
is not narrowed.

## Chats in Herdr 2 panes

In a Herdr 2 (herdr-core) tab, starting a chat from the tab strip's launcher
or the group menu opens a new chat tab in that group, using the terminal's
current folder. The requested group stays with the start while the agent
launches, even if you switch to the editor meanwhile. This leaves room for an editor in another group without
adding a terminal beside the chat. `sheprd chat new --pane` starts a background tab in that
pane's workspace and folder; a tab can hold several chats and plain terminals. The window picks the chat's endpoint before `sheprd-acp` starts:
it passes the id in `HERDR_ACP_ENDPOINT` and labels the terminal `acp=<id>`
in herdr-core. Because herdr-core keeps the label, the chat view comes back
after a restart and appears in every window that shows the pane.
`sheprd-acp` reports its status to herdr-core with OSC 7501, so the pane's
activity dot behaves as it does in Herdr.

The window attaches to this computer's core and cores on saved SSH, cloud,
and WSL hosts. The host's own ACP opens its endpoint through the existing
authenticated transport; identical terminal IDs on different hosts keep
separate conversations and split/focus state. A forwarded terminal that one
core added from another machine (`other/t1`) still keeps its terminal view:
its forwarding label does not identify a saved authenticated chat route.
Mirror tabs only watch, so they show the terminal rather than a chat.
A `sheprd-acp` started by hand in a Herdr 2 pane has no label, so it also
keeps its terminal view.

## Moving a terminal agent into a chat

An agent running in its own CLI can move into a chat without leaving its pane
or its conversation. Right-click its tab and choose **Move Agent into Chat**,
run the same command from the palette with the agent's pane focused, or:

```sh
sheprd chat convert [--pane ID]
```

The agent's CLI stops, `sheprd-acp --resume` continues the same session in the
shell it leaves, and the chat view attaches. The agent keeps its whole context,
and the chat opens with the conversation so far and its context window use.

| Agent | Moves | Earlier messages come from |
| --- | --- | --- |
| Claude | Yes, with its command line's flags, such as `--model` | Its session log, read by `sheprd-acp` |
| Codex | Yes | Its rollout log, read by `sheprd-acp` |
| Copilot | Yes | The agent, through ACP's `session/load` |
| OpenCode | Yes | The agent, through ACP's `session/load` |
| Gemini | No: Herdr reports no session for it | |
| Pi | No: nothing shows its earlier messages yet | |

Herdr must know the agent's session, which takes its integration: run
`herdr integration install claude` (or `codex`, `copilot`, `opencode`), then
restart the agent. Without it the move is refused and the agent keeps running.

Sheprd Remote on a phone offers the same move as **Move Agent into Chat** in a
terminal tab's menu, for agents on the computer it is paired with, and opens
the chat once it is up. In a Herdr 2 terminal it moves Claude Code, through
the same herdr-core path as the desktop (`sheprd_core_client::convert`).

The tab's menu offers the row for an agent that can move, on a host chats reach,
and shows a refusal in the menu. In a tab with several such agents it moves the
one in the focused pane, else the first; use `--pane` to choose another.

Only an idle agent moves, since stopping one mid-turn would lose the turn, and
a refusal leaves it running in its terminal. Everything that can refuse is
checked before the agent is touched. It stops on Ctrl+C alone, sent until its
shell is back, so nothing in its input is ever submitted or answered. Text in
its input is lost, and whatever it ran in the background stops with it. If it
has not stopped after 30 seconds, the move gives up. Leaving its host,
losing the connection, or turning chats off during a move ends it at once, and
no more keys are sent.

Limitations:

- Herdr 1 panes only, on this machine or an SSH host, and not on Windows. A
  Herdr 2 pane reports no agent session.
- Permissions follow the chat's own settings. Claude's flags, including
  `--dangerously-skip-permissions`, carry over; other agents start with their
  default model and permissions, which the composer can change.
- A chat that keeps Claude's flags is not continued after a reboot (see
  [Chats after a reboot](#chats-after-a-reboot)), like any chat started with
  extra agent arguments.
- Claude and Codex show the last 8 MiB of their logs, like an existing
  conversation does. Older messages stay in the agent's context.
- If `sheprd-acp` cannot continue the session, the pane keeps its error, and
  the agent's own command (such as `claude --resume ID`) still can.

### Opening new agents as chats

Turn on **Open new agents as chats** in Settings > Chat, or run
`sheprd config set chat.auto_convert true`, and each agent that starts in a
terminal afterwards moves into a chat on its own, as `chat convert` would.
It does not matter what started it: typing `claude` at a prompt, `herdr agent
start`, or another agent or tool driving Herdr. The calling tool needs no
change. It is off by default.

- Only agents that start after the window connected to their daemon move.
  Turning it on, restarting Sheprd, or reconnecting leaves what already runs
  in its terminal.
- An agent moves once it has been idle for 10 seconds with no change Herdr
  reports. A tool that prompts the agent as soon as it is ready makes it work,
  which starts the wait again, so the move comes after that turn rather than
  in the middle of the tool's handshake. An agent that turns busy just as it
  was to move is watched again, up to twice.
- Each pane is tried once. A refusal, such as a missing Herdr integration, is
  logged and leaves the terminal; a chat moved back to its terminal stays
  there.
- Typing, composing, or pasting into the agent's pane from this window keeps
  its terminal, since a move would clear what is typed. That holds while the
  move is still checking the agent too: it stops before pressing Ctrl+C, or,
  for an agent you quit meanwhile, before typing its line. Once Ctrl+C is
  pressed, the move finishes, since the agent is on its way out and only its
  chat can continue the conversation.
  Typing into another pane, then clicking the agent's, does not count, nor
  does moving the pointer, scrolling, or clicking. Text typed from another
  client, such as the Herdr TUI, is not seen: that is what the wait is for.
- Several Sheprd windows on one daemon move each agent once: a window claims
  the pane before it stops the agent, and the others leave it alone. The same
  claim keeps **Move Agent into Chat** in one window from racing a move
  another window started. Two separate Sheprd processes do not see each
  other's claims.
- A tool that must keep an agent in its terminal can mark the pane:
  `herdr pane report-metadata PANE --source ID --token sheprd_terminal=keep`.
- Agents move one at a time, so ten started together move one after another.
- The moved agent runs as a chat, which Herdr reports as an `acp` agent with
  the original agent's display name. A tool that later finds the pane's agent
  by its kind, such as `claude`, no longer finds it there.
- Herdr 1 panes only, with the limitations above; Herdr 2 panes stay as they
  are.

## Chats after a reboot

On a tmux-enabled build, opening a saved driving pane after its host reboots
restarts the chat helper under the original terminal ID and endpoint. The
helper asks the provider to load the exact recorded conversation. Native
Codex and Claude read history from their session logs. ACP adapters can replay
history through `session/load`. A provider that cannot load the saved session
reports the failure. Closing a chat clears its continuation record. If the tmux-enabled remote service starts before the desktop, it resumes the recorded chats so paired clients can reconnect. Other shells wait for an owning desktop view.

For managed chats, Sheprd also keeps a private conversation checkpoint in
`conversations` beside the restore directory. When a provider successfully
loads the exact session but returns no conversation, Sheprd can display its
own saved entries. It also restores the chat’s pull-request references.
Permissions and queued commands are live state and require a new request.
Checkpoints keep the same bounded history as the chat view. The host retains
up to 64 recent session checkpoints.

On herdr-core, its kept terminal and the recovery document identify the
conversation. When Sheprd reconnects to that core, it resumes the chat and
maps the replacement terminal to its saved pane.

When Herdr restores its panes after a reboot or a server restart, a pane that
ran a chat comes back as a shell in the chat's folder: Herdr keeps neither the
`sheprd-acp` that ran there nor the token Sheprd found it by. Sheprd
continues those chats itself. Each chat writes a restore record (see the
[`sheprd-acp` README](../crates/sheprd-acp/README.md#what-it-tells-herdr)) and
removes it when the user quits it, and Sheprd types
`sheprd-acp --resume <session> <agent>` into the restored shell. The program
continues the agent's session, announces itself, and the chat view attaches
as for any chat, with its earlier messages. Herdr itself is unchanged.

To type into the right shell, and only once, Sheprd continues a record
only when all of these hold:

- a Sheprd instance saw the chat live under an earlier boot of the daemon, and never
  under the current one, so a chat that died while Herdr kept running is not
  started again;
- the record names this Herdr session (by its socket) and a pane it has, with
  no agent or chat reported in that pane, and no other record names the pane;
- nothing listens on the chat's old endpoint;
- `herdr pane process-info` reports the pane's shell itself in the
  foreground, in the record's folder; an answer that does not name both the
  shell and the foreground job counts as busy;
- this window claimed the record first (an atomic rename), so several windows
  or Sheprd processes never start the chat twice;
- when the line is typed, at most ten seconds after the check, the window
  still shows the same daemon boot and connection, chats are still on, and
  the pane is still free. Otherwise the claim is given back.

The check runs for each daemon boot and connection a window sees: at once,
then up to five more times, five seconds apart, for shells still starting.
Each run asks Herdr about at most 16 panes and reads on from where the last
run stopped, so no record is passed over for good. Its last run removes
records seen under an earlier boot whose pane no longer exists, and records
no window ever saw live once they are a week old.

Typing a line only queues it, so the record stays claimed until a chat shows
in its pane, and is removed only then. If the daemon restarts, the
connection drops or is replaced, chats are turned off, or no chat shows
within a minute, the claim is given back. Since the pane's shell is busy
while a chat starts, a given-back record is never typed twice into one
running chat. A window that closes gives back what it holds, and a claim an
exited or crashed app left behind is given back after five minutes.

While connected, Sheprd also watches the chats it saw live. One that stays
missing for 30 seconds while the daemon keeps running (its pane was closed,
or the program was killed) has ended, and its record is removed, so a pane
that later reuses its id is never handed the old chat. Missing chats are not
counted across a restart or a reconnect, which is what continuing them is
for. A chat newly live in a pane replaces any older record of this Herdr
session that names the same pane. Records of other Herdr sessions on the
machine never block or replace this one's.

With `--resume`, an agent that cannot continue a session stops with an
error instead of starting a new one, and a session Claude, Codex, or an ACP
agent no longer has fails the same way. Pi without its adapter is given the
id as `pi --session`; what it does with an id it does not have is up to Pi.

Limitations:

- Only Herdr 1 on this machine, on macOS and Linux, where the `herdr` CLI
  answers `pane process-info`. Windows, SSH hosts, WSL, cloud machines, and a
  daemon behind a custom socket are not continued.
- Herdr 2 uses the separate recovery path below. Reattaching to a chat that
  survived a core restart needs no recovery.
- A chat Sheprd never saw live (started and ended while no window was
  connected) is not continued, because nothing says which boot it ran under.
- A pane identity can still be reused: a chat whose pane was closed while no
  Sheprd was connected keeps its record. If Herdr, after a restart, gives a
  new workspace the closed one's id, a new idle pane with that id in the same
  folder could be handed the old chat.
- A chat whose shell folder differs from the chat's own (started with
  `--cwd`) is not continued.
- Only the built-in agents (`antigravity`, `claude`, `codex`, `copilot`, `gemini`, `kimi`, `muse`,
  `opencode`, `pi`) started without extra agent arguments. Custom commands
  are not continued.
- `[chat.env]` variables are not set again: typing their values into a shell
  would show them on screen. The restored shell has Herdr's own environment.
- The line is typed with the shell at its prompt; text the user starts
  typing in that instant is mixed with it, as with Herdr's own agent resume.
- On a Linux shutdown, where chats may die before their daemon, a window
  still connected 30 seconds later counts them as ended, and they are not
  continued.

### Herdr 2 recovery

The desktop's core-list workers and the phone service share a recovery pass.
When core replaces a lost chat's root process with a shell, they start a **new
terminal**, preserving the recorded agent session, canonical folder, adapter
choice, extra built-in-agent arguments and explicit launch environment overrides.
Known agent configuration-directory variables are also captured from the ACP
process using the shared session-evidence allowlist. They do not type into the
old terminal. Native remote launch/attachment support is a separate feature;
the recovery requests and documents belong to the connected host's core.

ACP records an actually opened session in a versioned core document. A worker
claims a new generation with compare-and-swap before launch. A deterministic
terminal name reconciles an ambiguous run reply; even a finished attempt is not
replayed. The replacement holds the host-local endpoint lock and validates its
generation against the document before starting an agent. Closing a chat writes
a durable tombstone before killing its terminal. A close that races a pending
launch prevents that launch from claiming ownership, and workers end a
replacement which claimed just before the close.

Core labels retain both the replacement's prior addresses and a forward
receipt on the retired shell. Desktop and phone readers replay these aliases
into their host-scoped saved pane trees, retaining split geometry, names and
zoom; the desktop also transfers focus. The app saves the rewritten layout
through its existing writer. If it crashes before saving, the next reader
replays the core-owned labels. The old shell is left running, never killed by
recovery: a person may have begun using it. It is no longer adopted as another
workspace tab. It remains accessible through the core CLI.

Passes visit at most 16 chat records every three seconds, rotating through a
bounded terminal listing. Recovery documents are at most 32 KiB; a chat's alias
history is capped at 256 replacements. A missing original terminal, an explicit
kill, a normal program exit, an unknown foreground, or a terminal now running
another foreground program is not proof of unexpected root loss. No recovery
is launched on those observations.

#### Explicit recovery in the kept shell

Desktop and phone-created chats use kept terminals. After an unexpected
program loss or a stopped core starting again, core preserves the terminal's
address, folder and launch environment overrides and starts a shell. Normal
program exits and explicit terminal kills still end the terminal. A recovered
shell is shown as a terminal, not as a live chat merely because it retained the
old endpoint label.

For new built-in chats without extra agent arguments, `sheprd-acp` keeps the
exact opened agent session under `restore/core/<endpoint>.json` beside its
attach sockets **on the terminal's host**. A normal quit or successful agent
exit removes this record; process loss, a failed headless agent, or a failed
view preserves it. Closing a viewer does not close the chat. Herdr 1's restore
scanner never consumes these records.

At that terminal's recovered shell prompt, run:

```sh
sheprd-acp restore "$HERDR_ACP_ENDPOINT"
```

In PowerShell, use `sheprd-acp restore $env:HERDR_ACP_ENDPOINT`. The command
requires the original endpoint, injected terminal ID and terminal socket, and
canonical working directory. It refuses a different terminal, named session,
folder, or host instead of searching for a recent agent session. It takes an
OS-held endpoint lock **before** starting an agent, and holds it for the whole
chat lifetime; another launch cannot steal a slow starter's claim. A crash
releases the lock. Empty `.lock` files remain so concurrent processes always
lock the same file.

Recovery uses the recorded adapter choice and the existing strict `--resume`
path, including its agent-specific history support and Pi limitation described
above. Environment overrides passed when core created the terminal remain core's
responsibility; the record does not serialize credentials or the entire process
environment. This path requires `HERDR_ACP_ENDPOINT` in the recovered shell;
terminal-to-chat conversions that only set it for the original child cannot yet
use this command.

**Remaining limits:** the current core API has no process-identity-fenced
in-place launch. Reading a safe shell and then calling `terminal.send` can
deliver the line to a different foreground program after its draft/quiet wait.
The new-terminal recovery path avoids that race. A converted chat lost while
its original shell root remains unchanged is still not restarted automatically:
that observation cannot establish cleanup of the ACP process's separately
grouped agent child. Whole-terminal/core recovery, where the root is replaced,
can use the durable session record even when conversion set the endpoint only
for its child. Custom agent commands have no built-in session contract and are
not automatically restarted. Runtime desktop, phone, remote-host and reboot QA
remain required; unit tests alone do not establish full parity.

## What the agent is doing

While a turn runs, the row above the composer says what the agent is doing.
A step that names a file says what it does to it (`Editing server/purpose.ts`);
any other step shows its title, usually the command. After it come how long
that step has run and how many others run beside it, and the turn's own time
stays at the far right, as in `Editing server/purpose.ts… · 42s +1 more 11m 10s`.
Click the row to list the running steps in full, each with its own time; click
again to close the list. It keeps the newest 16 and says how many more run. A chat from an older `sheprd-acp` has no step times.

The row's dot pulses in a color for what the agent does: thinking, writing, or
running a step. When the agent stops on your answer, the dot gives way to a
still mark and the row says where to answer. The header gives the same state in
a word and a mark: **Working**, **Needs input**, and once the agent is idle how
its last turn ended, **Completed**, **Stopped** (cancelled, refused, or out of
turns) or **Failed**. An observed CLI agent's state comes from the daemon, and
its log only shows steps it recorded, so between them the row says **Working**.
Times and token counts appear only when reported: the turn's line in the
conversation has them, and the composer the context meter. A chat with no
composer shows that meter in its header, when the pane is wide enough.

## Tool calls

During a turn, the tool activity pane above the composer shows up to five rows.
Its header counts the turn's calls and how many are running, waiting, failed,
and done. **By tool** groups calls by kind, and commands by the program they
run (`git`, `cargo`, `bun`), so an agent that runs everything through one shell
tool still shows what it did. Each group shows its count and latest call, and
a command that starts with `cd DIR &&` shows the folder as a tag before what
ran there. A group keeps pending, running, failed and stopped states visible even
when a newer call succeeds. Expand the group to inspect individual calls.
A running call shows how long it has run.
Screen readers can expand and collapse both groups and completed-turn summaries.
**Timeline** shows calls in the order
they started. Scroll up to read earlier calls and click **Latest** to follow
new calls again. At the end of the turn, click the tool-call count beneath the
reply to reopen the pane. Selecting a call opens its original card at its place
in the conversation. Permission requests stay beside the composer.

A folded tool call says what it did: the command, file, search, or sub-agent
task. Click anywhere on its header to open or fold it. Screen readers hear the
same expanded state and can use the Expand and Collapse actions.

Opening a call shows each thing it reported as source: a command as shell, known
arguments as JSON, and edits as a red and green diff with a little context and
syntax colors. **Copy diff** or **Copy code** copies what is drawn, and
**Copy original** gives the exact payload when the preview left part of it out.
Output the app can't read as structure stays as plain text.

A diff compares only the text the agent reported, so its line numbers are not
the file's. When the agent didn't report a file's earlier text, as with a
whole-file write, the card shows the written text and counts its lines without
claiming any were removed. Changes too large to compare show their text before
and after. A tool the app doesn't know keeps its own name.

A running call updates in place. Native Codex shows a command's output as it
prints, pi shows each partial result its tools report, and Claude Code shows how
long a tool has run and what its background tasks report, though a Claude
command's own output still arrives with its result. The final output replaces
what streamed, and other ACP agents show whatever updates they send. A chat
following an existing CLI session can only show what that CLI saves to its log.

## Sub-agents, background shells, and monitors

When the agent hands a task to a sub-agent, leaves a command running in the
background, or starts a monitor, the row above the composer says so after what
the agent is doing, such as `Writing… 12s · 2 sub-agents · 1 shell`.
A background shell outlives the turn that started it, so once the agent is idle
the row keeps saying what still runs (`1 shell still running`) and
clears when everything has ended.

The rail beside the conversation lists each one under **Sub-agents**,
**Shells**, **Monitors**, or **Tasks**, running work first with how long it has run and
its latest step, and what ended folded under **N ended**. Click a row to go to
its card. Hover a running row and its time becomes a Stop button, which ends
that one piece of work at once, without asking, and leaves the turn running.
Only work the agent can really stop offers it: Claude's sub-agents, shells, and
monitors once Claude has named them, and Codex's sub-agents. Codex offers no
way to stop a command inside a thread, so its shells have no Stop, and Copilot's
and OpenCode's sub-agents are listed without one, as ACP has no request for it.
All supported agents can populate **Shells** through ACP execution updates. Antigravity and Muse also report structured checklists for **Plan**. A Muse background shell stays in the rail across prompt turns until Muse sends its final tool status. Workflow calls appear under **Tasks**.

OpenCode versions advertising child-session updates show both foreground and
background sub-agents. Each gets a card linked from the rail, with its own
steps even when several run concurrently. Background cards survive the parent
turn and end when OpenCode reports that child completed, failed, or was
interrupted. Older OpenCode versions without that extension can only track
foreground launch calls reliably.

For structured tasks in OpenCode V2, enable `"experimental": {"todo": true}`
in your OpenCode configuration ([OpenCode's setting](https://opencode.ai/v2/docs/config#todos)).
It defaults to false in release builds. The resulting `todowrite` calls feed
the **Plan** section; an assistant's Markdown checklist does not. Child tasks
remain separate from the parent's plan. Sheprd does not enable agent tools
or change OpenCode configuration automatically.

**Pull requests** lists each pull request the agent created, pushed to,
commented on, reviewed, merged, or closed in this chat, newest first; a click
opens it in Sheprd's Pull requests section when that lists it, else on GitHub.
See [Pull requests in a chat's rail](cli.md#pull-requests-in-a-chats-rail)
for what is picked up and `sheprd chat pr add` for the rest.

Every rail section folds to one line. While anything runs, **Plan**,
**Changed**, and **Pull requests** fold on their own to leave room, showing
the current step and the change totals; once nothing runs they open again. Clicking a section's header
overrides that for as long as the chat is open.

Drag the rail's left edge to resize it, up to half the chat's width; a
double-click on the edge goes back to the default. Every chat in the window
shares the width, and it is kept with the window's other panel widths.

When the rail is hidden or the pane is too narrow for it, click the row above
the composer for a table instead: what each one is, how long it has run or ran,
and whether it is running, done, failed, or stopped.

A sub-agent's call is marked **Sub-agent** in the conversation, with the number
of steps it took; open it to list them. Its steps stay in its card rather than
in the conversation. A call that started a background shell says `running`
until the shell ends, even though the call itself is done. Which agents report
this, and how, is in the [`sheprd-acp` README](../crates/sheprd-acp/README.md#behaviour).

## Messages and controls

In the desktop conversation, a user message with at least 12 lines or 2,048
characters shows a first-line preview and a **Message.txt** button. Click the
button to open the full text in your default text editor. Tab or Shift-Tab
reaches the file buttons. Enter or Space opens a file, and Escape returns to
the chat input. This applies to
existing conversations too. The agent receives the full text either way. In
the desktop composer, a new paste of at least 800 characters or 11 lines
becomes a separate text attachment, which the agent receives as a file.

Settings > Chat > **Long text** turns each of these off or changes its limits:

```toml
[chat]
long_paste_as_file = true    # off: every paste goes in as text
long_paste_chars = 800       # 1–99999
long_paste_lines = 11        # 1–999
long_message_as_file = true  # off: every message shows as text
long_message_chars = 2048    # 1–99999
long_message_lines = 12      # 1–999
```

Write normal Markdown and TeX in user and agent messages. Rich chat supports
headings, lists, links, aligned tables with horizontal scrolling, Mermaid and
Graphviz diagrams, attached images, and explicitly loaded remote pictures. Conversation prose uses
the UI font (the terminal font in **Terminal** layout), at the terminal's
configured font size with the same zoom controls. Inline code and code fences
use the terminal font. Code blocks
preserve blank lines, show tabs at four-column stops and scroll sideways
without wrapping. **Copy code** preserves the parsed source's tabs, indentation
and Unicode.

A code block's **Wrap** button, beside **Copy code**, wraps that block's long
lines, and **Unwrap** stops it. Settings > Chat sets how every block starts
out: **Wrap code** (`chat.wrap_code`), **Number code lines**
(`chat.code_line_numbers`), and **Alternate code line colors**
(`chat.code_stripes`). Line numbers and alternating colors tell a wrapped line
from the next one; neither is copied. Unwrapped, the numbers stay put while the
code scrolls sideways. A diff keeps its added and removed colors rather than
alternating.

A closed `mermaid`, `dot`, `graphviz`, or `gv` fence draws as a diagram with
Moonframe's diagram crate (the `diagram` cargo feature, on by default):
flowcharts, sequence, class, state, and ER diagrams, and DOT graphs, in the
theme's colors and UI font. A fence still streaming stays code until its
closing line arrives, so the card never grows or jumps while the agent
writes. One that does not parse, names another kind (gantt, pie), is over
16 KiB, has more than 300 nodes or 600 edges, or would cost its layout more
than 3,000 placed items stays a code block, as does a message's ninth
diagram. A diagram keeps its proportions at the column's width, at most
100 % and 480 points tall. It is parsed once per text when its message is
prepared and laid out once per font the first time it shows; a **Diagram** |
**Source** switch leads its header, and **Copy code** copies its source. Its
source is selectable text while **Source** shows it. With **Chat diagrams**
(`[features] chat_diagrams`) off, no fence is parsed and each stays a code
block; turning it back on prepares every open chat's messages again.

An agent's `html` block starts as a card with **Show page**, unless
**HTML blocks** (`chat.render_html`) says otherwise: `always` loads its page
without a click, `never` shows its code, and `default` keeps the card. Every
HTML block keeps a switch: **Show code** on its card or page, and
**Render webpage** (**Open in browser** on Linux) on its code. `always` loads
each block's page once; one you hide, or the oldest closed for a fifth, stays a
card. Linux cannot show pages inside the window, so there `always` keeps the
card rather than opening a browser for every block. A choice made with a
block's own button lasts until the app quits.

```sh
sheprd config set chat.wrap_code true
sheprd config set chat.render_html '"never"'
```

Inline and display equations accept dollar and bracket delimiters outside code.
Multiline display equations preserve TeX line breaks, including a standalone
`=`. Equations scale with prose and align with inline baselines. Failed display
previews show a notice and readable LaTeX; copying retains the formula source.

With rich chat focused, **Ctrl+-**, **Ctrl++** (or **Ctrl+=**) and **Ctrl+0**
change or reset text size on Linux and Windows, including while typing in the
original agent editor. macOS uses Cmd. The **View** menu provides the same font
size actions. Adjustments last for the window until reset or configuration reload.

The conversation follows new output while it is at its end. Scrolled above it,
it stays where you left it and a round button appears at the bottom of the
conversation, which says **New output below** once more arrives. Click it to go
back to the end and follow again.

Drag across conversation text to select across paragraphs, code, table cells and
messages. **Shift-click** extends the selection; double-click selects a word and
triple-click selects a paragraph or code line. Drag beyond the list edge to
scroll while selecting. With the conversation reader focused, **Ctrl+C** copies,
**Ctrl+A** selects all retained readable text, and **Esc** clears the selection
(macOS uses Cmd for copy/select-all). Click the composer or original CLI editor
to return typing there. Copying from the reader never sends an interrupt to the
agent. Dragging across a link selects its label; a plain click still opens it.

Selected code preserves original tabs; tables copy as tab-separated cells and
newline-separated rows. Formulas are atomic selections and copy their original
TeX. Collapsed card details and retained hidden source are omitted until opened;
copy buttons remain available for complete retained code or original records.
Image pixels, embedded webviews and widget controls are separate surfaces, not
selectable conversation text.

Text shortcuts are prompts you send often, such as asking the agent to carry
on. Type `/` in the composer to see them first, above the agent's own slash
commands, matched against what follows the slash by label or text; **Tab** or a
click takes the selected one. The shortcuts button beside **+** opens them in a
popover with a search field, where **Enter** takes the first match. Either way a
shortcut sends at once when nothing else is drafted, as on the phone, and
otherwise joins the end of the draft. Add, edit, reorder and delete them in
Settings > Text Shortcuts, or **Edit Shortcuts…** at the foot of the popover;
`sheprd chat shortcuts` lists them. They are one list: each computer's
`sheprd-remote-control` keeps a copy for its phones, and Sheprd reads this
computer's and every connected SSH host's that has the program, keeps the
latest edit, and offers it to the others, so an edit made anywhere reaches all
of them. A host without the program is skipped.

During a turn, Enter or Send queues the message for the next turn. Queued
messages appear above the composer in send order. Click × to withdraw one.

When the agent supports steering, each queued row has a curved arrow. Hover
over it for **Steer the current turn with this message**. Click it to send
that message into the running turn. The row shows **Steering** until the
agent takes it, then the message appears in the conversation. If the turn
ends first, the message goes as a follow-up.

On other agents, **Send now** stops the running turn and sends the selected
message first. With the agent idle, **Send now** starts a turn.
**Stop** keeps what you typed: queued prompts, and those still marked
**Steering**, wait marked **Held**, and no later turn sends them on its own.
Send one now, or withdraw it with ×; a new prompt goes at once meanwhile.

ACP chats retain their native composer, permissions, tools, plans, context
information and file attachments. Tool and thinking cards start collapsed and
expand to show retained text and diffs.

Native chats support permission buttons and the single-choice questions exposed
by their agent bridge. Multi-question, multi-select and free-text prompts are
not universally supported. Attached CLI sessions answer live questions in their
original terminal input; the historical question cards below are read-only.

A closed `herdr-ui` fence can render native cards, metrics, choices, toggles,
sliders, inputs, tables, bar charts and prompt actions. See the
[catalog](../crates/sheprd-gpui/src/chat/widgets/README.md) and
[example](../crates/sheprd-gpui/src/chat/widgets/example.json). Editing a control
only changes local state. An explicit action with `mode: "draft"` adds the
selected values to the composer for review; `mode: "send"` uses the normal
prompt flow. Rendering or editing a native card cannot run code, submit a
prompt or answer a permission request. Existing CLI sessions and read-only mirrors cannot submit widget actions.

### Text size and effects

An agent can set words larger or smaller within a line, and play an effect as
a phone's messages do, in the desktop chat and in the iPhone and iPad app.
Markdown directives keep the source readable where they are not drawn, such
as terminal views and the phone web app:

```markdown
Tests pass and :huge[the PR is merged]. :small[CI took 4 min.]

:::slam
Found it: the resize bug was a stale cell width.
:::

::confetti
All 214 tests pass.
```

- `:small[…]`, `:big[…]`, `:huge[…]`, and `:giant[…]` are the only sizes:
  0.85, 1.35, 2, and 3 times the prose. A span ends with its paragraph, nests
  up to eight deep, and keeps bold, italics, and links inside it. Code and
  unknown names stay as written.
- `:::slam`, `:::loud`, `:::gentle`, and `:::ink`, closed by `:::`, play on the
  Markdown between them. Invisible ink (`ink`) hides its text under moving
  specks until the pointer is over it. A message holds at most eight; one
  still streaming reaches the end of the message.
- A line `::balloons`, `::celebration`, `::confetti`, `::echo`,
  `::fireworks`, `::lasers`, `::love`, `::spotlight`, or `::zap` plays over
  the chat's own pane for three to five seconds. In `zap`, the message's first
  letters line up as a swaying formation and three pixel ships shoot them
  down, each bursting into pixels. Effects stay in the chat's pane, never over
  the terminals, tabs, or sidebar, and never take the pointer. A message plays its first; another
  arriving while one plays is dropped, not queued.
- A line `::wizz` asks for the person's attention, as MSN Messenger's nudge
  did: the chat shakes for a second and, on a phone, buzzes. A turn whose
  last reply holds it sends a time-sensitive push that plays the same buzz,
  whatever the push privacy, so a locked phone buzzes too. The excerpt a
  push shows leaves every directive line out and reads as plain text,
  without size marks or Markdown.

Only an agent's replies play effects; a user's message shows its effect
directives as text, though its size spans still apply. Each effect plays once,
as its message arrives: a transcript loaded, reopened, or received again after
reconnecting shows each message at rest, with a **Replay** link under it. With
the system's reduce motion setting on, nothing moves, and invisible ink still
hides until hovered. The agent learns the syntax from the note Sheprd sends
with the first prompt on a desktop (`desktop.md` and `remote.md` in
`crates/sheprd-acp/prompts`) and in the iPhone and iPad app (`phone-app.md`).

On desktop, turn off **Settings > Chat > Message effects** to stop bubble and
screen effects, including wizz. Invisible ink becomes readable and replay links
disappear, including in existing messages.

The iPhone and iPad app draws the same sizes and effects
(`ios/SheprdRemoteCore/Sources/SheprdRemoteCore/Chat/TextSize.swift` and
`Chat/Effects`, ported from the desktop's with the same tests), with these
differences:

- Invisible ink hides its text until tapped, and a second tap hides it again.
- Screen effects play over the chat screen above the composer, never over
  the composer, the navigation bar, or other screens, and take no touches.
- A transcript from the phone's cache or a snapshot is history; only the
  entries a live change pushes, appends to, or replaces play, wherever they
  are in the transcript. The system's Reduce Motion setting draws everything
  at rest.
- A list row strips the directives from the computer's one-line excerpt of
  the latest reply.
- Each effect also has a sound and, on an iPhone, haptic taps timed to its
  animation (`Chat/Effects/Cue.swift`): a slam's landing, each firework's
  burst, each letter zap shoots down. The sounds are synthesized
  (`Synth.swift`), not shipped as files. They play in the ambient category,
  so the Ring/Silent switch mutes them, and never while dictation or voice
  holds the audio session. Settings > Sounds & Haptics turns each off.

The phone web app draws neither, so `phone.md` does not mention them and only
`phone-app.md`, which follows it for the iPhone and iPad app, does.

In the iPhone and iPad app and the desktop chat, an agent's answer may also
link a screen of its own computer, so the person opens a workspace, worktree,
tab, or agent the agent just made with a tap or a click: `sheprd://workspace/WORKSPACE`,
`sheprd://changes/WORKSPACE`, `sheprd://chat/PANE` (its terminal when the
agent has no chat), or `sheprd://term/PANE`, with Herdr's ids
(`ScreenLink.swift`). A link names no computer: the chat showing it opens it
on that chat's computer, so one computer's text never reaches another's
screens. A Herdr 2 pane goes by the id the desktop and `sheprd chat
list` give it, `core:t7`; the phone matches it to its own `core:TAG-HEX`
(`ScreenLink.pane(_:isNamed:)`), and the desktop opens its herdr-core tab.
On an iPad, a link in a chat shown in a window of its own pushes onto that
window's stack. It only shows a screen, as `sheprd phone open` does, without the
banner or **Let agents open screens**, since the person tapped it. Every
other non-web link in agent text stays plain text. `phone-app.md` and
`desktop.md` tell the agent to write these links; the phone web app and
`remote.md` places do not open them. On the desktop
(`chat/screen_link.rs`), a click focuses the pane or workspace in the Herdr
the window shows the chat from, as an agents-list row does, and a changes
link goes to its workspace; links in an SSH chat stay inert, as its ids are
its host's.

The catalog is application-specific, not an A2UI implementation or MCP Apps
host. Embedded HTML pages use the platform webview; see the
[Linux browser plan](linux-browser-plan.md). Rich chat does not provide hosted
ChatGPT services such as account history, voice/video chat or hosted tools.

## Voice mode

The waveform button beside the composer's send button opens voice mode over
that chat pane, or `sheprd chat voice [on|off|toggle] [--pane ID]`
([CLI](cli.md)). It covers the pane, not the window: the agent's name, how
long voice mode has been open, big layered waves coloured for the moment
(blue listening, orange working, terracotta speaking, grey muted, red after a
failure), what is going on, and round controls for the microphone,
the step at hand (send now, interrupt, stop the agent, try again), and a red
button that ends it. Escape ends it too, and so does the pane leaving the
screen or turning back to its terminal.

The microphone listens until you pause for about 1.3 seconds
(`voice/listen.rs`). The recording goes to the transcription provider chosen in
Settings > Voice (`voice/transcribe.rs`), off the UI thread, and the words go to
the chat as a normal prompt whose origin says `spoken`. The answer is followed
in the transcript after that prompt (`chat/talk/turn.rs`, the phone's
`SpokenTurn`), even once a long turn trims the prompt from the kept entries, and
it ends at the turn's summary, at an idle chat after it worked, or when the
chat fails or exits. The speaking voice reads each sentence as it arrives
(`voice/reply.rs`), the system voice when none is connected or it fails, and
then the microphone opens again. The microphone is closed while the agent
works and speaks, so it never hears the answer. A transcription that fails
shows a notice and listens again: the desktop has no speech recognition of its
own to fall back on. Without a transcription provider, voice mode asks for one
and offers **Open Voice settings**, and starts once one is chosen.

The conversation's steps are pure state (`chat/talk/conversation.rs`) that the
window carries out, tested without a microphone or provider. The waves ask for
frames only while they show, and hold still when the system reduces motion.

## What the agent is told

`Command::Prompt` carries an optional `Origin`: the device (`desktop`,
`terminal`, `phone_app`, `phone_web`) and the connection (`local`, `remote`,
`lan`, `tailscale`, `relay`). The client that relays a prompt sets it: the
app from the chat's route, the program's own view as `terminal`/`local`, and
the remote control daemon from the request, its relay marker, the peer
address, the name dialed (`*.ts.net`), and whether the User-Agent is a
browser's. The daemon replaces any origin a phone sends.

`sheprd-acp` (`context.rs`) sends the agent a `<sheprd>` text block ahead of
the prompt's own: the user's instructions, `herdr/chat-prompts/instructions.md`
from the configuration root (or the older `herdr/chat-system-prompt.md`),
at most 16 KiB, with the first prompt, and a
description of the origin whenever the device, or whether the person can
open paths there, differs from the last one told. A queued prompt keeps its
origin. The note's opening tag names both and a checksum of its body
(`<sheprd device="phone_app" paths="elsewhere" sum="…">`), and the
instructions sit in an `<instructions>` block. A restored chat (Claude and
Codex logs, or an ACP agent's `session/load` replay) and a mirrored log hide
the notes whose checksum matches, leaving text the person typed that only
looks like one, and learn what the agent last heard: the instructions go
again only when they differ from the last ones sent, and the origin only on
another device or a change between this machine and SSH. Where the person cannot open paths on the
agent's machine, the note asks the agent to link pictures as Markdown images,
which [linked pictures](#messages-and-controls) attach to the chat, and to
render HTML mockups to screenshots. It also says the person cannot touch
the agent's computer, so a hardware key, Touch ID, or an on-screen prompt
is out of their reach: the agent pushes and fetches over HTTPS with the
GitHub CLI's credentials rather than SSH, and stops rather than turning
off signing when a commit needs a key (`phone.md` and `remote.md`; the
iPhone and iPad app's `phone-app.md` follows `phone.md`, so says it once
through it). An older program ignores the origin field, and an older client sends none.
Antigravity receives direct prompts without these annotations or Sheprd's
prompt templates and memory notes.
A message the person said aloud carries `spoken` in its origin, which the
remote control daemon keeps from the phone's claimed origin (the one part
only the phone knows). Its note ends with `spoken.md`, which asks for an
answer written for the ear, the way Moltis's voice reply mode does, and its
tag says `spoken="yes"`, so a client reading the conversation back, restored
logs included, marks the message as spoken and its answer as read aloud. The
iPhone and iPad app's voice mode and the desktop's ([Voice mode](#voice-mode))
set it and read the answer aloud as it streams in; both mark such a prompt
**Spoken** in the conversation.
The transcript shows only the person's words, and keeps what went ahead of
them in the user entry's optional `note`: the note and, on a live prompt, a
handed-over conversation; on a replay or a restored log, the note alone. The
desktop chat's **As sent** header switch (`chat/view/sent.rs`) draws it above
each prompt. Clients that predate `note` skip it, as serde ignores the
unknown field, so no revision gates it.

The note's texts are templates (`context/prompts.rs`): the built-in ones in
`crates/sheprd-acp/prompts`, compiled in, each replaced by a non-empty file
of the same name in `herdr/chat-prompts/`. One template per place
(`desktop`, `terminal`, `remote`, `phone`, chosen by `Kind::of`), followed for
the iPhone and iPad app alone by `phone-app.md` (`Kind::after`), avoids
conditionals: `{{ name }}` substitution (`context/template.rs`) is one pass
over known names, a value is never read as a template, and an unknown name
stays as written, as Moltis fills its webhook templates. Files are read once
when the program starts, on the machine the agent runs on; one that is too
large, not UTF-8, or names an unknown placeholder becomes a warning notice in
the chat. The `<sheprd>` wrapper, its checksum, and the `<instructions>`
block stay Sheprd's, so a replaced template cannot break hiding notes or
deciding what to tell again. Templates are escaped like instructions, opening `<instructions>` tags included. Instructions are kept as written and filled in when sent, so a switch of agent (`Context::switched`) changes `{{ agent }}` and sends them again; the intro is filled in with the prompt's origin, or the last one a client gave. Files are read through a capped reader. Only a missing `instructions.md` falls back to the older file.

### Starting a chat like this one

For a built-in agent, when a `sheprd` command is beside the program, the
note also says in a `<chat>` block what the agent runs as: which agent, in
a Sheprd chat rather than its own terminal interface, with the model,
thinking level, and permission mode the chat shows (`context/launch.rs`).
It goes with the first prompt and again whenever any of it changes, as when
the person picks another model, the chat switches agent, or a terminal
agent moved into the chat ([Moving a terminal agent into a
chat](#moving-a-terminal-agent-into-a-chat)): its earlier messages were
written in a terminal, and the block tells it that it now runs in a chat. A
restored chat learns from the notes it replays what the agent last heard.

The block asks the agent, when the person wants another agent started, in
a new workspace, tab, or worktree, to start a chat like this one with
`sheprd chat new --pane PANE`, not the agent's terminal command. Run from a
chat, with no agent named, the app starts the caller's own agent, and when
the agent is the caller's own it copies the chat's settings
(`sheprd_chat_protocol::Settings`: the model, its settings, the thinking level,
the mode, and auto-accepting) into the new tab's environment as
`SHEPRD_CHAT_SETTINGS`, at most 4 KiB of JSON. The new program applies them
once its agent opens a new session, never a continued one, and only for
the agent they were read from: one setting at a time, each after the agent
answered the one before, so a thinking level is checked against the model
just chosen. A setting the agent does not offer, or already has, is
skipped, and a refused one leaves a warning in the chat while the rest
still go. The program keeps the variable from its agent, so a chat that
agent starts carries its own. A program on an SSH host older than this
ignores the variable and starts with the agent's defaults.

### Starting a chat with a brief

An agent that hands another a task starts it with the task:
`sheprd chat new [AGENT] --prompt TEXT` or `--prompt-file PATH` (`-` reads
standard input), at most 96 KB of UTF-8 (control protocol 19). The CLI reads
the file; the app writes the text, off the UI thread, to a new private
(`0600`) file in the temporary folder and starts `sheprd-acp` with
`--brief-file PATH`, plus `--brief-from AGENT` when the caller is a chat
(its own agent, whichever agent the new chat runs). A Herdr tab's typed
line reads the path from `SHEPRD_BRIEF_FILE` in the tab's environment, as
it reads the program's own path, so the line never holds the file's name;
a Herdr 2 terminal gets the options in its argv. `sheprd-acp` sends the
brief as the chat's first prompt and marks it as the agent's, which clients
show as a brief rather than the person's words, and deletes the file. A
start that fails deletes it too.

On iOS, a chat and its delegated workers share a progress count. By default
all concurrent work on a computer shares one Live Activity. In Settings >
Notifications > Live Activities, choose **One per host** to combine work
across that host’s worktrees, **One for all hosts** to combine work across
paired computers through the push relay, or **One per agent** to show each independent
chat or terminal agent on its own card. You can set a phone-wide default
and override it for individual hosts.
It counts native subagents and local chats started with a brief, including
chats in another Herdr space and the native subagents they start. A chat
counts as soon as its launch is registered. Its coordinator can finish
first and the activity stays open for the workers. The count advances when a task finishes,
fails, or stops. The latest outcome names the task when notification
privacy permits. Give each brief a distinct task name on its first line.
Tapping the card opens the chat or terminal it shows. A pending question
takes priority on a shared card.

A brief is not yet sent to a chat on an SSH host or another machine's
Herdr 2: the file is on this machine, so `chat new` refuses with exit 8
rather than starting the chat without it.

## Existing CLI sessions

Discovery checks Herdr's session metadata and the foreground process identity.
The conversation appears in the same pane, with the original CLI editor and
status area below it. Keyboard input, IME, image paste, drafts, slash commands
and approvals remain owned by that CLI. Attaching does not inject or submit
text. Blocked questions and approvals automatically expand the original agent
input. Choose **Compact input** to reclaim the conversation area; the editor
still grows enough to keep its cursor visible. Automatic sizing returns to
compact after the answer; an explicit expanded choice stays expanded.
Drag the horizontal divider above **Agent input · same session** up or down
to choose its height; double-click the divider to restore automatic sizing.
The choice belongs to this pane and is bounded when the window shrinks. The
original editor's cursor remains visible even if it needs more rows than chosen.
Unusual full-screen dialogs may require the terminal view.
Leaving the agent returns to the ordinary terminal.

Until the first transcript arrives, a loading view covers the old terminal
output and leaves the original editor below it usable. **Use terminal** dismisses
it and keeps the terminal once the conversation is ready; **Show chat** then
brings the conversation back. A question or approval is never covered, and a
session that cannot be found or read leaves the ordinary terminal in place.

CLI logs keep only a tool's name and arguments, so the reader takes the command,
file, search term, or task from the arguments of the tools it knows.

If another window owns a larger terminal grid, **Activate to fit agent input**
and **Fit input** let the normal window geometry update restore the editor and
status rows. An inactive window does not repeatedly resize another window's
terminal. Goal status stays in the original CLI interface; it is not inferred
from conversation text.

Observation requires a Linux agent host, its Herdr CLI metadata API, and a
matching `sheprd-acp` helper. The observer itself also runs on macOS, where the
iPhone app uses it (`docs/ios-app-plan.md`): it reads the process's birth from
the kernel and finds the log by its exact name, and since macOS shows no other
process's environment, it reads the default config directory, never a
`CLAUDE_CONFIG_DIR` or `CODEX_HOME` override. Local helpers are paired with the GUI; SSH observers
run on the agent's host through the existing encrypted connection. Remote helper
installation is explicit. Observation creates no listening port or persistent
service. Closing the GUI stops its observer children and leaves agents running.
Unsupported hosts or unverifiable identities retain the original terminal.
Explicit historical mirrors remain available through `chat.mirrors`, but are
ignored while `render_existing` is enabled so they cannot mask a changed or lost
live session.

Only a bounded log tail is projected: up to 8 MiB read, with at most 2,000
entries, 2 MiB of text and 8 MiB of image data retained. Older history remains
with the original agent. Model, thinking level and context usage appear only
when reported in the retained tail; missing values stay unknown. Activity comes
from Herdr's live snapshot. Historical permissions never become actionable
buttons. `sheprd chat status --json` reports the input mode and session ID.

System activity becomes a compact notice only when transcript metadata verifies
its origin. Notice details remain inert, expandable and copyable; oversized
source includes a truncation marker. Ordinary user text that resembles a notice
stays literal.

Verified Codex question replies matched to their original questions appear as
read-only **Question answered** cards. Questions and answers support Markdown,
code and equations. **Copy answers** copies readable text; **Original record**
keeps the source separately copyable. These cards never replay approvals or
submit answers. Verified retained answers survive compaction without duplicating
unchanged answers. Unmatched or malformed wrappers stay literal, and compacted
replacement history is not replayed.

Embedded raster attachments use the transcript's image data and retain their
captions. The observer never fetches image paths or URLs from message text.
Local Markdown file links open only on an explicit click. Remote file paths stay
readable without opening a same-named local file.

## Implementation and bounds

Rich parsing lives in [`chat/rich`](../crates/sheprd-gpui/src/chat/rich.rs), with
native layout in [`chat/view/rich.rs`](../crates/sheprd-gpui/src/chat/view/rich.rs).
Math rasterization and syntax highlighting use the bounded visual worker queue,
which a window's chats share: what is on screen goes first, a hidden chat starts
nothing, and discarded streamed revisions retain their worker slots until
completion. Scrolling back rebuilds evicted formulas and code, and a formula the
texture budget refused is drawn again once it is on screen and room exists.

- Message preparation is limited to 256 KiB and 2,000 lines. Rich fragments
  exceeding 4,096 words or 16,384 parser events use the bounded source renderer.
  Message copying retains the complete retained message.
- Code previews show at most 512 lines and 4,000 characters per line, with a
  visible truncation notice. **Copy code** retains the parsed block within the
  message preparation limit. Each rich fragment highlights at most 32 blocks of
  32 KiB each; larger blocks remain readable code.
- Formula input, nesting, dimensions and pixel allocations are bounded.
  Unsupported or oversized formulas remain readable source.
- Widget JSON is validated before presentation. Unknown types or keys, invalid
  bounds, unfinished fences and oversized cards remain source. Callbacks are
  bound to the pane, connection epoch, entry and exact current document.
- Observers bound JSONL tail reads and retained transcript memory, avoid loading
  transcript-linked files, and never replace the agent or overwrite its lifecycle
  metadata.

## Developer verification

Run the repository's normal `just ci` checks. Focused tests cover rich parsing,
render bounds, widget events and focus, stale callbacks, transcript parsing and
read-only protocol behavior. Use a temporary `HOME` and XDG directories when
configuration tests must be independent of installed desktop themes. Preserve
`CARGO_HOME` and `RUSTUP_HOME` when changing `HOME` to reuse the toolchain and
cache; system-wide packages remain visible.

For native visual checks on Linux, install Xvfb and ImageMagick, then run:

```sh
cargo build --locked -p sheprd-gpui --features integration-test
python3 scripts/check-rich-chat-native.py
```

The [capture script](../scripts/check-rich-chat-native.py) uses its own X server
and temporary XDG directories, runs cases sequentially, and closes only its own
processes. It requires no daemon or browser. PNGs and logs go to
`target/rich-chat-native/`. The default cases cover math, code, diagrams, widgets,
conversation layouts, original-session input, attachments and Q&A across light,
dark, wide and narrow variants. Review the images for typography, clipping and
contrast. Use `--case`, `--layout`, `--theme`, `--size` and `--output` to select captures;
`--xvfb` and `--vulkan-library` select alternate test tools.

The selection probe additionally requires `libX11` and `libXtst`. It sends
native mouse/key events only to its private Xvfb fixture, checks exact selected
and clipboard text, and records screenshots plus `selection.json`:

```sh
python3 scripts/check-rich-chat-native.py --case selection --theme dark --size narrow
```

For example, `--layout imessage --case user --theme light --size narrow`
checks user-message contrast and wrapping in a narrow light-theme bubble.

To move a debug fixture binary to another machine, embed the RaTeX fonts:

```sh
cargo build --locked -p sheprd-gpui --features integration-test \
  --config 'profile.dev.package."ratex-katex-fonts".debug-assertions=false' \
  --config 'profile.dev.package."rust-embed".debug-assertions=false'
```

Release builds embed these fonts automatically. Software-rendered captures
verify appearance, not hardware GPU performance. Native input, focus and IME
checks complement screenshots and headless geometry tests.

## Dependencies

TeX uses the MIT-licensed RaTeX engine crates pinned to 0.1.15. Their bundled
KaTeX fonts use the SIL Open Font License 1.1; release notices include the font
license and upstream provenance separately from the engine's MIT license.
Markdown and syntax highlighting reuse the project's pulldown-cmark and Syntect
dependencies.
The implementation extends the existing native ACP chat renderer.
