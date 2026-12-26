use anyhow::{Context, Result, ensure};
use ort::{session::Session, value::Tensor};
use tokenizers::Tokenizer;

use crate::{DIM, assets::Assets, quantize};

const QUERY: &str = "task: search result | query: ";
const DOCUMENT: &str = "title: none | text: ";
const MAX: usize = 512;
const OVERLAP: usize = 64;

pub(crate) struct Engine {
    tokenizer: Tokenizer,
    header: Vec<u32>,
    eos: u32,
    session: Session,
}

fn encode(tokenizer: &Tokenizer, prefix: &str, text: &str) -> Result<Vec<u32>> {
    Ok(tokenizer
        .encode(format!("{prefix}{text}"), true)
        .map_err(anyhow::Error::from_boxed)?
        .get_ids()
        .to_vec())
}

fn windows(ids: &[u32], header: &[u32], eos: u32) -> Result<Vec<Vec<u32>>> {
    let mut body = ids
        .strip_prefix(header)
        .and_then(|v| v.strip_suffix(&[eos]))
        .context("unexpected Gemma document tokens")?;
    let width = MAX - header.len() - 1;
    let mut chunks = Vec::new();
    loop {
        chunks.push([header, &body[..body.len().min(width)], &[eos]].concat());
        if body.len() <= width {
            return Ok(chunks);
        }
        body = &body[width - OVERLAP..];
    }
}

fn truncate(mut ids: Vec<u32>, eos: u32) -> Result<Vec<u32>> {
    ensure!(ids.last() == Some(&eos), "missing Gemma EOS");
    if ids.len() > MAX {
        ids.truncate(MAX);
        ids[MAX - 1] = eos;
    }
    Ok(ids)
}

impl Engine {
    pub fn load(assets: Assets, threads: usize) -> Result<Self> {
        let mut tokenizer = Tokenizer::from_file(assets.model.join("tokenizer.json"))
            .map_err(anyhow::Error::from_boxed)?;
        tokenizer
            .with_padding(None)
            .with_truncation(None)
            .map_err(anyhow::Error::from_boxed)?;
        let eos = tokenizer
            .token_to_id("<eos>")
            .context("missing Gemma EOS")?;
        let mut header = encode(&tokenizer, DOCUMENT.trim_end(), "")?;
        ensure!(
            header.pop() == Some(eos) && header.len() < MAX - OVERLAP - 1,
            "invalid document prefix"
        );
        let env = ort::init_from(assets.library)?.build()?;
        let session = Session::builder(&env)?
            .with_intra_threads(threads)
            .map_err(ort::Error::<()>::from)?
            .with_inter_threads(1)
            .map_err(ort::Error::<()>::from)?
            .with_config_entry("session.intra_op.allow_spinning", "0")
            .map_err(ort::Error::<()>::from)?
            .with_config_entry("session.inter_op.allow_spinning", "0")
            .map_err(ort::Error::<()>::from)?
            .commit_from_file(assets.model.join("model_q4.onnx"))?;
        Ok(Self {
            tokenizer,
            header,
            eos,
            session,
        })
    }

    pub fn query(&mut self, text: &str) -> Result<Vec<f32>> {
        let ids = truncate(encode(&self.tokenizer, QUERY, text)?, self.eos)?;
        self.infer(&[ids])
    }

    pub fn document(&self, text: &str) -> Result<Vec<Vec<u32>>> {
        windows(
            &encode(&self.tokenizer, DOCUMENT, text)?,
            &self.header,
            self.eos,
        )
    }

    pub fn batch(&mut self, chunks: &[Vec<u32>]) -> Result<Vec<Vec<u8>>> {
        self.infer(chunks)?
            .as_chunks::<DIM>()
            .0
            .iter()
            .map(|v| quantize(v))
            .collect()
    }

    fn infer(&mut self, chunks: &[Vec<u32>]) -> Result<Vec<f32>> {
        let width = chunks.iter().map(Vec::len).max().context("empty batch")?;
        let shape = [chunks.len(), width];
        let mut ids = vec![0i64; chunks.len() * width];
        let mut mask = vec![0i64; ids.len()];
        for (row, chunk) in chunks.iter().enumerate() {
            for (col, &id) in chunk.iter().enumerate() {
                ids[row * width + col] = i64::from(id);
                mask[row * width + col] = 1;
            }
        }
        let outputs = self.session.run(ort::inputs![
            "input_ids" => Tensor::from_array((shape,ids))?,
            "attention_mask" => Tensor::from_array((shape,mask))?
        ])?;
        let (dims, data) = outputs["sentence_embedding"].try_extract_tensor::<f32>()?;
        ensure!(
            **dims == [chunks.len() as i64, DIM as i64] && data.iter().all(|v| v.is_finite()),
            "invalid Gemma output"
        );
        Ok(data.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_official_prompts_without_changing_text() -> Result<()> {
        let vocab = [
            ("task: search result | query: 示例".to_owned(), 0),
            ("title: none | text: 示例".to_owned(), 1),
        ];
        let model = tokenizers::models::wordlevel::WordLevel::builder()
            .vocab(vocab.into_iter().collect())
            .build()
            .unwrap();
        let tokenizer = Tokenizer::new(model);
        assert_eq!(encode(&tokenizer, QUERY, "示例")?, [0]);
        assert_eq!(encode(&tokenizer, DOCUMENT, "示例")?, [1]);
        Ok(())
    }

    #[test]
    fn exact_windows_and_query_eos() {
        let ids: Vec<_> = (2..1020).chain([1]).collect();
        let header = &ids[..6];
        let chunks = windows(&ids, header, 1).unwrap();
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].len(), 512);
        assert_eq!(&chunks[0][447..511], &chunks[1][6..70]);
        assert_eq!(&chunks[2][..6], header);
        assert_eq!(chunks[2].last(), Some(&1));
        assert_eq!(
            windows(&[&ids[..511], &[1]].concat(), header, 1)
                .unwrap()
                .len(),
            1
        );
        let query = truncate(ids, 1).unwrap();
        assert_eq!(query.len(), 512);
        assert_eq!(query[511], 1);
    }
}
