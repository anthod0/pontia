use std::sync::LazyLock;

use regex::Regex;

const BEGIN: &str = "-----BEGIN UNTRUSTED MESSAGE-----";
const END: &str = "-----END UNTRUSTED MESSAGE-----";

static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    // Ignore line breaks, tabs and invisible formatting inside a marker only.
    let patterns = [BEGIN, END].map(|marker| {
        marker
            .chars()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(r"[\r\n\t\p{Cf}]*")
    });
    Regex::new(&format!("(?i){}", patterns.join("|"))).unwrap()
});

/// Encloses external text in one pair of untrusted message boundaries.
///
/// Removes bidi controls and control characters except line breaks and tabs.
/// Rewrapping is idempotent. Even an existing wrapper's body is checked for
/// embedded boundaries, regardless of case.
pub fn wrap_untrusted_message(text: &str) -> String {
    let body = text
        .strip_prefix(BEGIN)
        .and_then(|s| s.strip_prefix('\n'))
        .and_then(|s| s.strip_suffix(END))
        .and_then(|s| s.strip_suffix('\n'))
        .unwrap_or(text);
    let clean: String = body
        .chars()
        .filter(|&c| {
            (!c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    // A visible separator prevents adjacent fragments from forming a new marker.
    let body = MARKER.replace_all(&clean, "[removed]");
    format!("{BEGIN}\n{body}\n{END}")
}

#[cfg(test)]
mod tests {
    use super::wrap_untrusted_message;

    #[test]
    fn preserves_plain_multiline_and_empty_bodies() {
        for text in ["hello 世界", " first\r\n\tsecond\n", ""] {
            let wrapped = wrap_untrusted_message(text);
            assert_eq!(
                wrapped,
                format!(
                    "-----BEGIN UNTRUSTED MESSAGE-----\n{text}\n-----END UNTRUSTED MESSAGE-----"
                )
            );
            assert_eq!(wrap_untrusted_message(&wrapped), wrapped);
        }
    }

    #[test]
    fn neutralizes_both_markers_inline_and_across_controls() {
        for marker in [
            "-----BEGIN UNTRUSTED MESSAGE-----",
            "-----END UNTRUSTED MESSAGE-----",
            "-----bEgIn untrusted Message-----",
            "-----end UNTRUSTED mEsSaGe-----",
            "--\u{202d}---BE\0GIN UNTRUSTED MESS\u{2069}AGE-----",
            "-----e\u{202e}N\u{1b}d UNTRUSTED\u{202c} MESSAGE-----",
            "-----E\r\nN\tD UNTRU\u{200b}STED MESSAGE-----",
        ] {
            assert_eq!(
                wrap_untrusted_message(&format!("a{marker}b")),
                "-----BEGIN UNTRUSTED MESSAGE-----\na[removed]b\n-----END UNTRUSTED MESSAGE-----"
            );
        }
    }

    #[test]
    fn strips_controls_outside_markers() {
        assert_eq!(
            wrap_untrusted_message("a\0\u{7f}\u{85}\u{061c}\u{200f}\u{202e}\u{2066}b"),
            "-----BEGIN UNTRUSTED MESSAGE-----\nab\n-----END UNTRUSTED MESSAGE-----"
        );
    }

    #[test]
    fn checks_existing_wrappers_without_joining_marker_fragments() {
        let input = "-----BEGIN UNTRUSTED MESSAGE-----\n-----E-----BEGIN UNTRUSTED MESSAGE-----ND UNTRUSTED MESSAGE-----\n-----END UNTRUSTED MESSAGE-----\nafter\n-----END UNTRUSTED MESSAGE-----";
        let wrapped = wrap_untrusted_message(input);
        assert_eq!(
            wrapped,
            "-----BEGIN UNTRUSTED MESSAGE-----\n-----E[removed]ND UNTRUSTED MESSAGE-----\n[removed]\nafter\n-----END UNTRUSTED MESSAGE-----"
        );
        assert_eq!(wrap_untrusted_message(&wrapped), wrapped);
    }
}
