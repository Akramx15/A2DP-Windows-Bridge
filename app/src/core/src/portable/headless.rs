//! What the state and the IPC server ask of the headless core in service
//! mode. Only Windows has the service, so neither is ever called here.

use crate::state::CoreState;

pub(crate) fn close_for_user(_state: &CoreState) {}

pub(crate) fn user_returned() {}
