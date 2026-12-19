//! Speech to text: whisper.cpp through whisper-rs, on Metal on macOS.

use std::path::Path;
use std::sync::{Arc, Mutex};

use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters, WhisperState, WhisperTokenId,
};

use crate::error::Error;
use crate::text::{self, PROMPT_TOKENS};

/// Whisper needs a second of audio; shorter clips are padded with
/// silence.
const MIN_SAMPLES: usize =
    crate::RATE as usize + crate::RATE as usize / 10;

/// A loaded whisper model. Clones share the model; transcriptions
/// take turns.
#[derive(Clone)]
pub struct Transcriber {
    name: Arc<str>,
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    ctx: WhisperContext,
    state: WhisperState,
    prompt: String,
    tokens: Vec<WhisperTokenId>,
}

impl Transcriber {
    /// Loads the model file and warms it up on a second of silence:
    /// the first decode is slow (Metal builds its pipelines). Blocks
    /// for seconds.
    pub fn load(model: &Path) -> Result<Self, Error> {
        whisper_rs::install_logging_hooks();
        let mut params = WhisperContextParameters::default();
        params.use_gpu(true);
        params.flash_attn(cfg!(target_os = "macos"));
        let path = model
            .to_str()
            .ok_or_else(|| Error::ModelPath(model.to_path_buf()))?;
        let load = |source| Error::LoadModel {
            path: model.to_path_buf(),
            source,
        };
        let ctx = WhisperContext::new_with_params(path, params)
            .map_err(load)?;
        let state = ctx.create_state().map_err(load)?;
        let stem = model
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("whisper");
        let name =
            format!("whisper-{}", stem.trim_start_matches("ggml-"));
        let transcriber = Transcriber {
            name: name.into(),
            inner: Arc::new(Mutex::new(Inner {
                ctx,
                state,
                prompt: String::new(),
                tokens: vec![],
            })),
        };
        transcriber
            .transcribe(&vec![0.0; crate::RATE as usize], "")?;
        Ok(transcriber)
    }

    /// The model's name, such as `whisper-small.en`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The words in `audio` (16 kHz mono), or an empty string for
    /// noise and for text that is not speech. `prompt` is the
    /// vocabulary prompt ([`text::vocabulary_prompt`]), empty for
    /// none.
    pub fn transcribe(
        &self,
        audio: &[f32],
        prompt: &str,
    ) -> Result<String, Error> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.transcribe(audio, prompt)
    }
}

impl Inner {
    fn transcribe(
        &mut self,
        audio: &[f32],
        prompt: &str,
    ) -> Result<String, Error> {
        if prompt != self.prompt {
            self.prompt = prompt.to_string();
            // Passed as tokens, tokenized once per change:
            // `set_initial_prompt` leaks its string on every call.
            self.tokens = match self.ctx.tokenize(prompt, 1024) {
                Ok(t) => t[t.len().saturating_sub(PROMPT_TOKENS)..]
                    .to_vec(),
                Err(_) => vec![],
            };
        }
        let secs = audio.len() as f32 / crate::RATE as f32;
        let padded;
        let audio = if audio.len() < MIN_SAMPLES {
            let mut pcm = audio.to_vec();
            pcm.resize(MIN_SAMPLES, 0.0);
            padded = pcm;
            &padded[..]
        } else {
            audio
        };
        let mut params =
            FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("en"));
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        params.set_no_context(true);
        params.set_single_segment(true);
        params.set_no_timestamps(true);
        params.set_suppress_blank(true);
        params.set_n_threads(4);
        if !self.tokens.is_empty() {
            params.set_tokens(&self.tokens);
        }
        self.state.full(params, audio).map_err(Error::Transcribe)?;
        let mut parts = vec![];
        // Whisper's confidence in its words: the mean probability of
        // the text tokens, and the segments' no-speech probability.
        let (mut p_sum, mut p_n, mut no_speech) =
            (0.0f32, 0u32, 0.0f32);
        for segment in self.state.as_iter() {
            if segment.no_speech_probability() > 0.6 {
                continue;
            }
            no_speech =
                no_speech.max(segment.no_speech_probability());
            for i in 0..segment.n_tokens() {
                let Some(token) = segment.get_token(i) else {
                    continue;
                };
                let is_text = token.to_str_lossy().is_ok_and(|t| {
                    !t.starts_with("[_") && !t.starts_with("<|")
                });
                if is_text {
                    p_sum += token.token_probability();
                    p_n += 1;
                }
            }
            if let Ok(s) = segment.to_str_lossy() {
                parts.push(s.trim().to_string());
            }
        }
        let text = parts.join(" ").trim().to_string();
        let confidence =
            if p_n == 0 { 0.0 } else { p_sum / p_n as f32 };
        let not_speech = text::is_phantom(&text)
            || (!prompt.is_empty()
                && text::is_prompt_echo(&text, prompt))
            || text::is_unsure(&text, secs, confidence, no_speech);
        if not_speech {
            return Ok(String::new());
        }
        Ok(text::words_only(&text))
    }
}
