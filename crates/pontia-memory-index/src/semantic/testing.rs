use super::*;
use pontia_embed::{DIM, quantize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct Mock {
    pub batches: Mutex<Vec<Vec<String>>>,
    pub fail: AtomicBool,
    pub hold: AtomicBool,
    pub release: Notify,
}

fn vector(value: f32) -> Vec<f32> {
    let mut v = vec![0.; DIM];
    v[0] = value;
    v[1] = (1. - value * value).sqrt();
    v
}

impl Mock {
    pub(super) fn query(&self, _: &str) -> Option<Vec<f32>> {
        (!self.fail.load(Ordering::SeqCst)).then(|| vector(1.))
    }

    pub(super) async fn encode(
        &self,
        texts: Vec<String>,
    ) -> std::result::Result<Vec<Vec<Vec<u8>>>, String> {
        self.batches.lock().unwrap().push(texts.clone());
        if self.hold.load(Ordering::SeqCst) {
            self.release.notified().await;
        }
        if self.fail.load(Ordering::SeqCst) {
            return Err("worker stopped".into());
        }
        Ok(texts
            .iter()
            .map(|text| {
                let values = match text.as_str() {
                    "seed" => vec![0.05, 0.55, 0.4],
                    "runner" => vec![0.56],
                    "outside" => vec![1.0],
                    "top" => vec![0.85],
                    "tail" => vec![0.35],
                    _ => vec![0.28],
                };
                values
                    .into_iter()
                    .map(|v| quantize(&vector(v)).unwrap())
                    .collect()
            })
            .collect())
    }
}

pub async fn process_writes(pool: &SqlitePool, search: &SemanticSearch) -> sqlx::Result<bool> {
    batch(pool, search, false).await
}
