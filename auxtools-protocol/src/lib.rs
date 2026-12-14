pub mod file_names;
mod framing;
pub mod guest;
mod hello;
mod ids;
mod messages;
#[cfg(test)]
mod plan_format;

pub use framing::{frame, read, write, MAX_MESSAGE_LEN};
pub use hello::{frame_hello, old_socket_name, read_hello, world_socket_name, write_hello, Hello, LAST_NAMED_PROTOCOL};
pub use ids::{ClientMessage, Pending, RequestId, ServerMessage, Sorted};
pub use messages::*;

pub const PROTOCOL_VERSION: u32 = 27;

pub const DEBUG_VAR: &str = "AUXTOOLS_DEBUG";
pub const WAIT_FOR_DEBUGGER: &str = "wait";
pub const RUN_WITHOUT_WAITING: &str = "run";
