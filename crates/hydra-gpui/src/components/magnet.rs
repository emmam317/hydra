//! The sidebar's magnetic hover: the item under the pointer lifts toward the
//! viewer, leans after the pointer and drops a shadow; it settles back when
//! the pointer leaves. Neighbours never move (layout ignores the transform).
//!
//! The pointer is read against the item's resting box, so an item that slides
//! out from under it doesn't flicker between its two places.
//!
//! GPUI draws 2D transforms, so the CSS 3D pose (`perspective`,
//! `translate3d`, `rotateY`, `rotateX`) is projected around the item's
//! center; a faint light on the nearer edge stands for the lean's depth.

use std::time::Instant;

use gpui::{
    App, Div, ElementId, ElementTransform, InteractiveElement, IntoElement, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, point,
    prelude::FluentBuilder, px,
};

use crate::theme::{self, Tween, black, white};

const DURATION_MS: f32 = 360.0;
/// How strongly the lean reads as depth, px.
const PERSPECTIVE: f32 = 800.0;

/// The pose under a centered pointer.
const BASE_X: f32 = 17.0;
const BASE_Y: f32 = -3.0;
const BASE_Z: f32 = 55.0;
const BASE_ROTATE_Y: f32 = -7.0;

/// What the pointer adds from one edge of the item to the other.
const POINTER_X: f32 = 10.0;
const POINTER_Y: f32 = 7.0;
const POINTER_ROTATE_Y: f32 = 14.0;
const POINTER_ROTATE_X: f32 = -12.0;

const SHADOW_X: f32 = -13.0;
const SHADOW_Y: f32 = 17.0;
const SHADOW_BLUR: f32 = 25.0;
const SHADOW_ALPHA: f32 = 0.6;

/// The light on the nearer edge at the strongest lean.
const LIGHT_ALPHA: f32 = 0.10;

/// Items narrower than this move less, down to `MIN_STRENGTH` (an icon
/// button would otherwise leave the pointer behind).
const FULL_WIDTH: f32 = 160.0;
const MIN_STRENGTH: f32 = 0.12;

/// How far past its resting right edge a lifted row may reach, px: short of
/// the game list's scrollbar.
const RIGHT_ROOM: f32 = 3.0;

/// The room what clips the items leaves around them (for their shadows), px.
pub const SPILL: f32 = 44.0;

/// Pointer positions are rounded to this fraction of the item.
const STEPS: f32 = 128.0;

fn magnetic_ease(t: f32) -> f32 {
    theme::cubic_bezier(0.2, 0.75, 0.2, 1.0, t)
}

struct Magnet {
    /// The pointer in the item, -0.5 to 0.5 on each axis (None: elsewhere).
    pointer: Option<(f32, f32)>,
    enabled: bool,
    /// The resting box's width, px (0 until the pointer first enters).
    width: f32,
    lift: Tween,
    x: Tween,
    y: Tween,
}

impl Magnet {
    fn retarget(&mut self) {
        let (lift, x, y) = match self.pointer.filter(|_| self.enabled) {
            Some((x, y)) => (1.0, x, y),
            None => (0.0, 0.0, 0.0),
        };
        let now = Instant::now();
        let still = theme::reduced_motion();
        for (tween, to) in [(&mut self.lift, lift), (&mut self.x, x), (&mut self.y, y)] {
            if still {
                tween.jump(to);
            } else {
                tween.set(to, now);
            }
        }
    }
}

fn strength(width: f32) -> f32 {
    (width / FULL_WIDTH).clamp(MIN_STRENGTH, 1.0)
}

/// How much narrower a fully lifted row is laid out, px, so that the slide
/// and the growth keep its right edge in the sidebar wherever the pointer is.
fn narrowing(width: f32) -> f32 {
    if width < FULL_WIDTH {
        return 0.0;
    }
    let scale = PERSPECTIVE / (PERSPECTIVE - BASE_Z);
    let slide = (BASE_X + POINTER_X / 2.0) * scale;
    // the row grows around its center, half of it to the right
    let fits = (width + RIGHT_ROOM - slide) / ((1.0 + scale) / 2.0);
    (width - fits).max(0.0)
}

/// The lean around the vertical axis, in degrees.
fn rotate_y(lift: f32, x: f32) -> f32 {
    lift * BASE_ROTATE_Y + x * POINTER_ROTATE_Y
}

/// The CSS 3D pose as the 2D transform it looks like at the item's center.
fn pose(lift: f32, x: f32, y: f32, strength: f32) -> ElementTransform {
    let (sin_y, cos_y) = rotate_y(lift, x).to_radians().sin_cos();
    let (sin_x, cos_x) = (y * POINTER_ROTATE_X).to_radians().sin_cos();
    let tx = (lift * BASE_X + x * POINTER_X) * strength;
    let ty = (lift * BASE_Y + y * POINTER_Y) * strength;
    let distance = PERSPECTIVE - lift * BASE_Z;
    let scale = PERSPECTIVE / distance;
    let pull = scale / distance;
    ElementTransform {
        linear: [
            [
                scale * cos_y - tx * pull * sin_y,
                scale * sin_x * sin_y + tx * pull * sin_x * cos_y,
            ],
            [
                -ty * pull * sin_y,
                scale * cos_x + ty * pull * sin_x * cos_y,
            ],
        ],
        translation: point(px(tx * scale), px(ty * scale)),
        ..ElementTransform::default()
    }
}

/// `content` with the magnetic hover, in a box that keeps its place in the
/// layout (style that box for the item's position and size). `radius` rounds
/// the shadow; `enabled: false` lets the item rest.
pub fn magnetic(
    id: impl Into<SharedString>,
    content: impl IntoElement,
    radius: f32,
    enabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let state = window.use_keyed_state(ElementId::Name(id.clone()), cx, |_, _| Magnet {
        pointer: None,
        enabled,
        width: 0.0,
        lift: Tween::new(0.0, DURATION_MS, magnetic_ease),
        x: Tween::new(0.0, DURATION_MS, magnetic_ease),
        y: Tween::new(0.0, DURATION_MS, magnetic_ease),
    });
    let now = Instant::now();
    let (lift, x, y, width, running) = state.update(cx, |m, _| {
        if m.enabled != enabled {
            m.enabled = enabled;
            m.retarget();
        }
        (
            m.lift.value(now),
            m.x.value(now),
            m.y.value(now),
            m.width,
            m.lift.running(now) || m.x.running(now) || m.y.running(now),
        )
    });
    if running {
        window.request_animation_frame();
        crate::shell::animating();
    }
    let strength = strength(width);
    let raised = lift > 0.001 || x != 0.0 || y != 0.0;
    let lean = rotate_y(lift, x);
    let light = LIGHT_ALPHA * lift * (lean.abs() / -(BASE_ROTATE_Y * 2.0)).min(1.0);
    div()
        .id(ElementId::Name(format!("{id}-sensor").into()))
        .relative()
        .when(raised, |d| d.pr(px(narrowing(width) * lift)))
        .on_hover_region(
            |pointer, bounds| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                if w <= 0.0 || h <= 0.0 {
                    return None;
                }
                let along = |at: f32, length: f32| {
                    let part = (at / length - 0.5).clamp(-0.5, 0.5);
                    (part * STEPS).round() / STEPS
                };
                Some((
                    along(f32::from(pointer.x - bounds.origin.x), w),
                    along(f32::from(pointer.y - bounds.origin.y), h),
                    w,
                ))
            },
            move |at: &Option<(f32, f32, f32)>, _, cx| {
                state.update(cx, |m, cx| {
                    if let Some((_, _, width)) = at {
                        m.width = *width;
                    }
                    m.pointer = at.map(|(x, y, _)| (x, y));
                    m.retarget();
                    cx.notify();
                });
            },
        )
        .child(
            div()
                .relative()
                .size_full()
                .rounded(px(radius))
                .when(raised, |d| {
                    d.transform(pose(lift, x, y, strength)).shadow(vec![
                        gpui::BoxShadow::new(
                            px(SHADOW_X * lift * strength),
                            px(SHADOW_Y * lift * strength),
                            black(SHADOW_ALPHA * lift),
                        )
                        .blur_radius(px(SHADOW_BLUR * lift * strength)),
                    ])
                })
                .child(content)
                .when(light > 0.001, |d| {
                    // leaning left, the right edge is the nearer one
                    let (left, right) = if lean < 0.0 {
                        (0.0, light)
                    } else {
                        (light, 0.0)
                    };
                    d.child(div().absolute().inset_0().rounded(px(radius)).bg(
                        gpui::linear_gradient(
                            90.0,
                            gpui::linear_color_stop(white(left), 0.0),
                            gpui::linear_color_stop(white(right), 1.0),
                        ),
                    ))
                }),
        )
}
