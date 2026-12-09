/// Trace and span IDs as lowercase hex. Missing or all-zero IDs are empty.
pub fn hex_id(bytes: &[u8]) -> String {
    if bytes.iter().all(|byte| *byte == 0) {
        return String::new();
    }
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::hex_id;

    #[test]
    fn encodes_and_blanks_zero() {
        assert_eq!(hex_id(&[0x0a, 0xff]), "0aff");
        assert_eq!(hex_id(&[0, 0]), "");
        assert_eq!(hex_id(&[]), "");
    }
}
