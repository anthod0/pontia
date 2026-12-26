use sqlx::SqliteConnection;

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x323af |
        0x3041..=0x3096 | 0x30a1..=0x30fa | 0x30fc | 0xff66..=0xff9f |
        0xac00..=0xd7a3 | 0x1100..=0x11ff | 0x3131..=0x318e)
}

pub fn tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if is_cjk(c) {
            let mut previous = c;
            let mut single = true;
            while let Some(next) = chars.next_if(|&n| is_cjk(n)) {
                tokens.push(String::from_iter([previous, next]));
                previous = next;
                single = false;
            }
            if single {
                tokens.push(c.to_string());
            }
        } else if c.is_alphanumeric() {
            let mut word = c.to_string();
            while let Some(next) = chars.next_if(|&n| n.is_alphanumeric() && !is_cjk(n)) {
                word.push(next);
            }
            tokens.push(word.to_lowercase());
        }
    }
    tokens
}

pub async fn index(conn: &mut SqliteConnection, rowid: i64, content: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT OR REPLACE INTO bot_memory_fts(rowid, content) VALUES (?, ?)")
        .bind(rowid)
        .bind(tokens(content).join(" "))
        .execute(conn)
        .await?;
    Ok(())
}

pub(super) async fn backfill(conn: &mut SqliteConnection) -> sqlx::Result<()> {
    let mut after = 0;
    loop {
        let rows = sqlx::query_as::<_, (i64, String)>(
            "SELECT rowid, content FROM bot_memories WHERE kind <> 'user' AND rowid > ? ORDER BY rowid LIMIT 100"
        ).bind(after).fetch_all(&mut *conn).await?;
        if rows.is_empty() {
            return Ok(());
        }
        for (rowid, content) in rows {
            index(conn, rowid, &content).await?;
            after = rowid;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_scripts_and_boundaries() {
        assert_eq!(
            tokens("部署到Rust2026，日・カタカナ 한국어! Go"),
            [
                "部署", "署到", "rust2026", "日", "カタ", "タカ", "カナ", "한국", "국어", "go"
            ]
        );
        assert_eq!(tokens("中A文 123_ABC"), ["中", "a", "文", "123", "abc"]);
        assert!(tokens(" *\":() ").is_empty());
    }
}
