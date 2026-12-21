//! PlatformIndicators: "Online On" in a user's menu says which devices
//! they're online on (desktop, mobile, web) and with what status.
//!
//! Built on [`gateway`](crate::gateway): each presence Discord sends carries
//! `client_status`, a status per kind of device. `READY_SUPPLEMENTAL` has
//! friends' and server members' presences; `PRESENCE_UPDATE` keeps them
//! current. Icons next to names need a UI hook; this is the menu version.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::api::{
    Context, Deserialize, Dispatch, Menu, Plugin, Section, Target, Toast, Verdict, page, people,
    show_toast,
};

pub const TABLE: &str = "platform_indicators";

crate::plugin! {
    pub static PATCH = Plugin {
        id: "platform-indicators",
        name: "PlatformIndicators",
        description: "\"Online On\" in a user's menu: which devices they're online on.",
        table: TABLE,
        switches: &["enabled"],
        settings: &[&SETTINGS],
        start,
    };
}

pub static SETTINGS: Section = Section {
    table: TABLE,
    title: "PlatformIndicators",
    about: "Adds \"Online On\" to the menu you get when you right-click a user: whether \
            they're on desktop, mobile or the web, and their status on each. Works for \
            friends and people in your servers that Discord sent a status for. Needs \
            \"User menu items\".",
    page: page::EXTRAS,
    switch: Some("enabled"),
    link: None,
    fields: &[],
};

/// A status per kind of device, as Discord sends it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
struct Devices {
    #[serde(default)]
    desktop: Option<String>,
    #[serde(default)]
    mobile: Option<String>,
    #[serde(default)]
    web: Option<String>,
    /// Consoles and other embedded clients.
    #[serde(default)]
    embedded: Option<String>,
}

#[derive(Deserialize)]
struct UserRef {
    id: String,
}

#[derive(Deserialize)]
struct Presence {
    #[serde(default)]
    user: Option<UserRef>,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    client_status: Option<Devices>,
}

impl Presence {
    fn id(&self) -> Option<&str> {
        self.user
            .as_ref()
            .map(|u| u.id.as_str())
            .or(self.user_id.as_deref())
    }
}

#[derive(Deserialize, Default)]
struct Merged {
    #[serde(default)]
    friends: Vec<Presence>,
    /// One list per server, in READY's server order.
    #[serde(default)]
    guilds: Vec<Vec<Presence>>,
}

#[derive(Deserialize)]
struct Supplemental {
    #[serde(default)]
    merged_presences: Option<Merged>,
}

/// Each user's devices, by user ID.
static DEVICES: Mutex<Option<HashMap<String, Devices>>> = Mutex::new(None);

fn start(ctx: &mut Context<'_>) {
    ctx.on(&["READY_SUPPLEMENTAL", "PRESENCE_UPDATE"], handle);
    ctx.menu(Menu::User, "platform-indicators", "Online On", |target| {
        let Target::User { user_id } = target else {
            return;
        };
        let id = user_id.to_string();
        let devices = DEVICES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|d| d.get(&id).cloned())
            .unwrap_or_default();
        show_toast(Toast::info(people::name(&id), describe(&devices)));
    });
}

fn handle(d: &Dispatch<'_>) -> Verdict {
    let presences: Vec<Presence> = if d.t == "READY_SUPPLEMENTAL" {
        let Ok(s) = serde_json::from_str::<Supplemental>(d.d) else {
            return Verdict::Keep;
        };
        let m = s.merged_presences.unwrap_or_default();
        m.friends
            .into_iter()
            .chain(m.guilds.into_iter().flatten())
            .collect()
    } else {
        match serde_json::from_str::<Presence>(d.d) {
            Ok(p) => vec![p],
            Err(_) => return Verdict::Keep,
        }
    };
    let mut guard = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    let all = guard.get_or_insert_with(HashMap::new);
    for p in presences {
        let (Some(id), Some(devices)) = (p.id().map(str::to_owned), p.client_status) else {
            continue;
        };
        all.insert(id, devices);
    }
    if d.t == "READY_SUPPLEMENTAL" {
        log::debug!("platform-indicators: devices for {} users", all.len());
    }
    Verdict::Keep
}

/// "Desktop (online), Mobile (idle)", or why there's nothing to say.
fn describe(d: &Devices) -> String {
    let on: Vec<String> = [
        ("Desktop", &d.desktop),
        ("Mobile", &d.mobile),
        ("Web", &d.web),
        ("Console", &d.embedded),
    ]
    .into_iter()
    .filter_map(|(name, status)| {
        let status = status.as_deref()?;
        (status != "offline").then(|| format!("{name} ({})", status_word(status)))
    })
    .collect();
    if on.is_empty() {
        "Offline, invisible, or Discord didn't send their status.".into()
    } else {
        format!("Online on {}", on.join(", "))
    }
}

fn status_word(status: &str) -> &str {
    match status {
        "online" => "online",
        "idle" => "idle",
        "dnd" => "do not disturb",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_devices() {
        let d: Devices = serde_json::from_str(r#"{"desktop":"dnd","mobile":"idle"}"#).unwrap();
        assert_eq!(
            describe(&d),
            "Online on Desktop (do not disturb), Mobile (idle)"
        );
        assert!(describe(&Devices::default()).starts_with("Offline"));
    }

    #[test]
    fn reads_server_presences() {
        let s: Supplemental = serde_json::from_str(
            r#"{"merged_presences":{"friends":[{"user_id":"1","client_status":{"web":"online"}}],
                "guilds":[[{"user_id":"2","client_status":{"mobile":"online"}}]]}}"#,
        )
        .unwrap();
        let m = s.merged_presences.unwrap();
        assert_eq!(m.friends[0].id(), Some("1"));
        assert_eq!(
            m.guilds[0][0]
                .client_status
                .as_ref()
                .unwrap()
                .mobile
                .as_deref(),
            Some("online")
        );
    }
}
