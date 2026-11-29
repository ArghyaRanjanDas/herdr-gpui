//! The `scroll-diagrams` and `scroll-code` cases: a long chat whose turns
//! each hold three diagram fences, drawn as diagrams or, with `scroll-code`,
//! the same fences as plain code blocks to compare with. The chat is scrolled
//! from its end to its top and back, a step a frame, and each frame's build,
//! layout, and paint is timed and summed up on stderr.

use super::{PANE, SheprdWindow};
use anyhow::Result;
use gpui::{AnyWindowHandle, AsyncApp, WindowHandle, px};
use sheprd_chat_protocol::{Entry, EntryId, EntryKind};
use std::time::{Duration, Instant};

/// Turns in the chat; each has three fences.
const TURNS: u64 = 30;
/// How far each frame scrolls.
const STEP: f32 = 40.;
/// Frames a pass may take, should the list never come to rest.
const MAX_FRAMES: usize = 5_000;

/// Each turn's fences name their turn, so no two charts share a layout.
pub(super) fn entries(diagrams: bool) -> Vec<Entry> {
    let (flow, dot) = if diagrams {
        ("mermaid", "dot")
    } else {
        ("text", "text")
    };
    (0..TURNS)
        .flat_map(|turn| {
            let user = Entry {
                id: EntryId(turn * 2 + 1),
                kind: EntryKind::User {
                    guest: None,
                    text: format!("Show step {turn} as diagrams."), // i18n: data
                    files: 0,
                    note: None,
                },
            };
            let text = format!(
                "Step {turn}:\n\n```{flow}\nflowchart LR\n  A{turn}[Prompt {turn}] --> B{turn}{{Tools?}}\n  B{turn} -->|yes| C{turn}[Run tool]\n  C{turn} --> D{turn}[Read result]\n  D{turn} --> B{turn}\n  B{turn} -->|no| E{turn}[Answer {turn}]\n```\n\n```{flow}\nsequenceDiagram\n  participant S as Sheprd {turn}\n  participant A as Agent\n  S->>A: prompt {turn}\n  A-->>S: answer {turn}\n```\n\n```{dot}\ndigraph {{\n  rankdir=LR\n  gpui{turn} -> client{turn} -> protocol{turn}\n  gpui{turn} -> diagram{turn}\n}}\n```\n" // i18n: data
            );
            let agent = Entry {
                id: EntryId(turn * 2 + 2),
                kind: EntryKind::Agent { text },
            };
            [user, agent]
        })
        .collect()
}

/// Scrolls from the end the chat opens at up to its top, where each
/// diagram shows for the first time, then back down, timing each frame.
pub(super) async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    let timer = cx.background_executor().clone();
    handle.update(cx, |view, _, _| {
        if let Some(pane) = view.chats.pane(PANE) {
            pane.glide.user_scrolled();
        }
    })?;
    let passes = [("up (first sight)", false), ("down (seen)", true)]; // i18n: data
    for (pass, down) in passes {
        let mut frames = Vec::new();
        let mut last = None;
        let mut still = 0;
        // The list clamps a scroll as it lays out, so whether it moved is
        // told by where each drawn frame left it.
        while still < 3 && frames.len() < MAX_FRAMES {
            handle.update(cx, |view, _, _| {
                if let Some(pane) = view.chats.pane(PANE) {
                    pane.list.scroll_by(px(if down { STEP } else { -STEP }));
                }
            })?;
            let took = AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
                let start = Instant::now();
                window.refresh();
                window.draw(cx).clear(cx);
                start.elapsed()
            })?;
            frames.push(took);
            let at = handle.update(cx, |view, _, _| {
                view.chats
                    .pane(PANE)
                    .map(|pane| pane.list.logical_scroll_top())
            })?;
            still = if at == last { still + 1 } else { 0 };
            last = at;
            timer.timer(Duration::from_millis(4)).await;
        }
        report(pass, &mut frames);
    }
    Ok(())
}

fn report(pass: &str, frames: &mut [Duration]) {
    frames.sort_unstable();
    let at = |fraction: f64| {
        frames
            .get(((frames.len() as f64 - 1.) * fraction).round() as usize)
            .map_or(0., |frame| frame.as_secs_f64() * 1000.)
    };
    let over = frames
        .iter()
        .filter(|frame| frame.as_secs_f64() * 1000. > 16.7)
        .count();
    eprintln!(
        "RICH CHAT SCROLL {pass}: {} frames, median {:.2} ms, p95 {:.2} ms, max {:.2} ms, over 16.7 ms: {over}",
        frames.len(),
        at(0.5),
        at(0.95),
        at(1.),
    );
}
