//! API values as the console writes them: `enabled` as `Enabled`,
//! `round_robin` as `Round robin`, `PENDING_VALIDATION` as `Pending
//! validation`. The one place that turns an enum value into words.

/// `raw` with its first letter in upper case and the rest as it is:
/// `enabled` as `Enabled`, `configuring-log-exports` as
/// `Configuring-log-exports`.
pub fn capitalize(raw: &str) -> String {
    let mut chars = raw.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `raw` with each `_`, `-` and `.` as a space, then [`capitalize`]d; the
/// rest keeps its case: `active_impaired` as `Active impaired`,
/// `create-failed` as `Create failed`.
pub fn spaced(raw: &str) -> String {
    capitalize(&raw.replace(['_', '-', '.'], " "))
}

/// `raw` in lower case, then [`spaced`]: `PENDING_VALIDATION` as `Pending
/// validation`, `ESSENTIALS` as `Essentials`.
pub fn sentence(raw: &str) -> String {
    spaced(&raw.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capitalize_changes_only_the_first_letter() {
        assert_eq!(capitalize("enabled"), "Enabled");
        assert_eq!(
            capitalize("configuring-log-exports"),
            "Configuring-log-exports"
        );
        assert_eq!(capitalize("iPhone"), "IPhone");
        assert_eq!(capitalize(""), "");
    }

    #[test]
    fn spaced_turns_separators_into_spaces_and_keeps_case() {
        assert_eq!(spaced("active_impaired"), "Active impaired");
        assert_eq!(spaced("create-failed"), "Create failed");
        assert_eq!(spaced("ipv4.only"), "Ipv4 only");
        assert_eq!(spaced("STANDARD_IA"), "STANDARD IA");
    }

    #[test]
    fn sentence_lowers_every_word_but_the_first_letter() {
        assert_eq!(sentence("PENDING_VALIDATION"), "Pending validation");
        assert_eq!(sentence("INFREQUENT_ACCESS"), "Infrequent access");
        assert_eq!(sentence("ESSENTIALS"), "Essentials");
        assert_eq!(sentence(""), "");
    }
}
