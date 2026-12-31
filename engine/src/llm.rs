//! Runs SmolLM2 on this computer through llama.cpp.
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::path::Path;

const CTX: u32 = 4096;

pub struct Llm {
    backend: LlamaBackend,
    model: LlamaModel,
}

/// One turn of the chat: who speaks, and what they say.
pub type Turn = (&'static str, String);

/// False on processors that would crash inside llama.cpp.
pub fn supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("bmi2");
    #[cfg(not(target_arch = "x86_64"))]
    true
}

impl Llm {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut backend = LlamaBackend::init().map_err(|e| e.to_string())?;
        backend.void_logs();
        let model = LlamaModel::load_from_file(&backend, path, &LlamaModelParams::default())
            .map_err(|e| e.to_string())?;
        Ok(Self { backend, model })
    }

    /// Writes an answer. The first try is the likeliest one, and later `tries`
    /// vary it. `on_text` gets each new piece and returns false to stop.
    pub fn generate(
        &self,
        turns: &[Turn],
        max_tokens: usize,
        tries: u32,
        mut on_text: impl FnMut(&str) -> bool,
    ) -> Result<String, String> {
        let vocab = self.model.vocab();
        // The words of a turn are never read as control tokens, whatever the note says.
        let mut tokens = Vec::new();
        for (role, text) in turns {
            tokens.extend(vocab.tokenize(format!("<|im_start|>{role}\n").as_bytes(), false, true));
            tokens.extend(vocab.tokenize(text.as_bytes(), false, false));
            tokens.extend(vocab.tokenize(b"<|im_end|>\n", false, true));
        }
        tokens.extend(vocab.tokenize(b"<|im_start|>assistant\n", false, true));
        if tokens.len() + max_tokens > CTX as usize {
            return Err("too long".into());
        }

        let threads =
            std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8)) as i32;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(CTX))
            .with_n_batch(CTX)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let mut ctx = self
            .model
            .new_context(&self.backend, params)
            .map_err(|e| e.to_string())?;
        let mut batch = LlamaBatch::new(CTX as usize, 1);
        batch
            .add_sequence(&tokens, 0, false)
            .map_err(|e| e.to_string())?;
        ctx.decode(&mut batch).map_err(|e| e.to_string())?;

        let mut sampler = match tries {
            0 => LlamaSampler::greedy(),
            n => LlamaSampler::chain_simple([
                LlamaSampler::top_k(20),
                LlamaSampler::temp(0.4),
                LlamaSampler::dist(n),
            ]),
        };
        let mut out = String::new();
        let mut bytes: Vec<u8> = Vec::new();
        for pos in (tokens.len() as i32..).take(max_tokens) {
            let token = sampler.sample(&ctx, batch.n_tokens() - 1);
            if vocab.is_eog(token) {
                break;
            }
            bytes.extend(vocab.token_to_piece(token, false, None));
            // A character can span tokens, so only pass on whole ones.
            let whole = match std::str::from_utf8(&bytes) {
                Ok(_) => bytes.len(),
                Err(e) => e.valid_up_to(),
            };
            let piece = String::from_utf8_lossy(&bytes[..whole]).into_owned();
            bytes.drain(..whole);
            if !piece.is_empty() {
                out.push_str(&piece);
                if !on_text(&piece) {
                    break;
                }
            }
            batch.clear();
            batch
                .add(token, pos, &[0], true)
                .map_err(|e| e.to_string())?;
            ctx.decode(&mut batch).map_err(|e| e.to_string())?;
        }
        Ok(out.trim().to_string())
    }
}
