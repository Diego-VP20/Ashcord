//! Drawing views and settings schemas with egui, in Ashcord's look. Used by
//! the settings window and the overlay host.

use egui::{Color32, RichText};

use crate::protocol::{EventKind, UiEvent, Value};
use crate::settings::{Field, Kind, Section, Store};
use crate::view::{ButtonStyle, Node, Tone, View};

pub const EMBER: Color32 = Color32::from_rgb(0xff, 0x6a, 0x3d);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0x9f, 0xa8);
pub const SUCCESS: Color32 = Color32::from_rgb(0x3b, 0xa5, 0x5d);
pub const WARNING: Color32 = Color32::from_rgb(0xf0, 0xb2, 0x32);
pub const DANGER: Color32 = Color32::from_rgb(0xf2, 0x3f, 0x43);
pub const SURFACE: Color32 = Color32::from_rgb(0x2b, 0x2d, 0x31);
pub const BACKGROUND: Color32 = Color32::from_rgb(0x1e, 0x1f, 0x24);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x18, 0x19, 0x1d);

const LABEL_WIDTH: f32 = 140.0;

/// Ashcord's dark look with the ember accent.
pub fn apply_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.selection.bg_fill = EMBER;
    visuals.selection.stroke.color = Color32::WHITE;
    visuals.hyperlink_color = EMBER;
    visuals.widgets.hovered.bg_stroke.color = EMBER;
    visuals.panel_fill = BACKGROUND;
    visuals.window_fill = BACKGROUND;
    visuals.extreme_bg_color = Color32::from_rgb(0x15, 0x16, 0x1a);
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
    });
}

pub fn tone_color(tone: Tone) -> Color32 {
    match tone {
        Tone::Normal => Color32::from_rgb(0xdb, 0xde, 0xe1),
        Tone::Muted => MUTED,
        Tone::Accent => EMBER,
        Tone::Success => SUCCESS,
        Tone::Warning => WARNING,
        Tone::Danger => DANGER,
    }
}

/// The rounded box every card is drawn in.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(SURFACE)
        .corner_radius(10.0)
        .inner_margin(14.0)
}

/// An on/off switch.
pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = ui.spacing().interact_size.y * egui::vec2(2.0, 1.0);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
        let visuals = ui.style().interact_selectable(&response, *on);
        let radius = 0.5 * rect.height();
        let fill = if *on { EMBER } else { visuals.bg_fill };
        ui.painter().rect(
            rect,
            radius,
            fill,
            visuals.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), how_on);
        ui.painter().circle_filled(
            egui::pos2(x, rect.center().y),
            0.75 * radius,
            Color32::WHITE,
        );
    }
    response
}

/// `#rrggbb` (or `#rrggbbaa`) to RGB.
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 && h.len() != 8 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

pub fn to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn labelled<R>(
    ui: &mut egui::Ui,
    label: &str,
    help: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        let l = ui
            .allocate_ui_with_layout(
                egui::vec2(LABEL_WIDTH, 20.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(LABEL_WIDTH);
                    ui.add(egui::Label::new(label).truncate())
                },
            )
            .inner;
        if !help.is_empty() {
            l.on_hover_text(help);
        }
        add(ui)
    })
    .inner
}

// ---------------------------------------------------------------- views

/// Draws `view`, applying the user's edits to it and recording them in
/// `events` for the mod that owns `panel`.
pub fn view(ui: &mut egui::Ui, panel: &str, view: &mut View, events: &mut Vec<UiEvent>) {
    for n in &mut view.nodes {
        node(ui, panel, n, events);
    }
}

fn node(ui: &mut egui::Ui, panel: &str, n: &mut Node, events: &mut Vec<UiEvent>) {
    let mut emit = |id: &str, kind: EventKind| {
        events.push(UiEvent {
            panel: panel.to_owned(),
            widget: id.to_owned(),
            kind,
        })
    };
    match n {
        Node::Column { children } => {
            ui.vertical(|ui| {
                for c in children {
                    node(ui, panel, c, events);
                }
            });
        }
        Node::Row { children } => {
            ui.horizontal_wrapped(|ui| {
                for c in children {
                    node(ui, panel, c, events);
                }
            });
        }
        Node::Card { title, children } => {
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(t) = title {
                    ui.label(RichText::new(t.as_str()).strong().color(Color32::WHITE));
                }
                for c in children {
                    node(ui, panel, c, events);
                }
            });
        }
        Node::Heading { text } => {
            ui.label(
                RichText::new(text.as_str())
                    .size(18.0)
                    .strong()
                    .color(Color32::WHITE),
            );
        }
        Node::Text { text, tone } => {
            ui.label(RichText::new(text.as_str()).color(tone_color(*tone)));
        }
        Node::Code { text } => {
            ui.add(egui::Label::new(RichText::new(text.as_str()).monospace()).selectable(true));
        }
        Node::Badge { text, tone } => {
            egui::Frame::new()
                .fill(tone_color(*tone).gamma_multiply(0.25))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(text.as_str())
                            .small()
                            .strong()
                            .color(tone_color(*tone)),
                    );
                });
        }
        Node::Link { label, url } => {
            ui.hyperlink_to(label.as_str(), url.as_str());
        }
        Node::Progress { value, label } => {
            let mut bar = egui::ProgressBar::new(*value).fill(EMBER);
            if let Some(l) = label {
                bar = bar.text(l.as_str());
            }
            ui.add(bar);
        }
        Node::Separator => {
            ui.separator();
        }
        Node::Space { size } => ui.add_space(*size),
        Node::Button { id, label, style } => {
            let button = match style {
                ButtonStyle::Secondary => egui::Button::new(label.as_str()),
                ButtonStyle::Primary => {
                    egui::Button::new(RichText::new(label.as_str()).color(Color32::WHITE))
                        .fill(EMBER)
                }
                ButtonStyle::Danger => {
                    egui::Button::new(RichText::new(label.as_str()).color(Color32::WHITE))
                        .fill(DANGER)
                }
            };
            if ui.add(button).clicked() {
                emit(id, EventKind::Clicked);
            }
        }
        Node::Toggle { id, label, value } => {
            ui.horizontal(|ui| {
                if toggle_switch(ui, value).changed() {
                    emit(id, EventKind::Changed(Value::Bool(*value)));
                }
                ui.label(label.as_str());
            });
        }
        Node::Slider {
            id,
            label,
            value,
            min,
            max,
            step,
        } => {
            let slider = egui::Slider::new(value, *min..=*max)
                .step_by(*step)
                .text(label.as_str());
            if ui.add(slider).changed() {
                emit(id, EventKind::Changed(Value::Number(*value)));
            }
        }
        Node::Input {
            id,
            label,
            value,
            placeholder,
        } => {
            let changed = labelled(ui, label, "", |ui| {
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(placeholder.as_str())
                        .desired_width(f32::INFINITY),
                )
                .changed()
            });
            if changed {
                emit(id, EventKind::Changed(Value::Text(value.clone())));
            }
        }
        Node::Select {
            id,
            label,
            value,
            options,
        } => {
            let before = value.clone();
            labelled(ui, label, "", |ui| {
                let shown = options
                    .iter()
                    .find(|(v, _)| v == value)
                    .map_or(value.as_str(), |(_, l)| l.as_str())
                    .to_owned();
                egui::ComboBox::from_id_salt((panel, id.as_str()))
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (v, l) in options.iter() {
                            ui.selectable_value(value, v.clone(), l.as_str());
                        }
                    });
            });
            if *value != before {
                emit(id, EventKind::Changed(Value::Text(value.clone())));
            }
        }
        Node::Color { id, label, value } => {
            let mut rgb = parse_hex(value).unwrap_or([0xff, 0xff, 0xff]);
            let changed = labelled(ui, label, "", |ui| {
                ui.color_edit_button_srgb(&mut rgb).changed()
            });
            if changed {
                *value = to_hex(rgb);
                emit(id, EventKind::Changed(Value::Text(value.clone())));
            }
        }
    }
}

// ------------------------------------------------------------- settings

/// Draws one settings card.
pub fn section(ui: &mut egui::Ui, s: &Section, store: &mut dyn Store) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut on = true;
        // The switch first, from the right, so the text wraps before it.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if let Some(key) = s.switch {
                ui.add_space(2.0);
                let mut v = store.get_bool(s.table, key);
                if toggle_switch(ui, &mut v).changed() {
                    store.set_bool(s.table, key, v);
                }
                on = v;
            }
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.label(
                    RichText::new(s.title)
                        .strong()
                        .size(16.0)
                        .color(Color32::WHITE),
                );
                ui.label(RichText::new(s.about).color(MUTED));
                if let Some((label, url)) = s.link {
                    ui.hyperlink_to(label, url);
                }
            });
        });
        if on && !s.fields.is_empty() {
            ui.add_space(4.0);
            fields(ui, s, store);
        }
    });
    ui.add_space(4.0);
}

fn fields(ui: &mut egui::Ui, s: &Section, store: &mut dyn Store) {
    let mut i = 0;
    while i < s.fields.len() {
        // Toggles next to each other share a row.
        let run = s.fields[i..]
            .iter()
            .take_while(|f| matches!(f.kind, Kind::Toggle))
            .count();
        if run > 0 {
            ui.horizontal_wrapped(|ui| {
                for f in &s.fields[i..i + run] {
                    let mut v = store.get_bool(s.table, f.key);
                    let r = ui.checkbox(&mut v, f.label);
                    if r.changed() {
                        store.set_bool(s.table, f.key, v);
                    }
                    if !f.help.is_empty() {
                        r.on_hover_text(f.help);
                    }
                }
            });
            i += run;
        } else {
            field(ui, s.table, &s.fields[i], store);
            i += 1;
        }
    }
}

fn field(ui: &mut egui::Ui, table: &str, f: &Field, store: &mut dyn Store) {
    match &f.kind {
        Kind::Toggle => unreachable!("handled in rows"),
        Kind::Int {
            min,
            max,
            suffix,
            zero,
        } => {
            let mut v = store.get_int(table, f.key).clamp(*min, *max);
            let zero = *zero;
            let suffix = *suffix;
            let changed = labelled(ui, f.label, f.help, |ui| {
                ui.add(
                    egui::Slider::new(&mut v, *min..=*max).custom_formatter(
                        move |x, _| match zero {
                            Some(z) if x == 0.0 => z.to_owned(),
                            _ => format!("{x}{suffix}"),
                        },
                    ),
                )
                .changed()
            });
            if changed {
                store.set_int(table, f.key, v);
            }
        }
        Kind::Text { hint } => {
            let mut v = store.get_str(table, f.key);
            let changed = labelled(ui, f.label, f.help, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut v)
                        .hint_text(*hint)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            });
            if changed {
                store.set_str(table, f.key, &v);
            }
        }
        Kind::Color => {
            let hex = store.get_str(table, f.key);
            let mut rgb = parse_hex(&hex).unwrap_or([0xff, 0xff, 0xff]);
            let changed = labelled(ui, f.label, f.help, |ui| {
                let c = ui.color_edit_button_srgb(&mut rgb).changed();
                ui.label(RichText::new(&hex).monospace().color(MUTED));
                c
            });
            if changed {
                store.set_str(table, f.key, &to_hex(rgb));
            }
        }
        Kind::Choice { options, custom } => {
            const CUSTOM: &str = "\u{0}custom";
            let current = store.get_str(table, f.key);
            let known = options.iter().any(|(v, _)| *v == current);
            let mut chosen = if known || custom.is_none() {
                current.clone()
            } else {
                CUSTOM.to_owned()
            };
            labelled(ui, f.label, f.help, |ui| {
                let shown = options.iter().find(|(v, _)| *v == chosen).map_or(
                    if chosen == CUSTOM {
                        "Custom"
                    } else {
                        chosen.as_str()
                    },
                    |(_, l)| l,
                );
                egui::ComboBox::from_id_salt((table, f.key))
                    .selected_text(shown.to_owned())
                    .show_ui(ui, |ui| {
                        for (v, l) in options.iter() {
                            ui.selectable_value(&mut chosen, (*v).to_owned(), *l);
                        }
                        if custom.is_some() {
                            ui.selectable_value(&mut chosen, CUSTOM.to_owned(), "Custom");
                        }
                    });
            });
            if chosen == CUSTOM {
                let mut text = if known {
                    String::new()
                } else {
                    current.clone()
                };
                let changed = labelled(ui, "", "", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .hint_text(custom.unwrap_or(""))
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                });
                if changed || known {
                    store.set_str(table, f.key, &text);
                }
            } else if chosen != current {
                store.set_str(table, f.key, &chosen);
            }
        }
        Kind::File {
            folder,
            extension,
            none,
        } => {
            let current = store.get_str(table, f.key);
            let mut chosen = current.clone();
            let files = store.files(folder, extension);
            let mut open = false;
            labelled(ui, f.label, f.help, |ui| {
                egui::ComboBox::from_id_salt((table, f.key))
                    .width(220.0)
                    .selected_text(if chosen.is_empty() {
                        *none
                    } else {
                        chosen.as_str()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen, String::new(), *none);
                        for name in &files {
                            ui.selectable_value(&mut chosen, name.clone(), name.as_str());
                        }
                        if !current.is_empty() && !files.contains(&current) {
                            ui.selectable_value(&mut chosen, current.clone(), current.as_str());
                        }
                    });
                open = ui.button("Open folder").clicked();
            });
            if open {
                store.open_folder(folder);
            }
            if chosen != current {
                store.set_str(table, f.key, &chosen);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        assert_eq!(parse_hex("#5865f2"), Some([0x58, 0x65, 0xf2]));
        assert_eq!(parse_hex("#5865F2FF"), Some([0x58, 0x65, 0xf2]));
        assert_eq!(parse_hex("5865f2"), None);
        assert_eq!(parse_hex("#zz65f2"), None);
        assert_eq!(to_hex([0x58, 0x65, 0xf2]), "#5865f2");
    }

    #[test]
    fn draws_every_node_without_panicking() {
        let ctx = egui::Context::default();
        let mut v = View::build(|ui| {
            ui.heading("H")
                .text("t")
                .muted("m")
                .code("c")
                .badge("b", Tone::Success);
            ui.link("l", "https://example.com")
                .progress(0.5, Some("half"))
                .separator()
                .space(4.0);
            ui.card(Some("Card"), |ui| {
                ui.row(|ui| {
                    ui.button("b1", "B").primary_button("b2", "P");
                });
                ui.column(|ui| {
                    ui.toggle("t", "T", true)
                        .slider("s", "S", 1.0, 0.0..=2.0, 0.5);
                    ui.input("i", "I", "v", "p")
                        .select("se", "Se", "a", [("a", "A")]);
                    ui.color("co", "Co", "#ff0000");
                });
            });
        });
        let mut events = Vec::new();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            view(ui, "p", &mut v, &mut events);
        });
        out.textures_delta.clear();
        assert!(events.is_empty());
    }
}
