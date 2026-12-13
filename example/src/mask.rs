//! Safe rendering of secret values.
//!
//! Application logs are frequently shipped to third-party systems. This example
//! never prints a secret value by default; it prints a masked form that keeps
//! enough shape to identify the secret without revealing it.

/// Mask a secret for safe logging.
///
/// Empty values render as `<empty>`. Short values are fully masked. Longer values
/// keep their first four characters so an operator can tell two secrets apart.
#[must_use]
pub fn mask(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    match chars.len() {
        0 => "<empty>".to_string(),
        1..=8 => "*".repeat(chars.len()),
        _ => {
            let head: String = chars.iter().take(4).collect();
            format!("{head}{}", "*".repeat(chars.len() - 4))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_reported() {
        assert_eq!(mask(""), "<empty>");
    }

    #[test]
    fn short_values_are_fully_masked() {
        assert_eq!(mask("abc"), "***");
        assert_eq!(mask("12345678"), "********");
    }

    #[test]
    fn long_values_keep_a_short_prefix() {
        let value = "postgres://user:pass@host/db";
        let masked = mask(value);
        assert!(masked.starts_with("post"));
        assert_eq!(masked.chars().count(), value.chars().count());
        assert!(masked.chars().skip(4).all(|c| c == '*'));
    }

    #[test]
    fn masked_output_never_contains_the_tail() {
        let value = "supersecret-tail";
        let masked = mask(value);
        assert!(!masked.contains("secret-tail"));
    }
}
