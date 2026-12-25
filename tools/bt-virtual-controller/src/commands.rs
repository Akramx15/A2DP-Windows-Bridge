//! The HCI commands the controllers know: opcode, place in the bit mask of
//! Read Local Supported Commands, and how the answer begins.

/// How a controller answers a command at first (Core Vol 4 Part E, 4.4)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// Command Complete: it is done
    Complete,
    /// Command Status: it is under way, an event tells the outcome
    Status,
}

#[derive(Debug, Clone, Copy)]
pub struct Info {
    pub opcode: u16,
    /// Octet and bit in the supported commands (Core Vol 4 Part E, 6.27);
    /// None: the mask has no bit for it
    pub bit: Option<(u8, u8)>,
    pub reply: Reply,
}

macro_rules! commands {
    ($($name:ident $opcode:literal $bit:expr, $reply:ident;)*) => {
        $(pub const $name: u16 = $opcode;)*
        pub const ALL: &[Info] = &[$(Info { opcode: $opcode, bit: $bit, reply: Reply::$reply }),*];
    };
}

commands! {
    INQUIRY 0x0401 Some((0, 0)), Status;
    INQUIRY_CANCEL 0x0402 Some((0, 1)), Complete;
    CREATE_CONNECTION 0x0405 Some((0, 4)), Status;
    DISCONNECT 0x0406 Some((0, 5)), Status;
    CREATE_CONNECTION_CANCEL 0x0408 Some((0, 7)), Complete;
    ACCEPT_CONNECTION_REQUEST 0x0409 Some((1, 0)), Status;
    REJECT_CONNECTION_REQUEST 0x040A Some((1, 1)), Status;
    LINK_KEY_REQUEST_REPLY 0x040B Some((1, 2)), Complete;
    LINK_KEY_REQUEST_NEGATIVE_REPLY 0x040C Some((1, 3)), Complete;
    AUTHENTICATION_REQUESTED 0x0411 Some((1, 7)), Status;
    SET_CONNECTION_ENCRYPTION 0x0413 Some((2, 0)), Status;
    REMOTE_NAME_REQUEST 0x0419 Some((2, 3)), Status;
    REMOTE_NAME_REQUEST_CANCEL 0x041A Some((2, 4)), Complete;
    READ_REMOTE_SUPPORTED_FEATURES 0x041B Some((2, 5)), Status;
    READ_REMOTE_EXTENDED_FEATURES 0x041C Some((2, 6)), Status;
    READ_REMOTE_VERSION 0x041D Some((2, 7)), Status;
    READ_CLOCK_OFFSET 0x041F Some((3, 0)), Status;
    IO_CAPABILITY_REQUEST_REPLY 0x042B Some((18, 7)), Complete;
    USER_CONFIRMATION_REQUEST_REPLY 0x042C Some((19, 0)), Complete;
    USER_CONFIRMATION_REQUEST_NEGATIVE_REPLY 0x042D Some((19, 1)), Complete;
    USER_PASSKEY_REQUEST_REPLY 0x042E Some((19, 2)), Complete;
    USER_PASSKEY_REQUEST_NEGATIVE_REPLY 0x042F Some((19, 3)), Complete;
    IO_CAPABILITY_REQUEST_NEGATIVE_REPLY 0x0434 Some((20, 3)), Complete;

    SNIFF_MODE 0x0803 Some((4, 2)), Status;
    EXIT_SNIFF_MODE 0x0804 Some((4, 3)), Status;
    ROLE_DISCOVERY 0x0809 Some((4, 7)), Complete;
    SWITCH_ROLE 0x080B Some((5, 0)), Status;
    READ_LINK_POLICY 0x080C Some((5, 1)), Complete;
    WRITE_LINK_POLICY 0x080D Some((5, 2)), Complete;
    READ_DEFAULT_LINK_POLICY 0x080E Some((5, 3)), Complete;
    WRITE_DEFAULT_LINK_POLICY 0x080F Some((5, 4)), Complete;
    SNIFF_SUBRATING 0x0811 Some((17, 4)), Complete;

    SET_EVENT_MASK 0x0C01 Some((5, 6)), Complete;
    RESET 0x0C03 Some((5, 7)), Complete;
    SET_EVENT_FILTER 0x0C05 Some((6, 0)), Complete;
    FLUSH 0x0C08 Some((6, 1)), Complete;
    WRITE_LOCAL_NAME 0x0C13 Some((7, 0)), Complete;
    READ_LOCAL_NAME 0x0C14 Some((7, 1)), Complete;
    READ_CONNECTION_ACCEPT_TIMEOUT 0x0C15 Some((7, 2)), Complete;
    WRITE_CONNECTION_ACCEPT_TIMEOUT 0x0C16 Some((7, 3)), Complete;
    READ_PAGE_TIMEOUT 0x0C17 Some((7, 4)), Complete;
    WRITE_PAGE_TIMEOUT 0x0C18 Some((7, 5)), Complete;
    READ_SCAN_ENABLE 0x0C19 Some((7, 6)), Complete;
    WRITE_SCAN_ENABLE 0x0C1A Some((7, 7)), Complete;
    READ_PAGE_SCAN_ACTIVITY 0x0C1B Some((8, 0)), Complete;
    WRITE_PAGE_SCAN_ACTIVITY 0x0C1C Some((8, 1)), Complete;
    READ_INQUIRY_SCAN_ACTIVITY 0x0C1D Some((8, 2)), Complete;
    WRITE_INQUIRY_SCAN_ACTIVITY 0x0C1E Some((8, 3)), Complete;
    READ_CLASS_OF_DEVICE 0x0C23 Some((9, 0)), Complete;
    WRITE_CLASS_OF_DEVICE 0x0C24 Some((9, 1)), Complete;
    READ_VOICE_SETTING 0x0C25 Some((9, 2)), Complete;
    WRITE_VOICE_SETTING 0x0C26 Some((9, 3)), Complete;
    READ_AUTOMATIC_FLUSH_TIMEOUT 0x0C27 Some((9, 4)), Complete;
    WRITE_AUTOMATIC_FLUSH_TIMEOUT 0x0C28 Some((9, 5)), Complete;
    READ_TRANSMIT_POWER_LEVEL 0x0C2D Some((10, 2)), Complete;
    READ_LINK_SUPERVISION_TIMEOUT 0x0C36 Some((11, 0)), Complete;
    WRITE_LINK_SUPERVISION_TIMEOUT 0x0C37 Some((11, 1)), Complete;
    READ_CURRENT_IAC_LAP 0x0C39 Some((11, 3)), Complete;
    WRITE_CURRENT_IAC_LAP 0x0C3A Some((11, 4)), Complete;
    SET_AFH_HOST_CHANNEL_CLASSIFICATION 0x0C3F Some((12, 1)), Complete;
    READ_INQUIRY_SCAN_TYPE 0x0C42 Some((12, 4)), Complete;
    WRITE_INQUIRY_SCAN_TYPE 0x0C43 Some((12, 5)), Complete;
    READ_INQUIRY_MODE 0x0C44 Some((12, 6)), Complete;
    WRITE_INQUIRY_MODE 0x0C45 Some((12, 7)), Complete;
    READ_PAGE_SCAN_TYPE 0x0C46 Some((13, 0)), Complete;
    WRITE_PAGE_SCAN_TYPE 0x0C47 Some((13, 1)), Complete;
    READ_EXTENDED_INQUIRY_RESPONSE 0x0C51 Some((17, 0)), Complete;
    WRITE_EXTENDED_INQUIRY_RESPONSE 0x0C52 Some((17, 1)), Complete;
    READ_SIMPLE_PAIRING_MODE 0x0C55 Some((17, 5)), Complete;
    WRITE_SIMPLE_PAIRING_MODE 0x0C56 Some((17, 6)), Complete;
    READ_INQUIRY_RESPONSE_TX_POWER 0x0C58 Some((18, 0)), Complete;
    WRITE_INQUIRY_TX_POWER 0x0C59 Some((18, 1)), Complete;
    SEND_KEYPRESS_NOTIFICATION 0x0C60 Some((20, 2)), Complete;
    SET_EVENT_MASK_PAGE_2 0x0C63 Some((22, 2)), Complete;
    READ_SECURE_CONNECTIONS_HOST_SUPPORT 0x0C79 Some((32, 2)), Complete;
    WRITE_SECURE_CONNECTIONS_HOST_SUPPORT 0x0C7A Some((32, 3)), Complete;

    READ_LOCAL_VERSION 0x1001 Some((14, 3)), Complete;
    READ_LOCAL_SUPPORTED_COMMANDS 0x1002 None, Complete;
    READ_LOCAL_SUPPORTED_FEATURES 0x1003 Some((14, 5)), Complete;
    READ_LOCAL_EXTENDED_FEATURES 0x1004 Some((14, 6)), Complete;
    READ_BUFFER_SIZE 0x1005 Some((14, 7)), Complete;
    READ_BD_ADDR 0x1009 Some((15, 1)), Complete;

    READ_FAILED_CONTACT_COUNTER 0x1401 Some((15, 2)), Complete;
    RESET_FAILED_CONTACT_COUNTER 0x1402 Some((15, 3)), Complete;
    READ_LINK_QUALITY 0x1403 Some((15, 4)), Complete;
    READ_RSSI 0x1405 Some((15, 5)), Complete;
    READ_AFH_CHANNEL_MAP 0x1406 Some((15, 6)), Complete;
    READ_CLOCK 0x1407 Some((15, 7)), Complete;
    READ_ENCRYPTION_KEY_SIZE 0x1408 Some((20, 4)), Complete;
}

/// What is known of a command
pub fn info(opcode: u16) -> Option<&'static Info> {
    ALL.iter().find(|i| i.opcode == opcode)
}
