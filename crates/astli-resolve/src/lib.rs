//! Where a design's dependencies come from: git repositories mirrored into a
//! cache shared by every design on the machine, and checked out from there.
//!
//! [`Store`] is the cache. It holds one bare [`Mirror`] per repository,
//! keyed by its URL, so that a fork and the repository it forks are two
//! mirrors. A mirror answers what resolution asks of a package without a
//! checkout: its versions, the commit a `rev` names, and its manifest at a
//! commit. [`Resolved::checkout`] then writes the commit chosen out as
//! plain files, once, read by every design that needs it. [`resolve`] chooses one
//! version of each package a design needs, over its mirrors, preferring
//! what the [`Lock`] holds, and [`Resolution::load`] reads the part of it a
//! design reaches.
//!
//! The crate serves the `astli` driver; its API follows what the driver
//! needs rather than promising anything to others.

mod error;
mod load;
mod lock;
mod mirror;
mod report;
mod resolve;
mod store;
mod tls;
mod version;

pub use error::Error;
pub use load::{Loaded, Note};
pub use lock::{LOCKFILE, Lock, Locked};
pub use mirror::Mirror;
pub use report::{Report, Silent, Step};
pub use resolve::{Located, Origin, Overrides, Resolution, Resolved, Warning, resolve};
pub use store::{Store, canonical};
