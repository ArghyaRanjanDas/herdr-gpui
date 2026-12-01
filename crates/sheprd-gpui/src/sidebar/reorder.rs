//! Reordering workspaces by dragging their rows. Holding a press on a row, or
//! moving it a few pixels, lifts the row; the rows around it shift as if it
//! had already been dropped under the pointer, so the gap they open is where
//! it lands. Releasing sends the move: a lone workspace as `workspace.move`,
//! as Herdr's own TUI sends an ungrouped row, and a worktree group as one
//! `workspace.move_block`. The daemon owns the order, so the preview holds
//! until the next snapshot reorders the list, the same for every attached
//! client.
//!
//! A top-level row carries its whole worktree group, collapsed children and
//! the group's other parents included, and lands between other top-level
//! rows. A linked worktree only moves among its own siblings: the group is
//! decided by its repository, not by where it is dropped.

use crate::i18n::fl;
use crate::{
    SheprdWindow,
    config::WorkspaceGroups,
    reorder::{LIFT_DELAY, LIFT_DISTANCE, SETTLE_TIMEOUT, SLIDE, Slide, slot_for},
};
use gpui::{Context, Pixels, Point, Task};
use sheprd_client::workspaces::{WorkspaceMoveBlockParams, WorkspaceMoveParams, WorkspaceReorder};
use sheprd_session::{Keeper, Workspace};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    time::Instant,
};

use super::workspaces::visible_workspace_entries;

/// A press on a workspace row that may become a reorder.
pub(crate) struct WorkspaceDrag {
    boot: String,
    /// Who carries out the move: Herdr 1's daemon, or the app for the
    /// workspaces it keeps for Herdr 2, which are reordered among themselves.
    pub(super) keeper: Keeper,
    pub(super) workspace: String,
    origin: Point<Pixels>,
    pub(super) pointer: Point<Pixels>,
    pub(super) lifted: bool,
    /// The gap under the pointer, `None` over the carried unit's own place.
    pub(super) target: Option<Target>,
    /// The order the list had when the drag was dropped with a move sent,
    /// kept so the preview lasts exactly until the daemon's answer.
    dropped: Option<Vec<String>>,
    /// Each shifted row's slide, by workspace. Render reads and advances them,
    /// so they live behind a cell; they end with the drag.
    slides: RefCell<HashMap<String, Slide>>,
    /// Lifts the row once the press has rested, then ends a dropped preview
    /// the daemon never answered. Dropping the drag cancels it.
    _timer: Task<()>,
}

impl WorkspaceDrag {
    /// How far the lifted row has followed the pointer.
    pub(super) fn offset(&self) -> Pixels {
        self.pointer.y - self.origin.y
    }

    /// Where a row paints on its way to shift `to`, and whether it is still
    /// moving. A row starts from its resting place.
    pub(super) fn slide(&self, workspace: &str, to: f32, now: Instant) -> (f32, bool) {
        let mut slides = self.slides.borrow_mut();
        let slide = slides.entry(workspace.to_owned()).or_insert(Slide {
            from: 0.,
            to: 0.,
            start: now,
        });
        *slide = slide.toward(to, now, SLIDE);
        (slide.at(now, SLIDE), slide.progress(now, SLIDE) < 1.)
    }

    /// Records a carried row at the pointer, so it slides from there once
    /// dropped rather than from where it was picked up.
    pub(super) fn pin(&self, workspace: &str, at: f32, now: Instant) {
        self.slides.borrow_mut().insert(
            workspace.to_owned(),
            Slide {
                from: at,
                to: at,
                start: now,
            },
        );
    }

    /// Whether the lifted row still follows the pointer.
    pub(super) fn floating(&self) -> bool {
        self.lifted && self.dropped.is_none()
    }

    /// Whether the list should show the drop in place: while it floats, and
    /// after it is dropped until the daemon's order replaces the old one.
    pub(super) fn previewing(&self, workspaces: &[Workspace]) -> bool {
        self.lifted
            && self.dropped.as_ref().is_none_or(|order| {
                order
                    .iter()
                    .map(String::as_str)
                    .eq(workspaces.iter().map(|workspace| workspace.id.as_str()))
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) slot: usize,
    request: MoveBlock,
}

#[cfg(test)]
impl Target {
    pub(super) fn params(&self) -> serde_json::Value {
        self.request.params()
    }
}

/// Where a drop lands: `workspace_ids` land, in that order, before
/// `before`, or at the end of the list without one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MoveBlock {
    workspace_ids: Vec<String>,
    before: Option<String>,
}

impl MoveBlock {
    #[cfg(test)]
    fn params(&self) -> serde_json::Value {
        serde_json::json!({
            "workspace_ids": self.workspace_ids,
            "before_workspace_id": self.before,
        })
    }

    /// The request that makes this move against `workspaces`, the daemon's
    /// current order. A lone workspace goes as `workspace.move` when the
    /// daemon offers it (`single`), so it announces `workspace.moved` as the
    /// same drag in Herdr's TUI does. A group's members may sit apart in the
    /// daemon's order, which only `workspace.move_block` gathers in one step.
    fn reorder(&self, workspaces: &[Workspace], single: bool) -> WorkspaceReorder {
        if single && let [workspace_id] = self.workspace_ids.as_slice() {
            // The index counts the workspace still in place, so landing
            // before `before` is `before`'s own index, and last is the length.
            let insert_index = match &self.before {
                Some(before) => workspaces
                    .iter()
                    .position(|workspace| &workspace.id == before),
                None => Some(workspaces.len()),
            };
            if let Some(insert_index) = insert_index {
                return WorkspaceReorder::Move(WorkspaceMoveParams {
                    workspace_id: workspace_id.clone(),
                    insert_index,
                });
            }
        }
        WorkspaceReorder::MoveBlock(WorkspaceMoveBlockParams {
            workspace_ids: self.workspace_ids.clone(),
            before_workspace_id: self.before.clone(),
        })
    }
}

/// The units a drag reorders, in display order, and the one it carries. Each
/// unit lists workspace indices in the order the sidebar shows them.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    units: Vec<Vec<usize>>,
    dragged: usize,
    anchors: Vec<usize>,
    live_len: usize,
    /// Whether the units are one group's children rather than top-level rows.
    children: bool,
}

impl Plan {
    /// `None` when the pressed row has nowhere else to go.
    pub(super) fn new(
        workspaces: &[Workspace],
        live_len: usize,
        roots: &WorkspaceGroups,
        workspace: &str,
    ) -> Option<Self> {
        let pressed = workspaces[..live_len]
            .iter()
            .position(|w| w.id == workspace)?;
        let entries = visible_workspace_entries(workspaces, &Default::default(), roots);
        // Rows that fold stay in the carried block, even when currently hidden.
        // A repository may also have several main rows that all move together.
        let mut blocks: Vec<Vec<usize>> = Vec::new();
        let mut previous = None;
        for (index, child, group) in &entries {
            let same_repo = group.is_some() && previous == group.as_ref();
            if !child && !same_repo {
                blocks.push(Vec::new());
            }
            blocks.last_mut()?.push(*index);
            if !child {
                previous = group.as_ref();
            }
        }
        let block = blocks.iter().find(|rows| rows.contains(&pressed))?;
        let head = block[0];
        let tree = |i: usize| workspaces[i].worktree.as_ref();
        let linked = |i: usize| tree(i).is_some_and(|t| t.linked);
        // A later workspace on a shared main checkout sits under its
        // repository as a linked worktree does, among others like it.
        let shared = crate::shared_checkout::SharedCheckouts::of(workspaces);
        let child_row = |i: usize| linked(i) || shared.is_later(i);
        let folder_heads: HashSet<_> = entries
            .iter()
            .filter(|row| {
                row.2
                    .as_deref()
                    .is_some_and(|key| key.starts_with("folder:"))
            })
            .map(|row| row.0)
            .collect();
        let is_folder = folder_heads.contains(&head);
        let (units, anchors, children) = if pressed != head && child_row(pressed) {
            let repo = tree(pressed)?;
            let siblings: Vec<_> = block
                .iter()
                .copied()
                .filter(|&i| {
                    child_row(i)
                        && linked(i) == linked(pressed)
                        && tree(i).is_some_and(|t| t.key == repo.key)
                })
                .collect();
            (siblings.iter().map(|&i| vec![i]).collect(), siblings, true)
        } else if is_folder && pressed != head {
            let mut projects: Vec<Vec<usize>> = Vec::new();
            for &i in &block[1..] {
                if !child_row(i) {
                    projects.push(vec![i]);
                } else if let Some(project) = projects.last_mut() {
                    project.push(i);
                }
            }
            let anchors = projects.iter().map(|project| project[0]).collect();
            (projects, anchors, true)
        } else {
            // Ordinary repositories appear at their earliest member. A folder
            // appears at its own repository's position, independent of where
            // its child projects are in daemon order.
            let anchors = blocks
                .iter()
                .map(|rows| {
                    let first = rows[0];
                    if folder_heads.contains(&first) {
                        std::iter::once(first)
                            .chain(rows[1..].iter().copied().take_while(|&i| child_row(i)))
                            .min()
                            .unwrap_or(first)
                    } else {
                        rows.iter().copied().min().unwrap_or(first)
                    }
                })
                .collect();
            (blocks, anchors, false)
        };
        // Retained projects participate in the hierarchy and in its preview.
        // Only units with live anchors can receive a daemon move.
        let (units, anchors): (Vec<_>, Vec<_>) = units
            .into_iter()
            .zip(anchors)
            .filter(|(_, anchor)| *anchor < live_len)
            .unzip();
        let dragged = units.iter().position(|unit| unit.contains(&pressed))?;
        (units.len() > 1).then_some(Self {
            units,
            anchors,
            dragged,
            children,
            live_len,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.units.len()
    }

    pub(super) fn dragged(&self) -> usize {
        self.dragged
    }

    /// The unit a workspace belongs to, if this drag reorders it.
    pub(super) fn unit_of(&self, index: usize) -> Option<usize> {
        self.units.iter().position(|unit| unit.contains(&index))
    }

    /// The move that dropping into `slot`, the gap before unit `slot`, makes.
    /// `None` for the two gaps around the carried unit, which move nothing.
    pub(super) fn request(&self, workspaces: &[Workspace], slot: usize) -> Option<MoveBlock> {
        if slot == self.dragged || slot == self.dragged + 1 || slot > self.units.len() {
            return None;
        }
        let moved = &self.units[self.dragged];
        let id = |index: usize| workspaces[index].id.clone();
        // A group shows where its earliest member sits, so landing before a
        // unit means landing before that member.
        let before = match self.units.get(slot) {
            Some(_) => self.anchors.get(slot).copied(),
            // Past the last sibling, a child still has to stay ahead of what
            // follows its group; a top-level unit simply goes last.
            None if self.children => {
                let last = self
                    .units
                    .iter()
                    .enumerate()
                    .filter(|&(unit, _)| unit != self.dragged)
                    .map(|(index, _)| self.anchors[index])
                    .max()?;
                (last + 1..self.live_len).find(|index| !moved.contains(index))
            }
            None => None,
        };
        Some(MoveBlock {
            workspace_ids: moved
                .iter()
                .copied()
                .filter(|&i| i < self.live_len)
                .map(id)
                .collect(),
            before: before.map(id),
        })
    }
}

impl SheprdWindow {
    /// Arms a reorder for a left press on a row of the selected endpoint.
    pub(super) fn press_workspace(
        &mut self,
        workspace: &str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let sessions = self.sidebar_sessions(self.selected_endpoint, cx);
        let Some(session) = sessions
            .each()
            .find(|session| session.workspace(workspace).is_some())
        else {
            return;
        };
        let keeper = session
            .workspace(workspace)
            .map_or(Keeper::Herdr1, |workspace| workspace.keeper);
        let boot = match keeper {
            Keeper::Herdr1 => match &self.live.snapshot {
                Some(snapshot) if self.live.status.is_connected() => snapshot.boot_id.clone(),
                _ => return,
            },
            Keeper::App => String::new(),
        };
        if self.menu.page.is_some()
            || Plan::new(
                &session.workspaces,
                self.live_workspace_count(&session.workspaces, cx),
                &self.config.sidebar_style.workspace_groups,
                workspace,
            )
            .is_none()
        {
            return;
        }
        let lift = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LIFT_DELAY).await;
            let _ = this.update(cx, |this, cx| this.lift_workspace(cx));
        });
        self.workspace_drag = Some(WorkspaceDrag {
            boot,
            keeper,
            workspace: workspace.to_owned(),
            origin: position,
            pointer: position,
            lifted: false,
            target: None,
            dropped: None,
            slides: RefCell::default(),
            _timer: lift,
        });
    }

    fn lift_workspace(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = &mut self.workspace_drag
            && !drag.lifted
        {
            drag.lifted = true;
            // The resting pointer is carrying a row, not asking for its menu.
            self.hover = None;
            cx.notify();
        }
    }

    /// Follows the pointer. `target` resolves a lifted drag's gap from how far
    /// the card has moved, against the geometry the sidebar last laid out. Returns whether the move belongs to
    /// the drag, so the terminal and hover never see it.
    pub(super) fn move_workspace_drag(
        &mut self,
        position: Point<Pixels>,
        held: bool,
        target: impl FnOnce(Pixels) -> Option<Target>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(drag) = self.workspace_drag.as_mut().filter(|d| d.dropped.is_none()) else {
            return false;
        };
        // A release outside the window never reaches the sidebar.
        if !held {
            let lifted = drag.lifted;
            self.workspace_drag = None;
            cx.notify();
            return lifted;
        }
        drag.pointer = position;
        let moved = position - drag.origin;
        if !drag.lifted && f32::from(moved.x.abs().max(moved.y.abs())) > LIFT_DISTANCE {
            self.lift_workspace(cx);
        }
        let Some(drag) = self.workspace_drag.as_mut().filter(|drag| drag.lifted) else {
            return false;
        };
        drag.target = target(drag.offset());
        cx.notify();
        true
    }

    /// Ends the drag on release, sending its move if it was lifted over a gap.
    /// Returns whether it had lifted, in which case the release is not a click.
    pub(super) fn release_workspace_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mut drag) = self.workspace_drag.take() else {
            return false;
        };
        if !drag.floating() {
            return false;
        }
        cx.notify();
        let Some(target) = &drag.target else {
            return true;
        };
        if drag.keeper == Keeper::App {
            self.move_kept_workspaces(
                &target.request.workspace_ids,
                target.request.before.as_deref(),
                cx,
            );
            return true;
        }
        let connection = &self.endpoints[self.selected_endpoint].connection;
        let (Some(handle), Some(snapshot), Some(session)) =
            (&connection.handle, &self.live.snapshot, self.live.session())
        else {
            return true;
        };
        if snapshot.boot_id != drag.boot {
            return true;
        }
        let reorder = target
            .request
            .reorder(&session.workspaces, self.live.supports_workspace_move);
        match handle.reorder_workspaces(&drag.boot, &reorder) {
            Ok(_) => {
                drag.dropped = Some(
                    session
                        .workspaces
                        .iter()
                        .map(|workspace| workspace.id.clone())
                        .collect(),
                );
                drag._timer = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SETTLE_TIMEOUT).await;
                    let _ = this.update(cx, |this, cx| {
                        this.workspace_drag = None;
                        cx.notify();
                    });
                });
                self.workspace_drag = Some(drag);
            }
            Err(error) => {
                self.local_error = Some(fl!(
                    "sidebar-workspace-move-not-sent",
                    error = error.to_string()
                ));
            }
        }
        true
    }

    /// Moves `workspace` before `target`, or after it with `after`, as
    /// dropping its row there does: the same units, and the same move a drag
    /// of the window's own row sends, to whichever keeps the order. For a
    /// host's rows, which run the drag themselves. Only on the selected
    /// device, as a drag is; a target that is not one of the row's places
    /// (another group's worktree) moves nothing.
    pub(super) fn move_workspace_to(
        &mut self,
        workspace: &str,
        target: &str,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        if self.menu.page.is_some() {
            return;
        }
        let found = {
            let sessions = self.sidebar_sessions(self.selected_endpoint, cx);
            sessions
                .each()
                .find(|session| session.workspace(workspace).is_some())
                .and_then(|session| {
                    let keeper = session
                        .workspace(workspace)
                        .map_or(Keeper::Herdr1, |workspace| workspace.keeper);
                    landing(
                        &session.workspaces,
                        self.live_workspace_count(&session.workspaces, cx),
                        &self.config.sidebar_style.workspace_groups,
                        workspace,
                        target,
                        after,
                    )
                    .map(|request| (keeper, request))
                })
        };
        let Some((keeper, request)) = found else {
            return;
        };
        if keeper == Keeper::App {
            self.move_kept_workspaces(&request.workspace_ids, request.before.as_deref(), cx);
            return;
        }
        if !self.live.status.is_connected() {
            return;
        }
        let connection = &self.endpoints[self.selected_endpoint].connection;
        let (Some(handle), Some(snapshot), Some(session)) =
            (&connection.handle, &self.live.snapshot, self.live.session())
        else {
            return;
        };
        let reorder = request.reorder(&session.workspaces, self.live.supports_workspace_move);
        if let Err(error) = handle.reorder_workspaces(&snapshot.boot_id, &reorder) {
            self.local_error = Some(fl!(
                "sidebar-workspace-move-not-sent",
                error = error.to_string()
            ));
            cx.notify();
        }
    }

    /// Drops a lifted row where it came from. Returns whether one was lifted.
    pub(crate) fn cancel_workspace_drag(&mut self, cx: &mut Context<Self>) -> bool {
        if !self
            .workspace_drag
            .as_ref()
            .is_some_and(WorkspaceDrag::floating)
        {
            return false;
        }
        self.workspace_drag = None;
        cx.notify();
        true
    }
}

/// The move that dropping `workspace` before `target` (after it with
/// `after`) makes: `None` when `target` is not one of its places, or when it
/// would land where it is.
pub(super) fn landing(
    workspaces: &[Workspace],
    live_len: usize,
    roots: &WorkspaceGroups,
    workspace: &str,
    target: &str,
    after: bool,
) -> Option<MoveBlock> {
    let plan = Plan::new(workspaces, live_len, roots, workspace)?;
    let index = workspaces.iter().position(|w| w.id == target)?;
    let unit = plan.unit_of(index)?;
    plan.request(workspaces, unit + usize::from(after))
}

/// Resolves the pointer to a gap, from each unit's rows and the move for every
/// gap, all prepared by the render the pointer is over.
pub(super) fn resolve(
    rows: &[(usize, usize, Pixels)],
    requests: &[Option<MoveBlock>],
    dragged: usize,
    scroll: &gpui::ScrollHandle,
    lift: Pixels,
) -> Option<Target> {
    let len = requests.len().checked_sub(1)?;
    let offset = scroll.offset().y;
    let mut spans: Vec<Option<(Pixels, Pixels)>> = vec![None; len];
    // Rows sit where the preview shifted them; the gaps are measured where
    // they rest, or the list would chase its own preview.
    for &(unit, row, shift) in rows {
        let Some(bounds) = scroll.bounds_for_item(row) else {
            continue;
        };
        let (top, bottom) = (
            bounds.top() + offset - shift,
            bounds.bottom() + offset - shift,
        );
        let span = &mut spans[unit];
        *span = Some(span.map_or((top, bottom), |(t, b)| (t.min(top), b.max(bottom))));
    }
    let spans: Vec<_> = spans
        .iter()
        .map(|span| span.map(|(top, bottom)| (f32::from(top), f32::from(bottom))))
        .collect();
    let (top, bottom) = (*spans.get(dragged)?)?;
    let lift = f32::from(lift);
    let slot = slot_for(&spans, dragged, (top + lift, bottom + lift));
    let request = requests.get(slot)?.clone()?;
    Some(Target { slot, request })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
