//! Voice mode's waves: layered soft sine waves that drift over time and
//! swing with whoever is talking, as on the phone (`TalkWaves`).

use crate::motion;
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc, time::Instant};

/// One wave: how far it swings against the others, how many crests it
/// has, where it starts, how fast it drifts and which way, and how strong
/// it shows.
struct Layer {
    gain: f32,
    frequency: f32,
    phase: f32,
    speed: f32,
    opacity: f32,
}

const LAYERS: [Layer; 4] = [
    Layer {
        gain: 1.,
        frequency: 1.6,
        phase: 0.,
        speed: 2.2,
        opacity: 0.9,
    },
    Layer {
        gain: 0.75,
        frequency: 2.3,
        phase: 1.2,
        speed: -1.7,
        opacity: 0.55,
    },
    Layer {
        gain: 0.55,
        frequency: 3.1,
        phase: 2.4,
        speed: 2.9,
        opacity: 0.35,
    },
    Layer {
        gain: 0.4,
        frequency: 1.1,
        phase: 3.3,
        speed: -1.1,
        opacity: 0.25,
    },
];
/// Points along each wave.
const STEPS: usize = 160;
/// About how long the swing takes to follow a change, in seconds.
const EASE: f32 = 0.12;
const LINE: f32 = 3.;

/// The points of `layer` across a box of `width` by `height` at `time`
/// seconds, swinging `amplitude` (0 to 1) of the way to its edges. Both
/// ends rest on the middle line.
fn points(
    layer: &Layer,
    width: f32,
    height: f32,
    amplitude: f32,
    time: f32,
) -> impl Iterator<Item = (f32, f32)> + '_ {
    let mid = height / 2.;
    (0..=STEPS).map(move |step| {
        let t = step as f32 / STEPS as f32;
        let envelope = (t * std::f32::consts::PI).sin();
        let angle = t * std::f32::consts::TAU * layer.frequency + layer.phase + time * layer.speed;
        let swing = mid * 0.85 * layer.gain * envelope * amplitude;
        (width * t, mid + angle.sin() * swing)
    })
}

#[derive(Clone, Copy)]
struct State {
    /// When the waves began drifting, on the animation clock.
    start: Instant,
    shown: f32,
    at: Instant,
}

/// The waves' clock and the swing they show, eased toward the one asked
/// for from frame to frame.
#[derive(Clone)]
pub(super) struct Waves(Rc<Cell<State>>);

impl Default for Waves {
    fn default() -> Self {
        let now = motion::now();
        Self(Rc::new(Cell::new(State {
            start: now,
            shown: 0.,
            at: now,
        })))
    }
}

impl Waves {
    /// The swing to draw at `now`, moved toward `target`, and the seconds
    /// the waves have drifted.
    fn step(&self, target: f32, now: Instant) -> (f32, f32) {
        let mut state = self.0.get();
        let elapsed = now.saturating_duration_since(state.at).as_secs_f32();
        let k = (elapsed / EASE).min(1.);
        state.shown += (target - state.shown) * k;
        state.at = now;
        self.0.set(state);
        let time = now.saturating_duration_since(state.start).as_secs_f32();
        (state.shown, time)
    }

    /// The waves in `tint`, swinging toward `target`. `moving` asks for
    /// the next frame while they show; without it they hold still at the
    /// swing asked for.
    pub(super) fn element(&self, tint: u32, target: f32, moving: bool) -> impl IntoElement {
        let waves = self.clone();
        let color = Hsla::from(rgb(tint));
        canvas(
            move |_, window, _| {
                if !moving {
                    return (target, 0.);
                }
                window.request_animation_frame();
                waves.step(target, motion::now())
            },
            move |bounds, (amplitude, time), window, _| {
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                for layer in &LAYERS {
                    let mut path = PathBuilder::stroke(px(LINE));
                    for (index, (x, y)) in points(layer, width, height, amplitude, time).enumerate()
                    {
                        let at = point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                        if index == 0 {
                            path.move_to(at);
                        } else {
                            path.line_to(at);
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color.opacity(layer.opacity));
                    }
                }
            },
        )
        .w_full()
        .h_full()
    }
}

#[cfg(test)]
mod tests {
    use super::{LAYERS, STEPS, Waves, points};
    use std::time::Duration;

    #[test]
    fn the_waves_rest_on_the_middle_at_their_ends_and_stay_inside() {
        for layer in &LAYERS {
            let points: Vec<_> = points(layer, 400., 200., 1., 3.7).collect();
            assert_eq!(points.len(), STEPS + 1);
            let (first, last) = (points[0], points[STEPS]);
            assert!((first.1 - 100.).abs() < 1e-3 && first.0 == 0.);
            assert!((last.1 - 100.).abs() < 1e-3 && (last.0 - 400.).abs() < 1e-3);
            assert!(points.iter().all(|(_, y)| (15. ..=185.).contains(y)));
        }
        // Silent, they are a line.
        assert!(points(&LAYERS[0], 400., 200., 0., 1.).all(|(_, y)| (y - 100.).abs() < 1e-3));
    }

    #[test]
    fn the_swing_eases_toward_what_is_asked() {
        let waves = Waves::default();
        let start = waves.0.get().at;
        let (half, _) = waves.step(1., start + Duration::from_millis(60));
        assert!(half > 0.4 && half < 0.6, "{half}");
        let (full, time) = waves.step(1., start + Duration::from_secs(1));
        assert!((full - 1.).abs() < 1e-6);
        assert!((time - 1.).abs() < 1e-3);
    }
}
