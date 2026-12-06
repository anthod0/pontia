use std::borrow::Cow;

const QUOTE_CHARACTER_LIMIT: usize = 2000;
const OPEN: &str = "<user_quote ";
const CLOSE: &str = "</user_quote>";

/// The quoted Bot chat message ID.
pub(crate) struct Target(pub String);

/// Normalize new user input only; stored messages and retries keep their original content.
pub(crate) fn user_input(content: &str) -> (Cow<'_, str>, Option<Target>) {
    let Some(quote) = Quote::parse(content) else {
        return (Cow::Borrowed(content), None);
    };
    let normalized = if !quote.file && quote.characters > QUOTE_CHARACTER_LIMIT {
        let (head, _) = quote.split_at(QUOTE_CHARACTER_LIMIT);
        Cow::Owned(quote.render(&format!("{head}…"), true, ""))
    } else {
        Cow::Borrowed(content)
    };
    (normalized, Some(quote.target))
}

pub(crate) struct Quote<'a> {
    content: &'a str,
    attributes: &'a str,
    text: &'a str,
    after: &'a str,
    pub target: Target,
    excerpt: bool,
    file: bool,
    characters: usize,
}

impl<'a> Quote<'a> {
    fn parse(content: &'a str) -> Option<Self> {
        let (attributes, rest) = content.strip_prefix(OPEN)?.split_once('>')?;
        let (target, excerpt, file) = quote_attributes(attributes)?;
        let (text, after) = rest.split_once(CLOSE)?;
        if text.is_empty() || after.strip_prefix('\n')?.trim().is_empty() {
            return None;
        }
        let mut remaining = text;
        let mut characters = 0;
        while !remaining.is_empty() {
            remaining = next_character(remaining)?.1;
            characters += 1;
        }
        Some(Self {
            content,
            attributes,
            text,
            after,
            target,
            excerpt,
            file,
            characters,
        })
    }

    pub(crate) fn for_prompt(content: &'a str) -> Option<Self> {
        let quote = Self::parse(content)?;
        let auto_truncated =
            quote.characters == QUOTE_CHARACTER_LIMIT + 1 && quote.text.ends_with('…');
        (!quote.file && (!quote.excerpt || auto_truncated) && quote.characters > 120)
            .then_some(quote)
    }

    fn split_at(&self, characters: usize) -> (&'a str, &'a str) {
        let mut rest = self.text;
        for _ in 0..characters {
            rest = next_character(rest).expect("validated quote text").1;
        }
        self.text.split_at(self.text.len() - rest.len())
    }

    fn render(&self, text: &str, excerpt: bool, omitted: &str) -> String {
        let excerpt = if excerpt && !self.excerpt {
            " excerpt=\"true\""
        } else {
            ""
        };
        format!(
            "{OPEN}{}{excerpt}{omitted}>{text}{CLOSE}{}",
            self.attributes, self.after
        )
    }

    pub(crate) fn format_for_prompt(&self, in_context: bool) -> Cow<'a, str> {
        if in_context {
            let (mut rest, _) = self.split_at(120);
            let mut lead = String::new();
            while !rest.is_empty() {
                let (character, after) = next_character(rest).expect("validated quote text");
                if character.is_whitespace() {
                    if !lead.is_empty() && !lead.ends_with(' ') {
                        lead.push(' ');
                    }
                } else {
                    lead.push_str(&rest[..rest.len() - after.len()]);
                }
                rest = after;
            }
            self.render(
                &format!("{}…", lead.trim_end()),
                false,
                " omitted=\"in_context\"",
            )
            .into()
        } else if self.characters > 450 {
            let (head, _) = self.split_at(300);
            let (_, tail) = self.split_at(self.characters - 150);
            self.render(
                &format!("{head}\n…\n{tail}"),
                true,
                " omitted=\"truncated\"",
            )
            .into()
        } else {
            self.content.into()
        }
    }
}

/// Returns the target, whether the quote is an excerpt, and whether it quotes a file of the message.
fn quote_attributes(mut attributes: &str) -> Option<(Target, bool, bool)> {
    let mut target = None;
    let mut speaker = None;
    let mut file_path = false;
    let mut excerpt = false;
    while !attributes.trim().is_empty() {
        let (name, rest) = attributes.trim_start().split_once('=')?;
        let rest = rest.trim_start();
        let delimiter = rest.chars().next()?;
        if !matches!(delimiter, '\'' | '"') {
            return None;
        }
        let (value, rest) = rest[1..].split_once(delimiter)?;
        let mut encoded = value;
        let mut value = String::new();
        while !encoded.is_empty() {
            let (character, rest) = next_character(encoded)?;
            value.push(character);
            encoded = rest;
        }
        match name.trim_end() {
            "message_id" if target.is_none() => {
                let id = value.strip_prefix("bmsg_")?;
                let uuid = uuid::Uuid::parse_str(id).ok()?;
                if uuid.get_version_num() != 7
                    || uuid.get_variant() != uuid::Variant::RFC4122
                    || uuid.to_string() != id
                {
                    return None;
                }
                target = Some(Target(value));
            }
            "speaker" if speaker.is_none() && matches!(value.as_str(), "User" | "Bot") => {
                speaker = Some(value)
            }
            "path" if !file_path && value.starts_with('/') => file_path = true,
            "excerpt" if !excerpt && value == "true" => excerpt = true,
            _ => return None,
        }
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        attributes = rest;
    }
    let (target, speaker) = (target?, speaker?);
    if file_path && (speaker != "Bot" || excerpt) {
        return None;
    }
    Some((target, excerpt, file_path))
}

fn next_character(text: &str) -> Option<(char, &str)> {
    match text.chars().next()? {
        '<' => None,
        '&' => {
            let (entity, rest) = text[1..].split_once(';')?;
            let character = match entity {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = if let Some(hex) = entity.strip_prefix("#x") {
                        u32::from_str_radix(hex, 16).ok()?
                    } else {
                        entity.strip_prefix('#')?.parse().ok()?
                    };
                    char::from_u32(number)?
                }
            };
            Some((character, rest))
        }
        character => Some((character, &text[character.len_utf8()..])),
    }
}
