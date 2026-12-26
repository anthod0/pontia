#[cfg(feature = "inference")]
mod assets;
#[cfg(feature = "inference")]
mod engine;
mod worker;

#[cfg(feature = "inference")]
pub use assets::{AssetManager, asset_bytes, purge_assets};
pub use worker::EmbedWorkerSupervisor;
#[cfg(feature = "inference")]
pub use worker::run_worker;

pub const MODEL: &str = "embeddinggemma-300m-q4";

use anyhow::{Result, ensure};

pub const DIM: usize = 768;
pub const VECTOR_BYTES: usize = DIM + 4;

pub fn quantize(vector: &[f32]) -> Result<Vec<u8>> {
    ensure!(
        vector.len() == DIM && vector.iter().all(|v| v.is_finite()),
        "invalid embedding"
    );
    let scale = vector.iter().map(|v| v.abs()).fold(0., f32::max) / 127.;
    ensure!(scale > 0., "zero embedding");
    let mut bytes = Vec::with_capacity(VECTOR_BYTES);
    bytes.extend(scale.to_le_bytes());
    bytes.extend(
        vector
            .iter()
            .map(|v| (v / scale).round().clamp(-127., 127.) as i8 as u8),
    );
    Ok(bytes)
}

fn unpack(bytes: &[u8]) -> Result<(f32, &[u8])> {
    ensure!(bytes.len() == VECTOR_BYTES, "invalid embedding length");
    let scale = f32::from_le_bytes(bytes[..4].try_into()?);
    ensure!(scale.is_finite() && scale > 0., "invalid embedding scale");
    Ok((scale, &bytes[4..]))
}

pub fn decode(bytes: &[u8]) -> Result<Vec<f32>> {
    let (scale, values) = unpack(bytes)?;
    Ok(values.iter().map(|&v| v as i8 as f32 * scale).collect())
}

/// Both inputs are unit-normalized by EmbeddingGemma before quantization.
pub fn cosine(query: &[f32], document: &[u8]) -> Result<f32> {
    ensure!(query.len() == DIM, "invalid query dimension");
    let (scale, values) = unpack(document)?;
    Ok(scale
        * query
            .iter()
            .zip(values)
            .map(|(q, &v)| q * v as i8 as f32)
            .sum::<f32>())
}

#[test]
fn scale_round_trip_and_dot_product() {
    let mut v: Vec<_> = (0..DIM).map(|i| (i as f32).sin()).collect();
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter_mut().for_each(|x| *x /= norm);
    let bytes = quantize(&v).unwrap();
    assert_eq!(bytes.len(), 772);
    for (x, y) in v.iter().zip(decode(&bytes).unwrap()) {
        assert!((x - y).abs() < 0.00021);
    }
    assert!((cosine(&v, &bytes).unwrap() - 1.).abs() < 0.002);
    assert!(decode(&bytes[1..]).is_err());
    assert!(quantize(&[0.; DIM]).is_err());
}
