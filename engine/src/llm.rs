//! Runs SmolLM2 on this computer through llama.cpp.
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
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
        on_text: impl FnMut(&str) -> bool,
    ) -> Result<String, String> {
        let (last, before) = turns.split_last().ok_or("nothing to answer")?;
        self.chat(before)?
            .reply(&last.1, max_tokens, tries, on_text)
    }

    /// Reads the turns every reply starts from, once.
    pub fn chat(&self, turns: &[Turn]) -> Result<Chat<'_>, String> {
        let threads = threads();
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(CTX))
            .with_n_batch(CTX)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let ctx = self
            .model
            .new_context(&self.backend, params)
            .map_err(|e| e.to_string())?;
        let mut tokens = Vec::new();
        for (role, text) in turns {
            tokens.extend(self.turn(role, text));
        }
        let mut chat = Chat {
            llm: self,
            ctx,
            batch: LlamaBatch::new(CTX as usize, 1),
            start: 0,
        };
        chat.read(&tokens)?;
        chat.start = tokens.len();
        Ok(chat)
    }

    /// The words of a turn are never read as control tokens, whatever they say.
    fn turn(&self, role: &str, text: &str) -> Vec<LlamaToken> {
        let vocab = self.model.vocab();
        [
            vocab.tokenize(format!("<|im_start|>{role}\n").as_bytes(), false, true),
            vocab.tokenize(text.as_bytes(), false, false),
            vocab.tokenize(b"<|im_end|>\n", false, true),
        ]
        .concat()
    }

    /// How likely the model finds each word of `text`, where `words` says at
    /// which bytes they start and end. `before` is what comes before the text.
    pub fn word_chances(
        &self,
        before: &str,
        text: &str,
        words: &[(usize, usize)],
    ) -> Result<Vec<f32>, String> {
        let vocab = self.model.vocab();
        let all = format!("{before}{text}");
        let mut tokens = vocab.tokenize(b"<|endoftext|>", false, true);
        let marks = tokens.len();
        tokens.extend(vocab.tokenize(all.as_bytes(), false, false));
        let size = tokens.len() as u32 + 8;
        let threads = threads();
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(size))
            .with_n_batch(size)
            .with_n_ubatch(size)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let mut ctx = self
            .model
            .new_context(&self.backend, params)
            .map_err(|e| e.to_string())?;
        let mut batch = LlamaBatch::new(tokens.len(), 1);
        for (i, token) in tokens.iter().enumerate() {
            batch
                .add(*token, i as i32, &[0], true)
                .map_err(|e| e.to_string())?;
        }
        ctx.decode(&mut batch).map_err(|e| e.to_string())?;
        let mut out = vec![0.0; words.len()];
        let mut at = 0;
        for (i, token) in tokens.iter().enumerate().skip(marks) {
            let end = at + vocab.token_to_piece(*token, false, None).len();
            let word = words
                .iter()
                .position(|w| w.0 + before.len() < end && at < w.1 + before.len());
            if let Some(word) = word {
                out[word] += log_chance(ctx.get_logits_ith(i as i32 - 1), *token);
            }
            at = end;
        }
        Ok(out)
    }

    /// How natural each text sounds to the model, as a log probability. The
    /// texts should start alike: the shared start is only read once.
    pub fn naturalness(&self, texts: &[String]) -> Result<Vec<f32>, String> {
        let vocab = self.model.vocab();
        // The model saw this mark before every document it was trained on.
        let start = vocab.tokenize(b"<|endoftext|>", false, true);
        let texts: Vec<Vec<LlamaToken>> = texts
            .iter()
            .map(|t| [start.clone(), vocab.tokenize(t.as_bytes(), false, false)].concat())
            .collect();
        let first = texts.first().ok_or("nothing to read")?;
        let shared = (0..first.len())
            .take_while(|&i| texts.iter().all(|t| t.get(i) == Some(&first[i])))
            .count();
        let size = shared + texts.iter().map(|t| t.len() - shared).sum::<usize>();
        let all: Vec<i32> = (0..texts.len() as i32).collect();
        let threads = threads();
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(size as u32 + 8))
            .with_n_batch(size as u32 + 8)
            .with_n_ubatch(size as u32 + 8)
            .with_n_seq_max(texts.len() as u32)
            .with_kv_unified(true)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let mut ctx = self
            .model
            .new_context(&self.backend, params)
            .map_err(|e| e.to_string())?;
        let mut batch = LlamaBatch::new(size, texts.len() as i32);
        let mut add = |token, pos: usize, seqs: &[i32], read| {
            batch
                .add(token, pos as i32, seqs, read)
                .map_err(|e| e.to_string())
        };
        for (i, token) in first[..shared].iter().enumerate() {
            add(*token, i, &all, i + 1 == shared)?;
        }
        for (n, text) in texts.iter().enumerate() {
            for (i, token) in text.iter().enumerate().skip(shared) {
                add(*token, i, &all[n..n + 1], true)?;
            }
        }
        ctx.decode(&mut batch).map_err(|e| e.to_string())?;

        // The place of each text's own tokens in the batch.
        let mut at = shared;
        let mut out = Vec::new();
        for text in &texts {
            let mut sum = 0.0;
            for (i, token) in text.iter().enumerate().skip(shared) {
                let before = if i == shared { shared - 1 } else { at - 1 };
                sum += log_chance(ctx.get_logits_ith(before as i32), *token);
                at += 1;
            }
            out.push(sum);
        }
        Ok(out)
    }
}

/// A conversation that can be answered again and again from the same start.
pub struct Chat<'a> {
    llm: &'a Llm,
    ctx: LlamaContext<'a>,
    batch: LlamaBatch<'a>,
    start: usize,
}

impl Chat<'_> {
    fn read(&mut self, tokens: &[LlamaToken]) -> Result<(), String> {
        if tokens.is_empty() {
            return Ok(());
        }
        if self.start + tokens.len() > CTX as usize {
            return Err("too long".into());
        }
        self.batch.clear();
        for (i, token) in tokens.iter().enumerate() {
            let pos = (self.start + i) as i32;
            self.batch
                .add(*token, pos, &[0], i + 1 == tokens.len())
                .map_err(|e| e.to_string())?;
        }
        self.ctx.decode(&mut self.batch).map_err(|e| e.to_string())
    }

    /// Answers one message, and forgets it again.
    pub fn reply(
        &mut self,
        text: &str,
        max_tokens: usize,
        tries: u32,
        mut on_text: impl FnMut(&str) -> bool,
    ) -> Result<String, String> {
        self.ctx
            .clear_kv_cache_seq(Some(0), Some(self.start as u32), None)
            .map_err(|e| e.to_string())?;
        let vocab = self.llm.model.vocab();
        let mut tokens = self.llm.turn("user", text);
        tokens.extend(vocab.tokenize(b"<|im_start|>assistant\n", false, true));
        let from = self.start + tokens.len();
        if from + max_tokens > CTX as usize {
            return Err("too long".into());
        }
        self.read(&tokens)?;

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
        for pos in (from as i32..).take(max_tokens) {
            let token = sampler.sample(&self.ctx, self.batch.n_tokens() - 1);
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
            self.batch.clear();
            self.batch
                .add(token, pos, &[0], true)
                .map_err(|e| e.to_string())?;
            self.ctx
                .decode(&mut self.batch)
                .map_err(|e| e.to_string())?;
        }
        Ok(out.trim().to_string())
    }
}

fn log_chance(logits: &[f32], token: LlamaToken) -> f32 {
    let top = logits.iter().copied().fold(f32::MIN, f32::max);
    let total: f32 = logits.iter().map(|l| (l - top).exp()).sum();
    logits[token.0 as usize] - top - total.ln()
}

fn threads() -> i32 {
    std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8)) as i32
}
