//! Turn-local indices into the bounded transcript. The transcript list keeps its
//! original indices so selection, history navigation and rail links stay valid.
pub(super) mod command;

use super::tool_state::{ToolState, tool_state};
use gpui::{ScrollStrategy, UniformListScrollHandle};
use sheprd_chat_protocol::{EntryId, EntryKind, Status, Tool, ToolKind, Transcript};
use std::{
    collections::{BTreeMap, HashMap},
    hash::{DefaultHasher, Hash, Hasher},
};

#[derive(Default)]
pub(super) struct Calls {
    pub(super) timeline: Vec<usize>,
    groups: Vec<Group>,
    /// How many of the turn's calls stand in each state.
    pub(super) tally: Tally,
}

struct Group {
    key: GroupKey,
    calls: Vec<usize>,
    tally: Tally,
}

/// What a group gathers: calls of one kind, with commands apart by the
/// program they run, since agents such as Pi run nearly everything through
/// one shell tool. The program is kept as a hash, so comparing where calls
/// stand on every update allocates nothing; its name comes from the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GroupKey {
    pub(super) kind: ToolKind,
    program: Option<u64>,
}

impl GroupKey {
    pub(super) fn of(tool: &Tool) -> Self {
        let program = (tool.kind == ToolKind::Execute)
            .then(|| command::program(&tool.title))
            .flatten()
            .map(|name| {
                let mut hasher = DefaultHasher::new();
                name.hash(&mut hasher);
                hasher.finish()
            });
        Self {
            kind: tool.kind,
            program,
        }
    }
}

/// How many calls stand in each state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tally {
    pub(super) done: usize,
    pub(super) failed: usize,
    pub(super) pending: usize,
    pub(super) running: usize,
    pub(super) stopped: usize,
}

impl Tally {
    fn add(&mut self, state: ToolState) {
        *match state {
            ToolState::Done => &mut self.done,
            ToolState::Failed => &mut self.failed,
            ToolState::Pending => &mut self.pending,
            ToolState::Running => &mut self.running,
            ToolState::Stopped => &mut self.stopped,
        } += 1;
    }

    /// The state a group's row shows: work still going first, then what
    /// went wrong, so a newer success never hides either.
    pub(super) fn standing(&self) -> ToolState {
        [
            (self.running, ToolState::Running),
            (self.pending, ToolState::Pending),
            (self.failed, ToolState::Failed),
            (self.stopped, ToolState::Stopped),
        ]
        .into_iter()
        .find_map(|(n, state)| (n > 0).then_some(state))
        .unwrap_or(ToolState::Done)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    /// A group: its key, how many calls it has, its newest call, and the
    /// states they stand in.
    Group(GroupKey, usize, usize, Tally),
    Call(usize),
}

impl Calls {
    fn push(&mut self, index: usize, key: GroupKey, state: ToolState) {
        self.timeline.push(index);
        self.tally.add(state);
        let group = match self.groups.iter().position(|g| g.key == key) {
            Some(i) => &mut self.groups[i],
            None => self.groups.push_mut(Group {
                key,
                calls: Vec::new(),
                tally: Tally::default(),
            }),
        };
        group.calls.push(index);
        group.tally.add(state);
    }

    pub(super) fn len(&self, view: &View) -> usize {
        if view.timeline {
            return self.timeline.len();
        }
        self.groups.len()
            + self
                .groups
                .iter()
                .filter(|g| view.group == Some(g.key))
                .map(|g| g.calls.len())
                .sum::<usize>()
    }

    pub(super) fn row(&self, mut row: usize, view: &View) -> Option<Row> {
        if view.timeline {
            return self.timeline.get(row).copied().map(Row::Call);
        }
        for Group { key, calls, tally } in &self.groups {
            if row == 0 {
                return Some(Row::Group(*key, calls.len(), *calls.last()?, *tally));
            }
            row -= 1;
            if view.group == Some(*key) {
                if let Some(index) = calls.get(row) {
                    return Some(Row::Call(*index));
                }
                row -= calls.len();
            }
        }
        None
    }
}

#[derive(Default)]
pub(super) struct View {
    pub(super) timeline: bool,
    pub(super) group: Option<GroupKey>,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) open: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Start,
    End,
    Tool(GroupKey, ToolState),
    Message,
}

impl Place {
    fn of(
        kind: &EntryKind,
        activities: &HashMap<&str, sheprd_chat_protocol::ActivityState>,
    ) -> Self {
        match kind {
            EntryKind::User { .. } | EntryKind::Handoff(_) => Self::Start,
            EntryKind::Turn(_) => Self::End,
            EntryKind::Tool(tool) if tool.parent.is_none() => Self::Tool(
                GroupKey::of(tool),
                tool_state(activities.get(tool.call_id.as_str()).copied(), tool.status),
            ),
            _ => Self::Message,
        }
    }
}

#[derive(Default)]
pub(super) struct ToolPane {
    epoch: Option<uuid::Uuid>,
    places: Vec<(EntryId, Place)>,
    working: bool,
    pub(super) turns: BTreeMap<EntryId, Calls>,
    pub(super) views: BTreeMap<EntryId, View>,
    /// The last visible entry of a completed turn owns its disclosure.
    pub(super) ends: BTreeMap<EntryId, EntryId>,
    pub(super) live: Option<EntryId>,
    pub(super) inspected: Option<EntryId>,
}

impl ToolPane {
    pub(super) fn sync(&mut self, transcript: &Transcript) -> Vec<EntryId> {
        let working = transcript.status == Status::Working;
        let activities = transcript
            .activities
            .iter()
            .map(|a| (a.call_id.as_str(), a.state))
            .collect();
        let places = transcript
            .entries
            .iter()
            .map(|e| (e.id, Place::of(&e.kind, &activities)));
        // Text chunks and streaming output do not change the list of calls.
        if self.working == working && places.clone().eq(self.places.iter().copied()) {
            return Vec::new();
        }
        self.working = working;
        self.places.clear();
        self.places.extend(places);
        let previous_ends = std::mem::take(&mut self.ends);
        let previous_inspected = self.inspected;
        let previous_live = self.live.take();
        self.turns.clear();
        let mut first = None;
        let mut last = None;
        for (index, &(id, place)) in self.places.iter().enumerate() {
            match place {
                Place::Start => {
                    if let (Some(end), Some(key)) = (last, first.take()) {
                        self.ends.insert(end, key);
                    }
                }
                Place::End => {
                    if let Some(key) = first.take() {
                        self.ends.insert(id, key);
                    }
                }
                Place::Tool(group, state) => {
                    let key = *first.get_or_insert(id);
                    self.turns.entry(key).or_default().push(index, group, state);
                }
                Place::Message => {}
            }
            last = Some(id);
        }
        if let (Some(end), Some(key)) = (last, first) {
            if working {
                self.live = Some(key);
            } else {
                self.ends.insert(end, key);
            }
        }
        self.views.retain(|key, _| self.turns.contains_key(key));
        if previous_live != self.live {
            self.inspected = None;
            if let Some(view) = previous_live.and_then(|id| self.views.get_mut(&id)) {
                view.open = false;
            }
        }
        for (&key, calls) in &self.turns {
            let view = self.views.entry(key).or_default();
            if self.live == Some(key)
                && view.timeline
                && view.scroll.is_scrolled_to_end() != Some(false)
            {
                view.scroll
                    .scroll_to_item(calls.timeline.len() - 1, ScrollStrategy::Bottom);
            }
        }
        let mut redraw = previous_ends
            .keys()
            .chain(self.ends.keys())
            .copied()
            .filter(|id| {
                previous_ends.get(id) != self.ends.get(id)
                    || self.ends.get(id).is_some_and(|key| self.views[key].open)
            })
            .collect::<Vec<_>>();
        redraw.extend(previous_inspected.filter(|id| Some(*id) != self.inspected));
        redraw.sort_unstable();
        redraw.dedup();
        redraw
    }
}

impl super::chats::ChatPane {
    pub(super) fn shows_tool(&self, id: EntryId) -> bool {
        self.tool_pane.inspected == Some(id) || self.expanded.contains(&id)
    }

    pub(super) fn sync_tool_pane(&mut self, history: bool) {
        let epoch = self.session.since().map(|cursor| cursor.epoch);
        if self.tool_pane.epoch != epoch {
            self.tool_pane = ToolPane {
                epoch,
                ..Default::default()
            };
        }
        let old = self.tool_pane.inspected;
        let redraw = self.tool_pane.sync(self.session.transcript());
        if let Some(id) = old.filter(|id| Some(*id) != self.tool_pane.inspected) {
            self.expanded.remove(&id);
        }
        if !history {
            for id in redraw {
                self.remeasure(id);
            }
        }
    }
}
