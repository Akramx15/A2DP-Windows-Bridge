//! What Windows says of the BlueCaster service, and whether a program may
//! trust the process that serves the service's pipe.
//!
//! - [`service_state`]: the service add-on as an unelevated program sees it
//!   (the service control manager's record, the service folder), which core
//!   a client expects, and [`check_service_pipe`], the one check that every
//!   client makes before it trusts the pipe
//! - [`server`]: the rules behind that check
//!
//! The protocol itself (messages, pipe names, frames, the version rule) is
//! crate ipc, which knows nothing of Windows.
//!
//! Never add here: a change to the service (win_sys::service and the core's
//! set-up tool do that), or a second way to decide which server is trusted.

#![forbid(unsafe_code)]

pub mod server;
pub mod service_state;

pub use server::{ServiceRecord, server_trusted, service_program, service_server_trusted};
pub use service_state::*;
