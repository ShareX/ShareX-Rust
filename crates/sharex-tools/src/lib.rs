//! The logic of ShareX's tools (`ShareX.Tools`), with no UI: each tool is a module that takes plain inputs and returns
//! plain results, so the window can be built on top of it and the behaviour is tested without one. Hot-path crates do
//! not depend on this crate (R003 §6 rule 2).

pub mod hash_checker;
pub mod image_resizer;
pub mod image_splitter;
