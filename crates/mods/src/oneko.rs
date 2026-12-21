//! Oneko: a small ember cat chases the mouse over Discord's window, sits
//! when it catches up, washes and falls asleep.
//!
//! The overlay draws it (`crates/launcher/src/overlay/pet.rs`), behind
//! everything else it shows and without taking the mouse, so it needs the
//! overlay on. Nothing in Discord changes. The cat is drawn from shapes;
//! there is no sprite sheet to fetch or copy.

use ashcord_ui::protocol::Pet;
use ashcord_ui::settings::{Field, Kind};

use crate::api::{Context, Plugin, Section, page};

pub const TABLE: &str = "oneko";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "oneko",
        name: "Oneko",
        description: "A cat chases your mouse around Discord's window.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "Oneko",
    about: "A small cat chases your mouse around Discord's window, then washes and naps \
            when it catches up. It needs the overlay, and never gets in the way of clicks.",
    page: page::APPEARANCE,
    switch: Some("enabled"),
    link: None,
    fields: &[
        Field {
            key: "speed",
            label: "Speed",
            help: "How far it runs each step, ten steps a second.",
            kind: Kind::Int {
                min: 4,
                max: 30,
                suffix: " px",
                zero: None,
            },
        },
        Field {
            key: "size",
            label: "Size",
            help: "",
            kind: Kind::Int {
                min: 24,
                max: 64,
                suffix: " px",
                zero: None,
            },
        },
    ],
};

fn start(ctx: &mut Context<'_>) {
    ashcord_ui::ui().pet(Some(pet(ctx.int("speed"), ctx.int("size"))));
}

fn pet(speed: i64, size: i64) -> Pet {
    Pet {
        speed: speed.clamp(4, 30) as f32,
        size: size.clamp(24, 64) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_settings_in_range() {
        assert_eq!(
            pet(10, 32),
            Pet {
                speed: 10.0,
                size: 32.0
            }
        );
        assert_eq!(
            pet(0, 1000),
            Pet {
                speed: 4.0,
                size: 64.0
            }
        );
    }
}
