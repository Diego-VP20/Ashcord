//! Recent messages, as the Gateway delivered them, for plugins that act on a
//! message from its menu.
//!
//! Only messages that arrived while Discord was running are here: history
//! Discord loads over REST never passes the Gateway. The cache lives in
//! memory, holds at most [`LIMIT`] messages and forgets deleted ones.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, Once};

use serde::Deserialize;

use crate::gateway::{self, Dispatch, Verdict};

/// How many messages to keep.
pub const LIMIT: usize = 2000;

#[derive(Default)]
struct Cache {
    by_id: HashMap<String, Box<str>>,
    order: VecDeque<String>,
}

impl Cache {
    fn put(&mut self, id: String, raw: &str) {
        if self.by_id.insert(id.clone(), raw.into()).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > LIMIT {
            if let Some(old) = self.order.pop_front() {
                self.by_id.remove(&old);
            }
        }
    }

    fn remove(&mut self, id: &str) {
        if self.by_id.remove(id).is_some() {
            self.order.retain(|i| i != id);
        }
    }
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// Starts keeping messages. Call it from a plugin's `start`.
pub fn track() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        gateway::on(
            &["MESSAGE_CREATE", "MESSAGE_UPDATE", "MESSAGE_DELETE"],
            observe,
        );
    });
}

/// The message's JSON as Discord delivered it, if it arrived while running.
pub fn get(id: u64) -> Option<String> {
    let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .as_ref()?
        .by_id
        .get(&id.to_string())
        .map(|s| s.to_string())
}

#[derive(Deserialize)]
struct Head {
    id: String,
    /// Present on full messages; partial updates (embeds loading) lack it.
    #[serde(default)]
    author: Option<serde::de::IgnoredAny>,
}

fn observe(d: &Dispatch<'_>) -> Verdict {
    let Ok(head) = serde_json::from_str::<Head>(d.d) else {
        return Verdict::Keep;
    };
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(Cache::default);
    match d.t {
        "MESSAGE_DELETE" => cache.remove(&head.id),
        "MESSAGE_UPDATE" if head.author.is_none() => {}
        _ => cache.put(head.id, d.d),
    }
    Verdict::Keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_and_forgets_deleted() {
        let mut c = Cache::default();
        for i in 0..LIMIT + 5 {
            c.put(i.to_string(), "{}");
        }
        assert_eq!(c.by_id.len(), LIMIT);
        assert!(!c.by_id.contains_key("0"));
        assert!(c.by_id.contains_key(&(LIMIT + 4).to_string()));
        // Updating keeps its place and doesn't grow the queue.
        c.put("10".into(), "{\"new\":1}");
        assert_eq!(c.order.len(), LIMIT);
        c.remove("10");
        assert!(!c.by_id.contains_key("10"));
        assert_eq!(c.order.len(), LIMIT - 1);
    }
}
