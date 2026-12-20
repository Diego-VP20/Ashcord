//! Views: a small declarative UI tree that mods build in plain Rust.
//!
//! A view is data, not code. Mods inside Discord build one and send it to the
//! overlay host, which draws it with egui and sends back what the user did.
//! Mods never load a GUI toolkit into Discord's process.
//!
//! ```
//! use ashcord_ui::view::{Tone, View};
//!
//! let view = View::build(|ui| {
//!     ui.heading("Rich Presence");
//!     ui.text_toned("Connected", Tone::Success);
//!     ui.row(|ui| {
//!         ui.button("reconnect", "Reconnect");
//!         ui.toggle("elapsed", "Show elapsed time", true);
//!     });
//! });
//! assert_eq!(view.nodes.len(), 3);
//! ```

use serde::{Deserialize, Serialize};

/// The colour a piece of text or a badge is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Normal,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonStyle {
    #[default]
    Secondary,
    Primary,
    Danger,
}

/// One element of a view. Interactive elements have an `id`, which comes back
/// in the [`Event`](crate::protocol::UiEvent) when the user uses them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Node {
    /// Children top to bottom.
    Column {
        children: Vec<Node>,
    },
    /// Children left to right, wrapping when there's no room.
    Row {
        children: Vec<Node>,
    },
    /// A rounded box around its children, with an optional title.
    Card {
        title: Option<String>,
        children: Vec<Node>,
    },
    Heading {
        text: String,
    },
    Text {
        text: String,
        tone: Tone,
    },
    /// Monospaced text, selectable.
    Code {
        text: String,
    },
    /// A small coloured label.
    Badge {
        text: String,
        tone: Tone,
    },
    Link {
        label: String,
        url: String,
    },
    /// A progress bar; `value` is 0 to 1.
    Progress {
        value: f32,
        label: Option<String>,
    },
    Separator,
    Space {
        size: f32,
    },
    Button {
        id: String,
        label: String,
        style: ButtonStyle,
    },
    Toggle {
        id: String,
        label: String,
        value: bool,
    },
    Slider {
        id: String,
        label: String,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
    },
    Input {
        id: String,
        label: String,
        value: String,
        placeholder: String,
    },
    Select {
        id: String,
        label: String,
        value: String,
        /// `(value, label)` pairs.
        options: Vec<(String, String)>,
    },
    /// A colour picker; `value` is `#rrggbb`.
    Color {
        id: String,
        label: String,
        value: String,
    },
}

/// A whole view: its top-level nodes, top to bottom.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct View {
    pub nodes: Vec<Node>,
}

impl View {
    pub fn build(f: impl FnOnce(&mut Builder)) -> View {
        let mut b = Builder::default();
        f(&mut b);
        View { nodes: b.nodes }
    }

    /// Finds the interactive node with `id`, anywhere in the tree.
    pub fn find_mut(&mut self, id: &str) -> Option<&mut Node> {
        fn walk<'a>(nodes: &'a mut [Node], id: &str) -> Option<&'a mut Node> {
            for n in nodes {
                if n.id() == Some(id) {
                    return Some(n);
                }
                if let Some(children) = n.children_mut()
                    && let Some(found) = walk(children, id)
                {
                    return Some(found);
                }
            }
            None
        }
        walk(&mut self.nodes, id)
    }
}

impl Node {
    pub fn id(&self) -> Option<&str> {
        match self {
            Node::Button { id, .. }
            | Node::Toggle { id, .. }
            | Node::Slider { id, .. }
            | Node::Input { id, .. }
            | Node::Select { id, .. }
            | Node::Color { id, .. } => Some(id),
            _ => None,
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Vec<Node>> {
        match self {
            Node::Column { children } | Node::Row { children } | Node::Card { children, .. } => {
                Some(children)
            }
            _ => None,
        }
    }
}

/// Builds a list of nodes. See [`View::build`].
#[derive(Default)]
pub struct Builder {
    nodes: Vec<Node>,
}

impl Builder {
    pub fn add(&mut self, node: Node) -> &mut Self {
        self.nodes.push(node);
        self
    }

    fn nested(f: impl FnOnce(&mut Builder)) -> Vec<Node> {
        let mut b = Builder::default();
        f(&mut b);
        b.nodes
    }

    pub fn column(&mut self, f: impl FnOnce(&mut Builder)) -> &mut Self {
        let children = Self::nested(f);
        self.add(Node::Column { children })
    }

    pub fn row(&mut self, f: impl FnOnce(&mut Builder)) -> &mut Self {
        let children = Self::nested(f);
        self.add(Node::Row { children })
    }

    pub fn card(&mut self, title: Option<&str>, f: impl FnOnce(&mut Builder)) -> &mut Self {
        let children = Self::nested(f);
        self.add(Node::Card {
            title: title.map(str::to_owned),
            children,
        })
    }

    pub fn heading(&mut self, text: impl Into<String>) -> &mut Self {
        self.add(Node::Heading { text: text.into() })
    }

    pub fn text(&mut self, text: impl Into<String>) -> &mut Self {
        self.text_toned(text, Tone::Normal)
    }

    pub fn muted(&mut self, text: impl Into<String>) -> &mut Self {
        self.text_toned(text, Tone::Muted)
    }

    pub fn text_toned(&mut self, text: impl Into<String>, tone: Tone) -> &mut Self {
        self.add(Node::Text {
            text: text.into(),
            tone,
        })
    }

    pub fn code(&mut self, text: impl Into<String>) -> &mut Self {
        self.add(Node::Code { text: text.into() })
    }

    pub fn badge(&mut self, text: impl Into<String>, tone: Tone) -> &mut Self {
        self.add(Node::Badge {
            text: text.into(),
            tone,
        })
    }

    pub fn link(&mut self, label: impl Into<String>, url: impl Into<String>) -> &mut Self {
        self.add(Node::Link {
            label: label.into(),
            url: url.into(),
        })
    }

    pub fn progress(&mut self, value: f32, label: Option<&str>) -> &mut Self {
        self.add(Node::Progress {
            value: value.clamp(0.0, 1.0),
            label: label.map(str::to_owned),
        })
    }

    pub fn separator(&mut self) -> &mut Self {
        self.add(Node::Separator)
    }

    pub fn space(&mut self, size: f32) -> &mut Self {
        self.add(Node::Space { size })
    }

    pub fn button(&mut self, id: impl Into<String>, label: impl Into<String>) -> &mut Self {
        self.button_styled(id, label, ButtonStyle::Secondary)
    }

    pub fn primary_button(&mut self, id: impl Into<String>, label: impl Into<String>) -> &mut Self {
        self.button_styled(id, label, ButtonStyle::Primary)
    }

    pub fn button_styled(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        style: ButtonStyle,
    ) -> &mut Self {
        self.add(Node::Button {
            id: id.into(),
            label: label.into(),
            style,
        })
    }

    pub fn toggle(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: bool,
    ) -> &mut Self {
        self.add(Node::Toggle {
            id: id.into(),
            label: label.into(),
            value,
        })
    }

    pub fn slider(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: f64,
        range: std::ops::RangeInclusive<f64>,
        step: f64,
    ) -> &mut Self {
        self.add(Node::Slider {
            id: id.into(),
            label: label.into(),
            value,
            min: *range.start(),
            max: *range.end(),
            step,
        })
    }

    pub fn input(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
        placeholder: impl Into<String>,
    ) -> &mut Self {
        self.add(Node::Input {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            placeholder: placeholder.into(),
        })
    }

    pub fn select<V: Into<String>, L: Into<String>>(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
        options: impl IntoIterator<Item = (V, L)>,
    ) -> &mut Self {
        self.add(Node::Select {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            options: options
                .into_iter()
                .map(|(v, l)| (v.into(), l.into()))
                .collect(),
        })
    }

    pub fn color(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
    ) -> &mut Self {
        self.add(Node::Color {
            id: id.into(),
            label: label.into(),
            value: value.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_finds_nodes() {
        let mut v = View::build(|ui| {
            ui.heading("Title");
            ui.card(Some("Box"), |ui| {
                ui.row(|ui| {
                    ui.toggle("t", "Toggle", false);
                });
            });
        });
        assert_eq!(v.nodes.len(), 2);
        match v.find_mut("t") {
            Some(Node::Toggle { value, .. }) => *value = true,
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            v.find_mut("t"),
            Some(Node::Toggle { value: true, .. })
        ));
        assert!(v.find_mut("missing").is_none());
    }

    #[test]
    fn round_trips_through_json() {
        let v = View::build(|ui| {
            ui.select("s", "Pick", "b", [("a", "A"), ("b", "B")]);
            ui.slider("x", "X", 2.0, 0.0..=10.0, 1.0);
            ui.badge("new", Tone::Accent);
        });
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains(r#""type":"select""#), "{json}");
        assert_eq!(serde_json::from_str::<View>(&json).unwrap(), v);
    }
}
