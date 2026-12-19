//! Shared iOS / Android multi-touch recognizer. Points are local logical units (pt/dp).
//! No touch coordinates or OS-specific event fields leave the controller.

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Scroll = 1,
    Magnify,
    Rotate,
    SmartMagnify,
    Lookup,
    Back,
    Forward,
    Notifications,
    MissionControl,
    AppWindows,
    LeftSpace,
    RightSpace,
    Desktop,
    Apps,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct Packet(pub Kind, pub u8, pub i16, pub i16);

// Mobile ABI, see screenbridge_mobile.h. Drag and right-click use the platform's
// existing cursor coordinates, sensitivity and button handling.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Reply {
    None,
    WaitForDoubleTap,
    Haptic,
    Drag,
    RightClick,
}

const BEGIN: u8 = 0;
const MOVE: u8 = 1;
const END: u8 = 2;
const CANCEL: u8 = 3;
const FLUSH: u8 = 4;
const NATURAL: u8 = 1;
const DRAG: u8 = 2;
const PAGES: u8 = 4;

#[derive(Clone, Copy, Default)]
struct Shape {
    n: usize,
    x: f32,
    y: f32,
    span: f32,
    angle: f32,
    edge: bool,
}

impl Shape {
    fn from_points(points: &[f32], width: f32) -> Option<Self> {
        if !matches!(points.len(), 4 | 6 | 8)
            || !width.is_finite()
            || width <= 0.
            || points.iter().any(|v| !v.is_finite() || v.abs() > 100_000.)
        {
            return None;
        }
        let n = points.len() / 2;
        let mut s = Self {
            n,
            ..Self::default()
        };
        for p in points.chunks_exact(2) {
            s.x += p[0] / n as f32;
            s.y += p[1] / n as f32;
        }
        // Twice the mean radius equals finger distance for two contacts.
        for p in points.chunks_exact(2) {
            s.span += 2. * (p[0] - s.x).hypot(p[1] - s.y) / n as f32;
        }
        if n == 2 {
            s.angle = (points[3] - points[1])
                .atan2(points[2] - points[0])
                .to_degrees();
            s.edge = points[0].max(points[2]) >= width - 36. && s.x >= width - 84.;
        }
        Some(s)
    }

    // Treat the line through two fingers as undirected. Touch index changes
    // and the atan2 branch cut must not generate a half-turn.
    fn rotation_from(self, previous: Self) -> f32 {
        (previous.angle - self.angle + 90.).rem_euclid(180.) - 90.
    }

    fn distance(self, previous: Self) -> f32 {
        (self.x - previous.x).hypot(self.y - previous.y)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Intent {
    #[default]
    Pending,
    Continuous(Kind),
    Horizontal,
    Drag,
    Blocked,
}

#[derive(Default)]
struct Sequence {
    start: Shape,
    last: Shape,
    since: u64,
    flags: u8,
    intent: Intent,
    tap: bool,
    second: bool,
    rest: (f32, f32),
}

impl Sequence {
    fn update(&mut self, s: Shape, send: &mut impl FnMut(Packet)) -> Reply {
        let a = self.start;
        let dx = s.x - a.x;
        let dy = s.y - a.y;
        let travel = s.distance(a);
        let pinch = (s.span - a.span).abs();
        let turn = s.rotation_from(a).abs();
        let arc = turn.to_radians() * a.span;
        if travel > 9. || pinch > 12. || (s.n == 2 && arc > 12.) {
            self.tap = false;
        }
        if self.intent == Intent::Pending {
            if s.n == 3 && self.flags & DRAG != 0 && travel >= 9. {
                self.intent = Intent::Drag;
            } else if s.n == 2 {
                self.intent =
                    if a.span >= 30. && turn >= 7. && arc >= 12. && arc > pinch && arc > travel {
                        Intent::Continuous(Kind::Rotate)
                    } else if pinch >= 12. && pinch >= travel * 0.85 && pinch >= arc {
                        Intent::Continuous(Kind::Magnify)
                    } else if travel >= 9. && travel > pinch && travel > arc * 0.65 {
                        if (a.edge && dx < 0. || self.flags & PAGES != 0)
                            && dx.abs() > dy.abs() * 1.6
                        {
                            Intent::Horizontal
                        } else {
                            Intent::Continuous(Kind::Scroll)
                        }
                    } else {
                        Intent::Pending
                    };
            }
            if let Intent::Continuous(kind) = self.intent {
                send(Packet(kind, 1, 0, 0));
            }
        }
        let prev = self.last;
        self.last = s;
        let kind = match self.intent {
            Intent::Continuous(k) => k,
            Intent::Drag => return Reply::Drag,
            _ => return Reply::None,
        };
        let (x, y) = match kind {
            Kind::Scroll => {
                let gain = if self.flags & NATURAL != 0 { 1.2 } else { -1.2 };
                self.rest.0 += (s.x - prev.x) * gain;
                self.rest.1 += (s.y - prev.y) * gain;
                let x = self.rest.0.round().clamp(-1024., 1024.);
                let y = self.rest.1.round().clamp(-1024., 1024.);
                self.rest = (self.rest.0 - x, self.rest.1 - y);
                (x as i16, y as i16)
            }
            Kind::Magnify => {
                let delta = (s.span - prev.span) / prev.span.max(40.);
                ((delta * 10000.).round().clamp(-4000., 4000.) as i16, 0)
            }
            Kind::Rotate => (
                (s.rotation_from(prev) * 100.).round().clamp(-4500., 4500.) as i16,
                0,
            ),
            _ => return Reply::None,
        };
        if x != 0 || y != 0 {
            send(Packet(kind, 2, x, y));
        }
        Reply::None
    }

    fn swipe(&self) -> Option<Kind> {
        let a = self.start;
        let dx = self.last.x - a.x;
        let dy = self.last.y - a.y;
        let spread = self.last.span - a.span;
        if a.n == 4 && spread.abs() >= 36. && spread.abs() > dx.hypot(dy) * 0.85 {
            return Some(if spread > 0. {
                Kind::Desktop
            } else {
                Kind::Apps
            });
        }
        if a.n == 3 && self.flags & DRAG != 0 {
            return None;
        }
        if dx.abs() >= 48. && dx.abs() > dy.abs() * 1.45 {
            if a.n == 2 {
                if a.edge && dx < 0. {
                    return Some(Kind::Notifications);
                }
                if self.flags & PAGES == 0 || self.intent != Intent::Horizontal {
                    return None;
                }
                return Some(if dx > 0. { Kind::Back } else { Kind::Forward });
            }
            return Some(if dx > 0. {
                Kind::LeftSpace
            } else {
                Kind::RightSpace
            });
        }
        if a.n >= 3 && dy.abs() >= 48. && dy.abs() > dx.abs() * 1.45 {
            return Some(if dy < 0. {
                Kind::MissionControl
            } else {
                Kind::AppWindows
            });
        }
        None
    }
}

#[derive(Default)]
pub(crate) struct Trackpad {
    current: Option<Sequence>,
    pending_tap: Option<(Shape, u64)>,
}

impl Trackpad {
    pub(crate) fn input(
        &mut self,
        action: u8,
        points: &[f32],
        width: f32,
        flags: u8,
        now: u64,
        mut send: impl FnMut(Packet),
    ) -> Reply {
        match action {
            FLUSH => {
                if self.pending_tap.take().is_some() {
                    return Reply::RightClick;
                }
            }
            END => {
                let Some(seq) = self.current.take() else {
                    return Reply::None;
                };
                match seq.intent {
                    Intent::Continuous(kind) => send(Packet(kind, 4, 0, 0)),
                    Intent::Drag | Intent::Blocked => (),
                    _ => {
                        let kind = if seq.tap && now.saturating_sub(seq.since) <= 260 {
                            match seq.start.n {
                                2 if seq.second => Some(Kind::SmartMagnify),
                                2 => {
                                    self.pending_tap = Some((seq.start, now));
                                    return Reply::WaitForDoubleTap;
                                }
                                3 => Some(Kind::Lookup),
                                _ => None,
                            }
                        } else {
                            seq.swipe()
                        };
                        if let Some(kind) = kind {
                            send(Packet(kind, 0, 0, 0));
                            return Reply::Haptic;
                        }
                    }
                }
            }
            BEGIN | MOVE => {
                let Some(s) = Shape::from_points(points, width) else {
                    return self.cancel(send);
                };
                if action == BEGIN {
                    let second = self.pending_tap.take().is_some_and(|(first, t)| {
                        s.n == 2 && now.saturating_sub(t) <= 300 && s.distance(first) < 65.
                    });
                    self.cancel(&mut send);
                    self.current = Some(Sequence {
                        start: s,
                        last: s,
                        since: now,
                        flags,
                        tap: true,
                        second,
                        ..Sequence::default()
                    });
                } else if let Some(seq) = self.current.as_mut() {
                    if s.n == seq.start.n {
                        return seq.update(s, &mut send);
                    }
                    // Additional fingers may arrive one at a time. Rebase only before
                    // recognition. Never emit a second action after a committed one.
                    if let Intent::Continuous(kind) = seq.intent {
                        send(Packet(kind, 8, 0, 0));
                    }
                    if seq.intent != Intent::Pending || s.n < seq.start.n {
                        seq.intent = Intent::Blocked;
                    }
                    seq.start = s;
                    seq.last = s;
                    seq.second = false;
                }
            }
            CANCEL => return self.cancel(send),
            _ => return self.cancel(send),
        }
        Reply::None
    }

    fn cancel(&mut self, mut send: impl FnMut(Packet)) -> Reply {
        self.pending_tap = None;
        if let Some(Sequence {
            intent: Intent::Continuous(kind),
            ..
        }) = self.current.take()
        {
            send(Packet(kind, 8, 0, 0));
        }
        Reply::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    const TWO: &[f32] = &[50., 100., 150., 100.];
    const THREE: &[f32] = &[50., 100., 150., 100., 100., 50.];
    const FOUR: &[f32] = &[50., 100., 150., 100., 100., 50., 100., 150.];

    #[derive(Default)]
    struct Trace {
        pad: Trackpad,
        sent: Vec<Packet>,
        now: u64,
        flags: u8,
    }

    impl Trace {
        fn step(&mut self, action: u8, xy: &[f32]) -> Reply {
            self.now += 16;
            self.pad.input(action, xy, 390., self.flags, self.now, |p| {
                self.sent.push(p)
            })
        }
        fn tap(&mut self, points: &[f32]) -> Reply {
            self.step(BEGIN, points);
            self.step(END, &[])
        }
    }

    fn translated(points: &[f32], dx: f32, dy: f32) -> Vec<f32> {
        points
            .iter()
            .enumerate()
            .map(|(i, x)| x + if i % 2 == 0 { dx } else { dy })
            .collect()
    }

    #[test]
    fn continuous_gestures_preserve_sign_lock_intent_and_end_once() {
        for (xy, kind, x, y) in [
            ([50., 80., 150., 80.], Scroll, 0, -24),
            ([80., 100., 180., 100.], Scroll, 36, 0),
            ([40., 100., 160., 100.], Magnify, 2000, 0),
            ([60., 100., 140., 100.], Magnify, -2000, 0),
            ([60., 70., 140., 130.], Rotate, -3687, 0),
            ([60., 130., 140., 70.], Rotate, 3687, 0),
        ] {
            let mut t = Trace {
                flags: NATURAL,
                ..Trace::default()
            };
            t.step(BEGIN, TWO);
            t.step(MOVE, &xy);
            assert_eq!(t.sent, [Packet(kind, 1, 0, 0), Packet(kind, 2, x, y)]);
            t.step(MOVE, &[10., 20., 190., 160.]);
            t.step(END, &[]);
            t.step(END, &[]);
            assert!(t.sent.iter().all(|p| p.0 == kind));
            assert_eq!(t.sent.last(), Some(&Packet(kind, 4, 0, 0)));
        }
    }

    #[test]
    fn reorder_does_not_rotate_and_cancel_never_clicks() {
        let mut t = Trace::default();
        t.step(BEGIN, TWO);
        t.step(MOVE, &[150., 99., 50., 101.]);
        assert!(t.sent.is_empty());
        t.step(MOVE, &[150., 120., 50., 120.]);
        t.step(CANCEL, &[]);
        assert_eq!(
            t.sent,
            [
                Packet(Scroll, 1, 0, 0),
                Packet(Scroll, 2, 0, -24),
                Packet(Scroll, 8, 0, 0)
            ]
        );
        assert_eq!(t.step(END, &[]), Reply::None);
        assert_eq!(t.step(FLUSH, &[]), Reply::None);
    }

    #[test]
    fn taps_are_exclusive_and_cancellable() {
        let mut t = Trace::default();
        assert_eq!(t.tap(TWO), Reply::WaitForDoubleTap);
        assert_eq!(t.step(FLUSH, &[]), Reply::RightClick);
        assert_eq!(t.step(FLUSH, &[]), Reply::None);
        t.tap(TWO);
        t.step(CANCEL, &[]);
        assert_eq!(t.step(FLUSH, &[]), Reply::None);
        t.tap(TWO);
        assert_eq!(t.tap(TWO), Reply::Haptic);
        assert_eq!(t.step(FLUSH, &[]), Reply::None);
        assert_eq!(t.tap(THREE), Reply::Haptic);
        t.step(BEGIN, TWO);
        t.now += 500;
        assert_eq!(t.step(END, &[]), Reply::None);
        assert_eq!(
            t.sent,
            [Packet(SmartMagnify, 0, 0, 0), Packet(Lookup, 0, 0, 0)]
        );
    }

    #[test]
    fn discrete_actions_fire_only_on_lift() {
        for (points, dx, dy, kind) in [
            (THREE, 0., -70., MissionControl),
            (THREE, 0., 70., AppWindows),
            (FOUR, 60., 0., LeftSpace),
            (FOUR, -60., 0., RightSpace),
            (TWO, 60., 0., Back),
            (TWO, -60., 0., Forward),
            (&[310., 40., 378., 120.], -60., 0., Notifications),
        ] {
            let mut t = Trace {
                flags: PAGES,
                ..Trace::default()
            };
            t.step(BEGIN, points);
            t.step(MOVE, &translated(points, dx, dy));
            t.step(MOVE, &translated(points, dx * 2., dy * 2.));
            assert!(t.sent.is_empty());
            t.step(END, &[]);
            assert_eq!(t.sent, [Packet(kind, 0, 0, 0)]);
        }
        for (k, kind) in [(0.5, Apps), (1.6, Desktop)] {
            let mut t = Trace::default();
            t.step(BEGIN, TWO);
            t.step(MOVE, THREE);
            t.step(MOVE, FOUR);
            t.step(
                MOVE,
                &FOUR
                    .iter()
                    .map(|v| (v - 100.) * k + 100.)
                    .collect::<Vec<_>>(),
            );
            t.step(END, &[]);
            assert_eq!(t.sent, [Packet(kind, 0, 0, 0)]);
        }
    }

    #[test]
    fn drag_does_not_switch_spaces_or_click() {
        let mut t = Trace {
            flags: DRAG,
            ..Trace::default()
        };
        t.step(BEGIN, TWO);
        t.step(MOVE, THREE);
        assert_eq!(t.step(MOVE, &translated(THREE, 70., 0.)), Reply::Drag);
        assert_eq!(t.step(END, &[]), Reply::None);
        t.step(BEGIN, THREE);
        t.step(MOVE, &translated(THREE, 0., -70.));
        t.step(CANCEL, &[]);
        assert!(t.sent.is_empty());
    }

    #[test]
    fn interrupt_with_extra_fingers_or_malformed_frame() {
        for next in [THREE, &[0.; 10], &[f32::NAN; 4], &[]] {
            let mut t = Trace::default();
            t.step(BEGIN, TWO);
            t.step(MOVE, &translated(TWO, 0., 60.));
            t.step(MOVE, next);
            t.step(MOVE, &translated(THREE, 0., 80.));
            t.step(END, &[]);
            assert_eq!(t.sent.len(), 3);
            assert_eq!(t.sent.last(), Some(&Packet(Scroll, 8, 0, 0)));
        }
    }
}
