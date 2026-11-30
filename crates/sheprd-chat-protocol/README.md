# Chat attach protocol

The wire between `sheprd-acp`, the chat program that runs an ACP agent inside a
Herdr pane, and the clients that show its conversation: the program's own
terminal view and Sheprd. The program is the only ACP client of the agent;
everything here is the conversation as it already projected it, so a client
needs no ACP types and no per-agent knowledge.

## Model

`Transcript` is the whole conversation a client draws: entries (user, agent,
thought, image, tool call, turn summary, notice), the turn status and when the running
turn started, pending permission requests, the plan, session modes and
settings (ACP config options: model, thinking level, mode, and others),
context window use and cost, queued prompts, how many clients watch, and
whether permission requests are auto-accepted. While they are, the program
answers each one with its allow option (once before always) as it arrives;
a request that offers none still waits for a person. `Change` is
one step from one transcript to the next, and `Transcript::apply` is the only
reducer: the program and every client run the same function, so they cannot
disagree about what a change means. A change that does not fit (an unknown
entry, a resolved permission that was never asked) is an error, and the client
answers it by asking for a fresh snapshot.

The optional `service` field identifies the conversation service independently of the pane’s terminal backend. T3 threads send `t3_code`. Clients accept older snapshots without the field and ignore unknown service names.

A chat of a built-in agent is a **thread** (`thread`): a `ThreadId` and its
segments, one per agent session that held the conversation, each with the
agent, its session id, the model it last ran, and the entry it began after.
A `Handoff` entry marks where another agent took over and how much it was
handed. The program keeps a thread's `Record` in the private `threads_dir`
once its conversation started, and every entry in the thread's transcript
file beside it (`thread::file`): JSON lines, at most 64 MiB, trimmed from
the oldest entry after the pinned first prompt, with each trimmed range of
ids recorded so a read of one answers "trimmed". Segments are capped at 64;
past that the oldest two fold into one. `thread::read` turns the file into what an agent
reads by id range or search, bounded per call, and `handoff::build_with`
names the entries a handoff leaves out by id for an agent that can read
them.

An image is a PNG, JPEG, GIF, or WebP as base64 text of at most
`MAX_IMAGE_DATA` bytes, either an entry of its own (from the user or the agent)
or part of a tool call's content. The program keeps other media as a named
placeholder such as `[image]`, and so does its own terminal view for every
image; a graphical client decodes the bytes itself, with its own bounds.

A prompt may carry files as `Attachment`s, by absolute path on the machine
the program runs on, at most `MAX_ATTACHMENTS`. The program reads them when
the prompt goes out: a picture as an image when the agent takes images, a
text file as embedded text when it takes embedded context, and anything else
as a link to the file. Its optional `Origin` says where it was typed (the
device and the connection), which the program tells the agent so it answers
in a form the person can see there; a program that predates it ignores it.
The optional `Origin.phone` is the native phone's authenticated device ID on
the receiving computer. The remote daemon supplies it, replacing anything
claimed by the client, for ordinary prompts and a new chat's first prompt.
The program repeats the current target on each identified turn, including
when the person switches phones, and tells the agent to use `--device`.
These notes belong to the new turn, never to a rewritten system prompt or
an earlier message, so the conversation's cacheable prefix stays intact.

A **guest** prompt (`Command::GuestPrompt`, revision 6) is one an external
tool relays for someone other than the person, named by `Guest`. It waits
as a permission request carrying the `GuestPrompt` until the person allows
or declines it, its `Ack` comes only then, and the connection that sent it
may send nothing else. Allowed, it reaches the agent with a note saying who
wrote it and that it is untrusted, and its `user` entry and queue entry
carry the `guest`. `docs/chat-guests.md` is the contract for such tools.

Sub-agents and background shells the agent started are `Activity` records
in `activities`, keyed by the tool call that started them: a label (the
sub-agent's description or the shell's command), when it started and ended,
an optional detail such as a sub-agent's latest step, and its state
(`running`, `finished`, `failed`, `killed`). They outlive turns, since a
background shell keeps running after the turn that started it ends.
An activity the agent can end says `stoppable`, and `Command::StopActivity`
asks for that; the end arrives as any other change. An older program answers
that command with a rejection. `Change::Activity` adds one or replaces the one
with the same call id; the
reducer refuses text over `MAX_ACTIVITY_TEXT` and keeps at most
`MAX_ACTIVITIES`, dropping the oldest that has ended, and refusing a new one
when all of them still run. A tool call a sub-agent made names that
sub-agent's call as its `parent`, and the sub-agent's own call has the
`subagent` kind. An unknown activity kind reads as `other` and an unknown
state as `finished`, so a newer program never leaves an older client showing
something as running forever.

A chat started with `herdr-acp --choose` carries `harnesses`: the agents
installed where it runs and the one it runs now. `Command::SetAgent` switches
to another of them; the program answers with a `Snapshot` of a new epoch,
since nothing of the old agent's transcript applies, and refuses with
`AgentFixed` once `Change::Harnesses` has closed the choice (the first prompt
reached the agent) or `AgentMissing` for an agent it does not offer. Agents
travel by name, and a name a client does not know is left out of the list
rather than failing the transcript.

`assist` holds what every client does the same way with that model:
completing the agent's slash commands, recalling earlier prompts, and stepping
a setting or the agent. `display` formats durations, token counts, costs, and turn
summaries alike in every client.

## Wire

Frames are a little-endian `u32` byte length and a JSON payload, at most
`MAX_FRAME_SIZE` bytes. A client sends `Hello` with the protocol version and,
when reconnecting, the `Cursor` it last applied. The program answers `Welcome`,
then either the changes after that cursor or a `Snapshot`, then every change as
it happens. The cursor's epoch changes whenever the program starts or reloads
its session, so a cursor from an earlier run always gets a snapshot.

`Hello` also carries the `REVISION` the client reads: additions within one
protocol version that an older client could not decode. Revision 1 adds
`Change::Activity`; revision 2 adds `Change::Harnesses`; revision 3 adds
`Change::PullRequest`; revision 4 adds `Change::Brief`; revision 5 adds
threads: `Change::Thread`, `Transcript::thread`, and `EntryKind::Handoff`. A client that sends no revision always starts from a
snapshot, and each change it could not read reaches it as `Change::Clients`
with the count it already holds, so its cursor still moves one step at a time.
A client before revision 5 gets each handoff entry as the `Notice` it stands
for, and no `thread`.

Clients send `Command`s with a client-chosen `CommandId`; the program answers
each once with `Ack`, and a command resent with an id it already handled is
acknowledged again without running twice. An `Ack` means the program accepted
the command, not that the agent finished acting on it.

A client that falls behind is disconnected rather than buffered without bound;
it reconnects with its cursor and gets the changes it missed, or a snapshot when
they are no longer kept.

## Discovery

The program reports a Herdr pane metadata token named `TOKEN` whose value is
its `EndpointId`. `endpoint_address(id)` turns the id into where it listens: a
socket in the private `endpoint_dir` on Unix, a named pipe on Windows. A client
never connects to a path read from daemon data, and connects through
`sheprd_client::private_endpoint`, which keeps the endpoint to its user on
both platforms.

## Errors

The crate exports `Error` and `Result<T>`. Framing failures keep their I/O and
JSON sources; transcript failures name the entry or permission that did not
fit.
