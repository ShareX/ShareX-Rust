//! macOS and Linux: the C# app is built for Windows only, so it has registered nothing here to move (#1764).

use crate::csharp_takeover::SystemReads;

/// Nothing to look through.
pub fn reads() -> Option<Box<dyn SystemReads>> {
    None
}
