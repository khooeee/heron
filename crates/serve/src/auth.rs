pub fn authorize(expected: Option<&str>, header: Option<&str>) -> bool {
    let Some(expected) = expected else {
        return true;
    };
    let Some(got) = header.and_then(|value| value.strip_prefix("Bearer ")) else {
        return false;
    };
    tokens_equal(expected, got)
}

fn tokens_equal(expected: &str, got: &str) -> bool {
    let expected = expected.as_bytes();
    let got = got.as_bytes();
    if expected.len() != got.len() {
        return false;
    }
    let mut diff = 0u8;
    for (left, right) in expected.iter().zip(got) {
        diff |= left ^ right;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_token_allows_requests() {
        assert!(authorize(None, None));
    }

    #[test]
    fn bearer_must_match() {
        assert!(authorize(Some("secret"), Some("Bearer secret")));
        assert!(!authorize(Some("secret"), Some("Bearer other")));
        assert!(!authorize(Some("secret"), Some("secret")));
        assert!(!authorize(Some("secret"), None));
    }
}
