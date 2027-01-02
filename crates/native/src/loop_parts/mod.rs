//! What the loops of the platforms share: the order of a turn, the clipboard
//! of a host, and the hook of a run that records frame times.
//!
//! No window system here. The loops are still in `mikui-graphics` and come
//! here one by one (#1166); this module is public only until the last one has
//! come, and is no part of the public interface.

pub mod host_clipboard;
pub mod measure;
pub mod turns;
