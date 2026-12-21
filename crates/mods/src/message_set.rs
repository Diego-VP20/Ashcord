//! A set of message IDs a plugin marks from a message's menu, such as the
//! messages HideMedia hides. Kept in memory until Discord restarts.

use std::collections::HashSet;
use std::sync::Mutex;

pub struct MessageSet(Mutex<Option<HashSet<u64>>>);

impl MessageSet {
    pub const fn new() -> MessageSet {
        MessageSet(Mutex::new(None))
    }

    /// Adds `id`, or takes it out if it's there. `true` if now in the set.
    pub fn toggle(&self, id: u64) -> bool {
        let mut set = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let set = set.get_or_insert_with(HashSet::new);
        if set.remove(&id) {
            false
        } else {
            set.insert(id);
            true
        }
    }

    pub fn insert(&self, id: u64) {
        let mut set = self.0.lock().unwrap_or_else(|e| e.into_inner());
        set.get_or_insert_with(HashSet::new).insert(id);
    }

    pub fn contains(&self, id: u64) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|s| s.contains(&id))
    }
}

impl Default for MessageSet {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles() {
        let set = MessageSet::new();
        assert!(!set.contains(7));
        assert!(set.toggle(7));
        assert!(set.contains(7));
        assert!(!set.toggle(7));
        assert!(!set.contains(7));
    }
}
