//! The cursor pet (oneko): a small ember cat that chases the mouse over
//! Discord's window, sits when it catches up, washes and falls asleep.
//!
//! Drawn with shapes, no sprite sheet, on the background layer, so it never
//! takes the mouse. It steps ten times a second while it moves and wakes
//! the overlay only every half second once asleep.

use std::time::{Duration, Instant};

use ashcord_ui::protocol::Pet;
use eframe::egui::{self, Color32, LayerId, Order, Pos2, Shape, Stroke, pos2, vec2};

const STEP: Duration = Duration::from_millis(100);
/// Closer than this, the cat has caught the cursor.
const NEAR: f32 = 40.0;
/// Steps of sitting before it washes, and before it sleeps.
const WASH_AFTER: u32 = 20;
const WASH_FOR: u32 = 8;
const SLEEP_AFTER: u32 = 50;
/// Steps it stays alert after noticing the cursor move away.
const ALERT_FOR: u32 = 2;

const FUR: Color32 = Color32::from_rgb(0xE8, 0x6A, 0x33);
const DARK: Color32 = Color32::from_rgb(0x5A, 0x22, 0x10);
const LIGHT: Color32 = Color32::from_rgb(0xFF, 0xD9, 0xC2);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mood {
    Sitting { steps: u32 },
    Alert { steps: u32 },
    Running { facing_left: bool },
    Asleep,
}

pub struct Cat {
    pub pos: Pos2,
    pub mood: Mood,
    frame: u32,
    speed: f32,
    size: f32,
    next: Instant,
}

impl Cat {
    pub fn new(pet: &Pet, at: Pos2) -> Cat {
        Cat {
            pos: at,
            mood: Mood::Sitting { steps: 0 },
            frame: 0,
            speed: pet.speed.clamp(2.0, 40.0),
            size: pet.size.clamp(16.0, 96.0),
            next: Instant::now(),
        }
    }

    pub fn update(&mut self, pet: &Pet) {
        self.speed = pet.speed.clamp(2.0, 40.0);
        self.size = pet.size.clamp(16.0, 96.0);
    }

    /// Moves one step toward `cursor` (`None`: outside Discord), staying in
    /// `bounds`.
    pub fn step(&mut self, cursor: Option<Pos2>, bounds: egui::Rect) {
        self.frame = self.frame.wrapping_add(1);
        let away = cursor.map(|c| c - self.pos).filter(|d| d.length() > NEAR);
        self.mood = match (self.mood, away) {
            (Mood::Asleep, None) => Mood::Asleep,
            (Mood::Sitting { steps }, None) if steps + 1 >= SLEEP_AFTER => Mood::Asleep,
            (Mood::Sitting { steps }, None) => Mood::Sitting { steps: steps + 1 },
            (Mood::Alert { .. } | Mood::Running { .. }, None) => Mood::Sitting { steps: 0 },
            (Mood::Sitting { .. } | Mood::Asleep, Some(_)) => Mood::Alert { steps: 0 },
            (Mood::Alert { steps }, Some(_)) if steps + 1 < ALERT_FOR => {
                Mood::Alert { steps: steps + 1 }
            }
            (Mood::Alert { .. } | Mood::Running { .. }, Some(d)) => {
                let step = d.normalized() * self.speed.min(d.length() - NEAR + 1.0);
                self.pos += step;
                Mood::Running {
                    facing_left: d.x < 0.0,
                }
            }
        };
        let half = self.size / 2.0;
        self.pos = self.pos.clamp(
            bounds.min + vec2(half, half),
            (bounds.max - vec2(half, half)).max(bounds.min + vec2(half, half)),
        );
    }

    /// Steps the cat as time has passed and draws it. Returns when it next
    /// needs a frame.
    pub fn frame(&mut self, ctx: &egui::Context, cursor: Option<Pos2>) -> Duration {
        let now = Instant::now();
        let bounds = ctx.content_rect();
        let mut steps = 0;
        while self.next <= now && steps < 5 {
            self.step(cursor, bounds);
            self.next += STEP;
            steps += 1;
        }
        if self.next <= now {
            // Fell far behind (the overlay was hidden): don't catch up.
            self.next = now + STEP;
        }
        let painter = ctx.layer_painter(LayerId::new(
            Order::Background,
            egui::Id::unique("ashcord.pet"),
        ));
        for shape in self.shapes() {
            painter.add(shape);
        }
        if self.mood == Mood::Asleep {
            let s = self.size / 32.0;
            painter.text(
                self.pos + vec2(10.0, -12.0) * s,
                egui::Align2::CENTER_CENTER,
                if self.frame % 2 == 1 { "z" } else { "Z" },
                egui::FontId::proportional(9.0 * s),
                LIGHT,
            );
        }
        match self.mood {
            Mood::Asleep => Duration::from_millis(500),
            _ => self.next.saturating_duration_since(now),
        }
    }

    fn shapes(&self) -> Vec<Shape> {
        let s = self.size / 32.0;
        let p = |x: f32, y: f32| self.pos + vec2(x, y) * s;
        let odd = self.frame % 2 == 1;
        let mut out = Vec::new();
        let ears = |out: &mut Vec<Shape>, head: Pos2, flip: f32| {
            for side in [-1.0f32, 1.0] {
                let base = head + vec2(side * 4.5 * flip.abs(), -3.0) * s;
                out.push(Shape::convex_polygon(
                    vec![
                        base + vec2(-3.0, 0.0) * s,
                        base + vec2(side * 1.5, -6.0) * s,
                        base + vec2(3.0, 0.0) * s,
                    ],
                    FUR,
                    Stroke::NONE,
                ));
            }
        };
        let eyes = |out: &mut Vec<Shape>, head: Pos2, closed: bool| {
            for side in [-1.0f32, 1.0] {
                let at = head + vec2(side * 3.0, -0.5) * s;
                if closed {
                    out.push(Shape::line_segment(
                        [at - vec2(1.5, 0.0) * s, at + vec2(1.5, 0.0) * s],
                        Stroke::new(1.2 * s, DARK),
                    ));
                } else {
                    out.push(Shape::circle_filled(at, 1.3 * s, DARK));
                }
            }
        };
        match self.mood {
            Mood::Running { facing_left } => {
                let f = if facing_left { -1.0 } else { 1.0 };
                let q = |x: f32, y: f32| p(x * f, y);
                // Tail, legs (two poses), body, head.
                out.push(Shape::line_segment(
                    [q(-9.0, 2.0), q(-15.0, if odd { -6.0 } else { -3.0 })],
                    Stroke::new(2.5 * s, FUR),
                ));
                let (a, b) = if odd { (4.0, -3.0) } else { (-3.0, 4.0) };
                for (x, dx) in [(-6.0, a), (5.0, b)] {
                    out.push(Shape::line_segment(
                        [q(x, 4.0), q(x + dx, 11.0)],
                        Stroke::new(2.5 * s, DARK),
                    ));
                }
                out.push(Shape::ellipse_filled(p(0.0, 2.0), vec2(11.0, 6.0) * s, FUR));
                let head = q(10.0, -4.0);
                out.push(Shape::circle_filled(head, 6.0 * s, FUR));
                ears(&mut out, head, f);
                eyes(&mut out, head, false);
            }
            Mood::Asleep => {
                out.push(Shape::ellipse_filled(p(0.0, 6.0), vec2(12.0, 6.5) * s, FUR));
                out.push(Shape::line_segment(
                    [p(-11.0, 8.0), p(4.0, 11.0)],
                    Stroke::new(2.5 * s, DARK),
                ));
                let head = p(7.0, 3.0);
                out.push(Shape::circle_filled(head, 5.5 * s, FUR));
                ears(&mut out, head, 1.0);
                eyes(&mut out, head, true);
            }
            Mood::Sitting { .. } | Mood::Alert { .. } => {
                let washing = matches!(
                    self.mood,
                    Mood::Sitting { steps } if (WASH_AFTER..WASH_AFTER + WASH_FOR).contains(&steps)
                );
                out.push(Shape::line_segment(
                    [
                        p(6.0, 12.0),
                        p(13.0, if odd && washing { 4.0 } else { 6.0 }),
                    ],
                    Stroke::new(2.5 * s, FUR),
                ));
                out.push(Shape::ellipse_filled(p(0.0, 6.0), vec2(8.0, 9.0) * s, FUR));
                out.push(Shape::ellipse_filled(
                    p(0.0, 8.0),
                    vec2(4.0, 5.0) * s,
                    LIGHT,
                ));
                let head = p(0.0, -6.0);
                out.push(Shape::circle_filled(head, 6.5 * s, FUR));
                ears(&mut out, head, 1.0);
                eyes(&mut out, head, washing && odd);
                if washing {
                    // A paw up to the face, then down.
                    let paw = if odd { p(-4.0, -3.0) } else { p(-5.0, 4.0) };
                    out.push(Shape::circle_filled(paw, 2.2 * s, LIGHT));
                }
                if matches!(self.mood, Mood::Alert { .. }) {
                    out.push(Shape::line_segment(
                        [p(9.0, -20.0), p(9.0, -15.0)],
                        Stroke::new(1.8 * s, LIGHT),
                    ));
                    out.push(Shape::circle_filled(p(9.0, -12.5), 1.0 * s, LIGHT));
                }
            }
        }
        out
    }
}

/// Where a new cat starts: the bottom-left of the window.
pub fn start(bounds: egui::Rect) -> Pos2 {
    pos2(bounds.min.x + 48.0, bounds.max.y - 48.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat() -> Cat {
        Cat::new(
            &Pet {
                speed: 10.0,
                size: 32.0,
            },
            pos2(100.0, 100.0),
        )
    }

    fn bounds() -> egui::Rect {
        egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 800.0))
    }

    #[test]
    fn notices_then_chases() {
        let mut c = cat();
        let far = Some(pos2(400.0, 100.0));
        c.step(far, bounds());
        assert!(matches!(c.mood, Mood::Alert { .. }));
        c.step(far, bounds());
        assert!(matches!(c.mood, Mood::Alert { .. }));
        c.step(far, bounds());
        assert!(matches!(c.mood, Mood::Running { facing_left: false }));
        assert!((c.pos.x - 110.0).abs() < 0.01, "{:?}", c.pos);
    }

    #[test]
    fn stops_near_the_cursor_and_sleeps() {
        let mut c = cat();
        for _ in 0..200 {
            c.step(Some(pos2(300.0, 100.0)), bounds());
        }
        assert!((c.pos - pos2(300.0, 100.0)).length() <= NEAR + 0.5);
        assert_eq!(c.mood, Mood::Asleep);
    }

    #[test]
    fn stays_in_the_window() {
        let mut c = cat();
        for _ in 0..500 {
            c.step(Some(pos2(-500.0, -500.0)), bounds());
        }
        assert!(c.pos.x >= 16.0 && c.pos.y >= 16.0, "{:?}", c.pos);
    }
}
