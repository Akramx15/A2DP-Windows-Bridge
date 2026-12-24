//! What controllers send each other over the virtual link.
//!
//! Not the packets of a radio: a message stands for the exchange that a
//! host can tell apart by its events. LE, SCO and ISO get variants of their
//! own in [`Message`].

use crate::BdAddr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// To every controller: who is there?
    Inquiry {
        access_code: u32,
    },
    InquiryAnswer(InquiryAnswer),
    Paging(Paging),
    Lmp(Lmp),
    Acl(AclFrame),
    /// The frame arrived: its buffer is free
    AclTaken {
        sequence: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InquiryAnswer {
    pub class_of_device: u32,
    /// The extended inquiry response its host wrote
    pub extended: Vec<u8>,
}

/// Before there is a connection
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paging {
    Request {
        class_of_device: u32,
        may_switch: bool,
    },
    /// The page got through; the paged host decides now
    Reached,
    /// `switch`: the paged device becomes the central
    Accepted {
        switch: bool,
    },
    Rejected {
        reason: u8,
    },
    /// The paging side gave up
    Withdrawn,
    NameRequest,
    Name(Vec<u8>),
}

/// On a connection, as the Link Managers do (Core Vol 2 Part C)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lmp {
    Detach {
        reason: u8,
    },
    DetachTaken,
    /// The link went down without a goodbye
    Lost,
    /// None: the supported features without a page, as before version 2.0
    FeaturesRequest {
        page: Option<u8>,
    },
    Features {
        page: Option<u8>,
        last_page: u8,
        features: [u8; 8],
    },
    VersionRequest,
    Version {
        version: u8,
        company: u16,
        subversion: u16,
    },
    SwitchRequest,
    SwitchAnswer {
        status: u8,
    },
    /// `interval` 0: back to active mode
    SniffRequest {
        interval: u16,
    },
    SniffAnswer {
        interval: u16,
        status: u8,
    },
    SupervisionTimeout {
        slots: u16,
    },
    /// Proof of the link key. The real one is a challenge and a response;
    /// here the key itself is compared.
    Authenticate {
        key: [u8; 16],
    },
    Authenticated {
        status: u8,
    },
    IoCapabilityRequest(IoCapability),
    IoCapabilityAnswer(IoCapability),
    /// What public keys and nonces give both sides
    PairingValues(PairingValues),
    /// This side's user agreed; the passkey, if one was shown or typed
    PairingConfirmed {
        passkey: Option<u32>,
    },
    PairingFailed {
        reason: u8,
    },
    Keypress(u8),
    /// `key_size`: the longest the sender can do; `aes`: it can do AES-CCM
    EncryptionRequest {
        on: bool,
        key_size: u8,
        aes: bool,
    },
    EncryptionAnswer {
        on: bool,
        key_size: u8,
        aes: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoCapability {
    pub capability: u8,
    pub oob: u8,
    pub requirements: u8,
    /// Host and controller do Secure Connections
    pub secure_connections: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingValues {
    pub number: u32,
    pub passkey: u32,
    pub link_key: [u8; 16],
}

/// One ACL packet on its way, as the host cut it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AclFrame {
    pub sequence: u64,
    /// The first packet of an L2CAP frame
    pub first: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Envelope {
    pub from: BdAddr,
    /// None: every other controller
    pub to: Option<BdAddr>,
    pub message: Message,
}

/// What a controller asks of the link
#[derive(Debug)]
pub(crate) enum Outgoing {
    Send(Envelope),
    /// Takes back frames that did not get through yet
    Discard {
        to: BdAddr,
        sequences: Vec<u64>,
    },
    /// The connection to that controller is gone: nothing of it arrives
    Forget {
        peer: BdAddr,
    },
}
