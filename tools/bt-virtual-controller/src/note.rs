use crate::{BdAddr, ControllerId, FaultId, Role, Time};

/// Something that happened at a controller
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub at: Time,
    pub controller: ControllerId,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Reset,
    /// This controller pages a peer
    Paging {
        peer: BdAddr,
    },
    /// A page of this controller failed
    PageFailed {
        peer: BdAddr,
        status: u8,
    },
    Connected {
        peer: BdAddr,
        handle: u16,
        role: Role,
    },
    Disconnected {
        peer: BdAddr,
        handle: u16,
        reason: u8,
    },
    /// Both sides have a new link key
    Paired {
        peer: BdAddr,
    },
    /// An authentication this host asked for has ended
    Authenticated {
        peer: BdAddr,
        status: u8,
    },
    Encryption {
        peer: BdAddr,
        on: bool,
    },
    RoleChanged {
        peer: BdAddr,
        role: Role,
    },
    /// A rule was used
    Fault {
        id: FaultId,
        name: &'static str,
    },
    /// The host did something the specification forbids
    HostMistake(&'static str),
}

impl What {
    pub fn name(&self) -> &'static str {
        match self {
            What::Reset => "reset",
            What::Paging { .. } => "paging",
            What::PageFailed { .. } => "page_failed",
            What::Connected { .. } => "connected",
            What::Disconnected { .. } => "disconnected",
            What::Paired { .. } => "paired",
            What::Authenticated { .. } => "authenticated",
            What::Encryption { .. } => "encryption",
            What::RoleChanged { .. } => "role_changed",
            What::Fault { .. } => "fault",
            What::HostMistake(_) => "host_mistake",
        }
    }
}
