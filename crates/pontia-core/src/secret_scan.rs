//! Credential detection shared by outbound replies and log sanitizers.

use std::{ops::Range, sync::LazyLock};

use regex::Regex;

const MIN_CREDENTIAL_ENTROPY: f64 = 3.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    PrivateKey,
    ApiKey,
    AccessToken,
    Credential,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::PrivateKey => "private key",
            Self::ApiKey => "API key",
            Self::AccessToken => "access token",
            Self::Credential => "credential",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub category: Category,
    pub range: Range<usize>,
}

struct Rule {
    category: Category,
    keywords: &'static [&'static str],
    pattern: Regex,
}

impl Rule {
    fn new(category: Category, keywords: &'static [&'static str], pattern: &str) -> Self {
        Self {
            category,
            keywords,
            pattern: Regex::new(pattern).unwrap(),
        }
    }
}

static RULES: LazyLock<[Rule; 4]> = LazyLock::new(|| {
    [
        Rule::new(
            Category::PrivateKey,
            &["private key"],
            r"(?i)(-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----(?:\r?\n(?:Proc-Type: [^\r\n]+\r?\nDEK-Info: [^\r\n]+\r?\n\r?\n)?[A-Za-z0-9+/=]+(?:\r?\n[A-Za-z0-9+/=]+)*\r?\n-----END (?:[A-Z0-9 ]+ )?PRIVATE KEY-----)?)",
        ),
        Rule::new(
            Category::ApiKey,
            &["sk-", "akia", "aiza", "xai-", "sk_live_", "rk_live_"],
            r"(?x)\b( sk-[A-Za-z0-9_-]{16,} | AKIA[A-Z0-9]{16}\b | AIza[A-Za-z0-9_-]{35}
                | xai-[A-Za-z0-9_-]{16,} | [sr]k_live_[A-Za-z0-9]{16,})",
        ),
        Rule::new(
            Category::AccessToken,
            &[
                "ghp_",
                "gho_",
                "ghu_",
                "ghs_",
                "ghr_",
                "github_pat_",
                "eyj",
                "ptr_v1_",
                "xox",
            ],
            r"(?x)\b( gh[pousr]_[A-Za-z0-9]{16,} | github_pat_[A-Za-z0-9_]{16,}
                | eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+
                | ptr_v1_[A-Za-z0-9_-]{16,} | xox[baprs]-[A-Za-z0-9-]{16,})",
        ),
        Rule::new(
            Category::Credential,
            &[
                "bearer", "apikey", "api_key", "api-key", "token", "secret", "password",
            ],
            r#"(?ix)\b(?:bearer[\t\x20]+
                | (?:[a-z0-9]+_)*(?:api[_-]?key|(?:(?:access|refresh|id)[_-]?)?token
                    |(?:client[_-]?)?secret|password)["']?[\t\x20]*[:=][\t\x20]*)
                (?: "((?:[^"\\\r\n]|\\.){16,})"
                  | '((?:[^'\\\r\n]|\\.){16,})'
                  | ([^\s"'&<>,;()\[\]{}`\#]{16,}))"#,
        ),
    ]
});

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)^ (?:
            AKIA IOSFODNN7EXAMPLE
            | (?:sk-(?:ant-|proj-)?|xai-|gh[pousr]_|github_pat_|[sr]k_live_|xox[baprs]-|ptr_v1_)?(?:example|sample|dummy|placeholder)+
            | \$ [a-z_][a-z0-9_]* | \$\{[a-z_][a-z0-9_]*\}
            | <[a-z0-9_-]+> | \{\{[^{}]+\}\}
            | (?:replace[_-]with[_-])?(?:your|replace|insert)[_-](?:api[_-])?(?:key|token|secret|password)(?:[_-]here)?
            | (?:example|sample|dummy|placeholder|changeme)[_-]?(?:api[_-]?)?(?:key|token|secret|password)?(?:[_-]here)?
        ) $",
    ).unwrap()
});

fn entropy(value: &str) -> f64 {
    let mut counts = [0usize; 256];
    for byte in value.bytes() {
        counts[usize::from(byte)] += 1;
    }
    counts
        .into_iter()
        .filter(|&n| n > 0)
        .map(|n| {
            let p = n as f64 / value.len() as f64;
            -p * p.log2()
        })
        .sum()
}

/// Returns byte ranges in source order. Independent rules may overlap.
pub fn scan(text: &str) -> Vec<Finding> {
    let lowercase = text.to_ascii_lowercase();
    let mut findings = Vec::new();
    for rule in RULES.iter() {
        if !rule.keywords.iter().any(|k| lowercase.contains(k)) {
            continue;
        }
        for captures in rule.pattern.captures_iter(text) {
            let value = captures.iter().skip(1).flatten().next().unwrap();
            if PLACEHOLDER.is_match(value.as_str()) {
                continue;
            }
            if rule.category == Category::Credential
                && entropy(value.as_str()) < MIN_CREDENTIAL_ENTROPY
            {
                continue;
            }
            findings.push(Finding {
                category: rule.category,
                range: value.range(),
            });
        }
    }
    findings.sort_by_key(|f| f.range.start);
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_formats_report_the_full_value_in_utf8_text() {
        use Category::*;
        let cases = [
            (PrivateKey, ["-----BEGIN ", "OPENSSH PRIVATE KEY-----"].concat()),
            (PrivateKey, ["-----BEGIN ", "PRIVATE KEY-----"].concat()),
            (PrivateKey, ["-----BEGIN ", "PRIVATE KEY-----\nABCDEFGHIJKLMQ==\n-----END ", "PRIVATE KEY-----"].concat()),
            (ApiKey, ["sk-proj-", "0123456789_abcdefghij-klmnopqrst"].concat()),
            (ApiKey, ["sk-ant-api03-", "0123456789_abcdefghij-klmnop"].concat()),
            (ApiKey, ["AKIA", "0123456789ABCDEF"].concat()),
            (ApiKey, ["AIza", "0123456789abcdefghijklmnopqrstuvwxy"].concat()),
            (ApiKey, ["xai-", "0123456789abcdefghij"].concat()),
            (ApiKey, ["sk_live_", "0123456789abcdefghijklmn"].concat()),
            (ApiKey, ["rk_live_", "0123456789abcdefghijklmn"].concat()),
            (AccessToken, ["ghp_", "0123456789abcdefghijklmnopqrstuvwxyz"].concat()),
            (AccessToken, ["gho_", "0123456789abcdefghijklmn"].concat()),
            (AccessToken, ["ghu_", "0123456789abcdefghijklmn"].concat()),
            (AccessToken, ["ghs_", "0123456789abcdefghijklmn"].concat()),
            (AccessToken, ["ghr_", "0123456789abcdefghijklmn"].concat()),
            (AccessToken, ["github_pat_", "ABCDEFG_0123456789abcdefghijklmn"].concat()),
            (AccessToken, ["xoxb-", "123456789012-987654321098-abcdefghijklmno"].concat()),
            (AccessToken, ["eyJ", "ABCDEFGHIJKLMNOP.abcdefghijklmnop.0123456789-abcdef"].concat()),
            (AccessToken, ["ptr_v1_", "01234567-89ab-7cde-8fab-0123456789ab_0123456789abcdefghijklmnopqrstuvwxyz-ABCDEF"].concat()),
        ];
        for (category, value) in cases {
            let prefix = "日志 «";
            let text = format!("{prefix}{value}».");
            assert_eq!(
                scan(&text),
                [Finding {
                    category,
                    range: prefix.len()..prefix.len() + value.len()
                }],
                "{value}"
            );
        }
    }

    #[test]
    fn generic_rules_extract_values_and_preserve_their_delimiters() {
        for (prefix, value, suffix) in [
            ("Authorization: bEaReR ", "0123456789abcdef", "\n"),
            ("?token=", "0123456789abcdef", "&page=1"),
            ("export MY_API_KEY=", "0123456789abcdef", ";"),
            (r#"{"client_secret": ""#, "0123!4567&89ab#cdef", r#""}"#),
            ("password: '", "0123+4567 89ab%cdé#ef&gh", "'"),
        ] {
            let text = format!("{prefix}{value}{suffix}");
            assert_eq!(
                scan(&text),
                [Finding {
                    category: Category::Credential,
                    range: prefix.len()..prefix.len() + value.len()
                }],
                "{text}"
            );
        }
    }

    #[test]
    fn ignores_development_text_and_sample_values() {
        for text in [
            "token: string",
            "export API_KEY=example",
            &["sk-", "exampleexampleexample"].concat(),
            &["token=github_pat_", "exampleexampleexample"].concat(),
            "Bearer $TOKEN",
            "Bearer authentication",
            "TOKEN=******",
            "?token=example",
            "password=aaaaaaaaaaaaaaaaaaaa",
            "token=your-api-key-here",
            "secret=\"<your-secret-here>\"",
            "Bearer $MY_GENERATED_API_CREDENTIAL",
            &["api_key=AKIA", "IOSFODNN7EXAMPLE"].concat(),
            "01234567-89ab-7cde-8fab-0123456789ab",
            "sha256: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "Rotate the API key before the token expires.",
        ] {
            assert!(scan(text).is_empty(), "{text}");
        }
    }
}
