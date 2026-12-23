//! BD_ADDR as text, most significant byte first (as printed)

/// "XX:XX:XX:XX:XX:XX"
pub fn addr_str(a: &[u8; 6]) -> String {
    a.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

/// Parses "XX:XX:XX:XX:XX:XX" (or with '-')
pub fn parse_addr(s: &str) -> Option<[u8; 6]> {
    let parts: Vec<&str> = s.trim().split([':', '-']).collect();
    if parts.len() != 6 {
        return None;
    }
    let mut a = [0u8; 6];
    for (i, part) in parts.iter().enumerate() {
        if part.len() != 2 {
            return None;
        }
        a[i] = u8::from_str_radix(part, 16).ok()?;
    }
    Some(a)
}
