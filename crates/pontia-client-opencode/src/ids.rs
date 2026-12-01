use rand::Rng;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const RANDOM_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
static CLOCK: Mutex<(u64, u64)> = Mutex::new((0, 0));

pub fn session() -> String {
    format!("ses_{}", identifier(true))
}

pub fn message() -> String {
    format!("msg_{}", identifier(false))
}

fn identifier(descending: bool) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock must follow Unix epoch")
        .as_millis() as u64;
    let mut clock = CLOCK.lock().expect("OpenCode identifier clock poisoned");
    let counter = if clock.0 == millis {
        clock.1 += 1;
        clock.1
    } else {
        *clock = (millis, 1);
        1
    };
    drop(clock);
    let current = millis.wrapping_mul(0x1000).wrapping_add(counter);
    let time = if descending { !current } else { current } & 0x0000_ffff_ffff_ffff;
    let mut value = format!("{time:012x}");
    let mut rng = rand::rng();
    for _ in 0..14 {
        value.push(RANDOM_CHARS[rng.random_range(0..RANDOM_CHARS.len())] as char);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_native_ids_with_the_expected_ordering_prefixes() {
        let first_message = message();
        let second_message = message();
        let first_session = session();
        let second_session = session();

        assert!(first_message.starts_with("msg_"));
        assert!(first_message < second_message);
        assert!(first_session.starts_with("ses_"));
        assert!(first_session > second_session);
        assert_eq!(first_message.len(), 30);
        assert_eq!(first_session.len(), 30);
    }
}
