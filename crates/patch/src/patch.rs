//! Patch metadata shared by the loader and the pattern checker.

use std::collections::HashMap;

use crate::pe::Image;
use crate::sig::{Resolved, SigError, Signature};

/// Which client builds a patch supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// The patch finds what it needs by content and checks it before acting,
    /// so it can run on any build. It still runs only on known builds unless
    /// the user opts in to trying unknown ones.
    AnyBuild,
    /// The patch was written against these build numbers (e.g. `101652`).
    Builds(&'static [u32]),
}

impl Support {
    pub fn covers(&self, build: Option<u32>) -> bool {
        match self {
            Support::AnyBuild => true,
            Support::Builds(list) => build.is_some_and(|b| list.contains(&b)),
        }
    }

    pub fn is_build_independent(&self) -> bool {
        matches!(self, Support::AnyBuild)
    }
}

/// Everything about a patch except the code that applies it.
#[derive(Debug, Clone, Copy)]
pub struct PatchInfo {
    /// Stable identifier, used in settings and logs, e.g. `theme`.
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub support: Support,
    pub signatures: &'static [Signature],
}

/// Addresses a patch's runtime signatures resolved to, by signature name.
pub type Addresses = HashMap<&'static str, Resolved>;

impl PatchInfo {
    /// Resolves the signatures the loader needs. Stops at the first failure.
    pub fn resolve_runtime(
        &self,
        image: &Image<'_>,
    ) -> Result<Addresses, (&'static str, SigError)> {
        let mut out = HashMap::new();
        for sig in self.signatures.iter().filter(|s| s.runtime) {
            let r = sig.resolve(image).map_err(|e| (sig.name, e))?;
            out.insert(sig.name, r);
        }
        Ok(out)
    }

    /// Resolves every signature, runtime and checker-only alike.
    pub fn resolve_all(
        &self,
        image: &Image<'_>,
    ) -> Vec<(&'static Signature, Result<Resolved, SigError>)> {
        self.signatures
            .iter()
            .map(|s| (s, s.resolve(image)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_covers_builds() {
        assert!(Support::AnyBuild.covers(None));
        assert!(Support::AnyBuild.covers(Some(1)));
        let s = Support::Builds(&[101652]);
        assert!(s.covers(Some(101652)));
        assert!(!s.covers(Some(101653)));
        assert!(!s.covers(None));
    }
}
