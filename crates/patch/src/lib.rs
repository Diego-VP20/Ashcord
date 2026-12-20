//! The Ashcord patch core.
//!
//! Everything a patch needs to find its way around a Discord build and change
//! it in memory:
//!
//! - [`pattern`]: IDA-style byte patterns (`48 8B ?? ?? 89`) and a fast scanner.
//! - [`pe`]: a read-only view of a PE image, either a file on disk (used by the
//!   pattern checker) or the module mapped into the running process.
//! - [`sig`]: declarative signatures (a pattern or a string plus resolve steps)
//!   that the loader resolves at runtime and the checker verifies offline.
//! - [`patch`]: patch metadata, including which builds a patch supports.
//! - [`version`]: client build numbers and the `VS_VERSIONINFO` parser.
//! - [`mem`] and [`hook`] (Windows only): writing protected memory and
//!   x86-64 inline hooks with relocated trampolines.
//!
//! Nothing in this crate touches files on disk. All changes happen in memory.

pub mod patch;
pub mod pattern;
pub mod pe;
pub mod sig;
pub mod version;

#[cfg(all(windows, target_arch = "x86_64"))]
pub mod hook;
#[cfg(all(windows, target_arch = "x86_64"))]
pub mod iat;
#[cfg(all(windows, target_arch = "x86_64"))]
pub mod mem;

pub use patch::{PatchInfo, Support};
pub use pattern::{Pattern, PatternError};
pub use pe::{Image, Import, PeError, Section};
pub use sig::{Count, Find, Resolved, SigError, Signature, Step};
pub use version::{Build, VersionInfo};
