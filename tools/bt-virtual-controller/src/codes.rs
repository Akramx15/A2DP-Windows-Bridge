//! Packet types, event codes and error codes of HCI.

/// H4 packet types (Core Vol 4 Part A)
pub mod h4 {
    pub const COMMAND: u8 = 1;
    pub const ACL: u8 = 2;
    pub const SCO: u8 = 3;
    pub const EVENT: u8 = 4;
    pub const ISO: u8 = 5;
}

/// Event codes (Core Vol 4 Part E, 7.7)
pub mod event {
    pub const INQUIRY_COMPLETE: u8 = 0x01;
    pub const INQUIRY_RESULT: u8 = 0x02;
    pub const CONNECTION_COMPLETE: u8 = 0x03;
    pub const CONNECTION_REQUEST: u8 = 0x04;
    pub const DISCONNECTION_COMPLETE: u8 = 0x05;
    pub const AUTHENTICATION_COMPLETE: u8 = 0x06;
    pub const REMOTE_NAME_REQUEST_COMPLETE: u8 = 0x07;
    pub const ENCRYPTION_CHANGE: u8 = 0x08;
    pub const READ_REMOTE_SUPPORTED_FEATURES_COMPLETE: u8 = 0x0B;
    pub const READ_REMOTE_VERSION_COMPLETE: u8 = 0x0C;
    pub const COMMAND_COMPLETE: u8 = 0x0E;
    pub const COMMAND_STATUS: u8 = 0x0F;
    pub const FLUSH_OCCURRED: u8 = 0x11;
    pub const ROLE_CHANGE: u8 = 0x12;
    pub const NUMBER_OF_COMPLETED_PACKETS: u8 = 0x13;
    pub const MODE_CHANGE: u8 = 0x14;
    pub const LINK_KEY_REQUEST: u8 = 0x17;
    pub const LINK_KEY_NOTIFICATION: u8 = 0x18;
    pub const DATA_BUFFER_OVERFLOW: u8 = 0x1A;
    pub const READ_CLOCK_OFFSET_COMPLETE: u8 = 0x1C;
    pub const INQUIRY_RESULT_WITH_RSSI: u8 = 0x22;
    pub const READ_REMOTE_EXTENDED_FEATURES_COMPLETE: u8 = 0x23;
    pub const EXTENDED_INQUIRY_RESULT: u8 = 0x2F;
    pub const IO_CAPABILITY_REQUEST: u8 = 0x31;
    pub const IO_CAPABILITY_RESPONSE: u8 = 0x32;
    pub const USER_CONFIRMATION_REQUEST: u8 = 0x33;
    pub const USER_PASSKEY_REQUEST: u8 = 0x34;
    pub const SIMPLE_PAIRING_COMPLETE: u8 = 0x36;
    pub const LINK_SUPERVISION_TIMEOUT_CHANGED: u8 = 0x38;
    pub const USER_PASSKEY_NOTIFICATION: u8 = 0x3B;
    pub const KEYPRESS_NOTIFICATION: u8 = 0x3C;
}

/// Error codes (Core Vol 1 Part F)
pub mod error {
    pub const SUCCESS: u8 = 0x00;
    pub const UNKNOWN_COMMAND: u8 = 0x01;
    pub const UNKNOWN_CONNECTION: u8 = 0x02;
    pub const PAGE_TIMEOUT: u8 = 0x04;
    pub const AUTHENTICATION_FAILURE: u8 = 0x05;
    pub const PIN_OR_KEY_MISSING: u8 = 0x06;
    pub const CONNECTION_TIMEOUT: u8 = 0x08;
    pub const CONNECTION_ALREADY_EXISTS: u8 = 0x0B;
    pub const COMMAND_DISALLOWED: u8 = 0x0C;
    pub const CONNECTION_ACCEPT_TIMEOUT: u8 = 0x10;
    pub const INVALID_PARAMETERS: u8 = 0x12;
    pub const LOCAL_HOST_TERMINATED: u8 = 0x16;
    pub const PAIRING_NOT_ALLOWED: u8 = 0x18;
    pub const ROLE_CHANGE_NOT_ALLOWED: u8 = 0x21;
    pub const LMP_RESPONSE_TIMEOUT: u8 = 0x22;
    pub const LMP_COLLISION: u8 = 0x23;
    pub const LMP_PDU_NOT_ALLOWED: u8 = 0x24;
    pub const DIFFERENT_TRANSACTION_COLLISION: u8 = 0x2A;
    pub const INSUFFICIENT_SECURITY: u8 = 0x2F;
}
