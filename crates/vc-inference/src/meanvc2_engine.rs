//! MeanVC 2 streaming converter: FastU2++ ONNX -> DiT KV-cache ONNX ->
//! Vocos head ONNX -> pure-Rust ISTFT. The 640-sample contract accumulates four
//! calls into the official 2560-sample FastU2++ analysis block, then streams one
//! queued 640-sample block per call.

use std::collections::VecDeque;
use std::path::PathBuf;

use ort::session::Session;
use ort::value::TensorRef;

use crate::fbank::Fbank;
use crate::istft::Istft;
use crate::meanvc2_asr::run_asr;
use crate::meanvc2_support::{
    build_session, cache_ref, extract_all, extract_vec, fill_noise, flatten_cond, flatten_fbank,
    interpolate_16, mel_from_x,
};
use crate::onnx_engine::shared_env;
use crate::InferenceError;

pub(crate) const CHUNK: usize = 640;
pub(crate) const SAMPLE_RATE: u32 = 16_000;
pub(crate) const ANALYSIS: usize = 2_560;
pub(crate) const BN_DIM: usize = 256;
pub(crate) const MEL_DIM: usize = 80;
pub(crate) const SPK_DIM: usize = 256;

pub(crate) type AsrOutput = (Vec<[f32; BN_DIM]>, Vec<f32>, Vec<f32>);
type DitOutput = (Vec<f32>, [Vec<f32>; 4], [Vec<f32>; 4]);

/// File set for one MeanVC 2 configuration.
#[derive(Debug, Clone)]
pub struct MeanVc2Paths {
    pub asr: PathBuf,
    pub dit_first: PathBuf,
    pub dit_stages: Vec<PathBuf>,
    pub vocos: PathBuf,
}

/// Construction options for [`MeanVc2OnnxConverter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeanVc2Options {
    pub max_threads: usize,
    pub pin_efficiency_cores: bool,
    /// `4` for the 40 ms model, `12` for the 120 ms model.
    pub chunk_frames: usize,
}

impl Default for MeanVc2Options {
    fn default() -> Self {
        Self {
            max_threads: 2,
            pin_efficiency_cores: true,
            chunk_frames: 4,
        }
    }
}

/// Streaming MeanVC 2 converter. All graph sessions and buffers are built once.
pub struct MeanVc2OnnxConverter {
    pub(crate) asr: Session,
    pub(crate) dit_first: Option<Session>,
    pub(crate) dit_stage: Option<(usize, Session)>,
    pub(crate) dit_first_path: PathBuf,
    pub(crate) dit_stage_paths: Vec<PathBuf>,
    pub(crate) threads: usize,
    pub(crate) vocos: Session,
    pub(crate) fbank: Fbank,
    pub(crate) istft: Istft,
    pub(crate) _env: ort::environment::Environment,
    pub(crate) chunk_frames: usize,
    pub(crate) block_frames: usize,
    pub(crate) bn_buf: VecDeque<[f32; BN_DIM]>,
    pub(crate) samples: Vec<f32>,
    pub(crate) pending_out: VecDeque<Vec<f32>>,
    pub(crate) fbank_frames: Vec<[f32; MEL_DIM]>,
    pub(crate) frame_cache: Vec<[f32; MEL_DIM]>,
    pub(crate) att_cache: Vec<f32>,
    pub(crate) cnn_cache: Vec<f32>,
    pub(crate) asr_offset: i64,
    pub(crate) encoder_cache: Option<[f32; BN_DIM]>,
    pub(crate) dit_k: [Vec<f32>; 4],
    pub(crate) dit_v: [Vec<f32>; 4],
    pub(crate) vc_steps: usize,
    pub(crate) vc_offset: i64,
    pub(crate) noise_cache: Option<[[f32; MEL_DIM]; 4]>,
    pub(crate) vocoder_cache: Vec<f32>,
    pub(crate) last_wav: Option<[f32; 160]>,
    pub(crate) spk: [f32; SPK_DIM],
    pub(crate) chunks: u64,
    pub(crate) sum_ms: f64,
    pub(crate) max_ms: f32,
}

impl MeanVc2OnnxConverter {
    /// Loads all four graph families with CPU-only ORT sessions.
    pub fn new(paths: &MeanVc2Paths, options: &MeanVc2Options) -> Result<Self, InferenceError> {
        for path in std::iter::once(&paths.asr)
            .chain(std::iter::once(&paths.dit_first))
            .chain(paths.dit_stages.iter())
            .chain(std::iter::once(&paths.vocos))
        {
            if !path.exists() {
                return Err(InferenceError::ModelMissing(path.display().to_string()));
            }
        }
        let env = shared_env()?;
        let threads = options.max_threads.clamp(1, 2);
        let asr = build_session(&env, &paths.asr, threads)?;
        let vocos = build_session(&env, &paths.vocos, threads)?;
        let asr_cache_len = if options.chunk_frames == 12 { 8 } else { 4 };
        Ok(Self {
            asr,
            dit_first: None,
            dit_stage: None,
            dit_first_path: paths.dit_first.clone(),
            dit_stage_paths: paths.dit_stages.clone(),
            threads,
            vocos,
            fbank: Fbank::new(),
            istft: Istft::new(),
            _env: env,
            chunk_frames: options.chunk_frames,
            block_frames: 4,
            bn_buf: VecDeque::with_capacity(32),
            samples: Vec::with_capacity(ANALYSIS + 400),
            pending_out: VecDeque::with_capacity(8),
            fbank_frames: Vec::with_capacity(32),
            frame_cache: Vec::with_capacity(32),
            att_cache: vec![0.0; 6 * 4 * asr_cache_len * 128],
            cnn_cache: vec![0.0; 6 * 256 * 8],
            asr_offset: if options.chunk_frames == 12 { 8 } else { 4 },
            encoder_cache: None,
            dit_k: std::array::from_fn(|_| Vec::new()),
            dit_v: std::array::from_fn(|_| Vec::new()),
            vc_steps: 0,
            vc_offset: 0,
            noise_cache: None,
            vocoder_cache: vec![0.0; MEL_DIM * 2],
            last_wav: None,
            spk: [0.0; SPK_DIM],
            chunks: 0,
            sum_ms: 0.0,
            max_ms: 0.0,
        })
    }

    pub fn stats(&self) -> (f32, f32, u64) {
        let avg = if self.chunks > 0 {
            (self.sum_ms / self.chunks as f64) as f32
        } else {
            0.0
        };
        (avg, self.max_ms, self.chunks)
    }

    pub(crate) fn process_analysis(&mut self) -> Result<(), String> {
        let Some(bn_new) = self.encode_analysis()? else {
            return Ok(());
        };
        for frame in bn_new {
            self.bn_buf.push_back(frame);
        }
        let min_len = self.chunk_frames + self.block_frames;
        for _ in 0..4 {
            if self.bn_buf.len() < min_len {
                break;
            }
            let cond: Vec<[f32; BN_DIM]> = self.bn_buf.iter().take(min_len).copied().collect();
            for _ in 0..self.chunk_frames {
                let _ = self.bn_buf.pop_front();
            }
            self.vc_step(&cond)?;
        }
        Ok(())
    }

    fn encode_analysis(&mut self) -> Result<Option<Vec<[f32; BN_DIM]>>, String> {
        let mut padded = Vec::with_capacity(self.samples.len() + 16);
        padded.extend_from_slice(&self.samples);
        let _ = padded.len();
        let n_frames = if padded.len() < 400 {
            0
        } else {
            1 + (padded.len() - 400) / 160
        };
        if n_frames == 0 {
            return Ok(None);
        }
        self.fbank_frames.clear();
        for frame in 0..n_frames {
            let mut input = [0.0_f32; 400];
            input.copy_from_slice(&padded[frame * 160..frame * 160 + 400]);
            self.fbank_frames.push(self.fbank.compute_frame(&input));
        }
        let consumed = 160 * n_frames;
        self.samples = padded[consumed..].to_vec();
        let mut frames = std::mem::take(&mut self.frame_cache);
        frames.append(&mut self.fbank_frames);
        let bn_window = if self.chunk_frames == 12 { 19 } else { 11 };
        let bn_stride = if self.chunk_frames == 12 { 16 } else { 8 };
        // Match run_rt.py: the FastU2++ relative offset must not grow without
        // bound. Keep the cache-relative headroom (8 for 120 ms, 4 for 40 ms)
        // so the next window still lands on the same absolute frame grid.
        if self.asr_offset >= 4000 {
            let cache_t = if self.chunk_frames == 12 { 8 } else { 4 };
            self.asr_offset = cache_t.max(self.asr_offset - 4000);
        }
        let mut bns: Vec<[f32; BN_DIM]> = Vec::new();
        let mut i = 0usize;
        while i + bn_window <= frames.len() {
            let win = &frames[i..i + bn_window];
            let fb = flatten_fbank(win);
            let rcs = if self.chunk_frames == 12 { 8 } else { 4 };
            let (bn, att, cnn) = run_asr(self, &fb, rcs)?;
            bns.extend(bn);
            self.att_cache = att;
            self.cnn_cache = cnn;
            self.asr_offset += if self.chunk_frames == 12 { 4 } else { 2 };
            i += bn_stride;
        }
        self.frame_cache = frames[i..].to_vec();
        if bns.is_empty() {
            return Ok(None);
        }
        if let Some(prev) = self.encoder_cache.take() {
            bns.insert(0, prev);
        }
        if let Some(last) = bns.last() {
            self.encoder_cache = Some(*last);
        }
        if bns.len() < 2 {
            return Ok(None);
        }
        Ok(Some(interpolate_16(&bns)))
    }

    fn vc_step(&mut self, cond: &[[f32; BN_DIM]]) -> Result<(), String> {
        let frames = cond.len();
        let mut x = vec![0.0_f32; frames * MEL_DIM];
        fill_noise(&mut x, self.vc_steps as u64);
        if let Some(cache) = self.noise_cache {
            for f in 0..self.block_frames {
                x[f * MEL_DIM..(f + 1) * MEL_DIM].copy_from_slice(&cache[f]);
            }
        }
        let mut next_noise = [[0.0_f32; MEL_DIM]; 4];
        for f in 0..self.block_frames {
            next_noise[f]
                .copy_from_slice(&x[(frames - self.block_frames + f) * MEL_DIM..][..MEL_DIM]);
        }
        self.noise_cache = Some(next_noise);
        // Match run_rt.py: after 4000 VC frames (40 s at 40 ms chunks), reset
        // the DiT position and drop KV so the attention cache cannot grow
        // without bound or index past the trained position range.
        if self.vc_offset >= 4000 {
            self.vc_offset = 0;
            self.vc_steps = 0;
            self.dit_k = std::array::from_fn(|_| Vec::new());
            self.dit_v = std::array::from_fn(|_| Vec::new());
        }
        let spk = self.spk;
        let first = self.vc_steps == 0;
        for step in 0..2 {
            let t_val = 1.0_f32 - 0.5 * step as f32;
            let r_val = (t_val - 0.5_f32).max(0.0);
            let (u, next_k, next_v) = if first {
                self.run_dit_first(&x, cond, &spk, t_val, r_val)?
            } else {
                let stage = (self.vc_steps - 1).min(self.dit_stage_paths.len().saturating_sub(1));
                self.run_dit_stage(stage, &x, cond, &spk, t_val, r_val)?
            };
            for (value, update) in x.iter_mut().zip(u.iter()) {
                *value -= 0.5 * update;
            }
            if step == 1 {
                self.dit_k = next_k;
                self.dit_v = next_v;
            }
        }
        if first {
            self.dit_first = None;
        }
        self.vc_offset += self.chunk_frames as i64;
        self.vc_steps += 1;
        let mel = mel_from_x(&x, self.chunk_frames);
        self.decode_mel(&mel)
    }

    fn run_dit_first(
        &mut self,
        x: &[f32],
        cond: &[[f32; BN_DIM]],
        spk: &[f32; SPK_DIM],
        t: f32,
        r: f32,
    ) -> Result<DitOutput, String> {
        let frames = cond.len();
        let cond_flat = flatten_cond(cond);
        let x_ref = TensorRef::from_array_view(([1usize, frames, MEL_DIM], x))
            .map_err(|e| e.to_string())?;
        let t_arr = [t];
        let r_arr = [r];
        let t_ref =
            TensorRef::from_array_view(([1usize], t_arr.as_slice())).map_err(|e| e.to_string())?;
        let r_ref =
            TensorRef::from_array_view(([1usize], r_arr.as_slice())).map_err(|e| e.to_string())?;
        let cond_ref = TensorRef::from_array_view(([1usize, frames, BN_DIM], cond_flat.as_slice()))
            .map_err(|e| e.to_string())?;
        let spk_ref = TensorRef::from_array_view(([1usize, SPK_DIM], spk.as_slice()))
            .map_err(|e| e.to_string())?;
        let offset = [self.vc_offset];
        let off_ref =
            TensorRef::from_array_view(([1usize], offset.as_slice())).map_err(|e| e.to_string())?;
        if self.dit_first.is_none() {
            let session = build_session(&self._env, &self.dit_first_path, self.threads)
                .map_err(|e| e.to_string())?;
            self.dit_first = Some(session);
        }
        let session = self.dit_first.as_mut().ok_or("DiT first session missing")?;
        let outputs = session
            .run(ort::inputs![
                "x" => x_ref, "t" => t_ref, "r" => r_ref, "cond" => cond_ref,
                "spks" => spk_ref, "offset" => off_ref,
            ])
            .map_err(|e| e.to_string())?;
        let mel = extract_vec(&outputs, "mel", frames * MEL_DIM)?;
        let mut k = std::array::from_fn(|_| Vec::new());
        let mut v = std::array::from_fn(|_| Vec::new());
        for layer in 0..4 {
            k[layer] = extract_all(&outputs, &format!("present_k_{layer}"))?;
            v[layer] = extract_all(&outputs, &format!("present_v_{layer}"))?;
        }
        Ok((mel, k, v))
    }

    fn run_dit_stage(
        &mut self,
        stage: usize,
        x: &[f32],
        cond: &[[f32; BN_DIM]],
        spk: &[f32; SPK_DIM],
        t: f32,
        r: f32,
    ) -> Result<DitOutput, String> {
        let frames = cond.len();
        let cond_flat = flatten_cond(cond);
        let x_ref = TensorRef::from_array_view(([1usize, frames, MEL_DIM], x))
            .map_err(|e| e.to_string())?;
        let t_arr = [t];
        let r_arr = [r];
        let t_ref =
            TensorRef::from_array_view(([1usize], t_arr.as_slice())).map_err(|e| e.to_string())?;
        let r_ref =
            TensorRef::from_array_view(([1usize], r_arr.as_slice())).map_err(|e| e.to_string())?;
        let cond_ref = TensorRef::from_array_view(([1usize, frames, BN_DIM], cond_flat.as_slice()))
            .map_err(|e| e.to_string())?;
        let spk_ref = TensorRef::from_array_view(([1usize, SPK_DIM], spk.as_slice()))
            .map_err(|e| e.to_string())?;
        let offset = [self.vc_offset];
        let off_ref =
            TensorRef::from_array_view(([1usize], offset.as_slice())).map_err(|e| e.to_string())?;
        let reload = match &self.dit_stage {
            Some((index, _)) => *index != stage,
            None => true,
        };
        if reload {
            let path = self
                .dit_stage_paths
                .get(stage)
                .ok_or("DiT stage path missing")?
                .clone();
            let session =
                build_session(&self._env, &path, self.threads).map_err(|e| e.to_string())?;
            self.dit_stage = Some((stage, session));
        }
        let session = &mut self.dit_stage.as_mut().ok_or("DiT stage missing")?.1;
        let outputs = session
            .run(ort::inputs![
                "x" => x_ref, "t" => t_ref, "r" => r_ref, "cond" => cond_ref,
                "spks" => spk_ref, "offset" => off_ref,
                "past_k_0" => cache_ref(&self.dit_k[0])?, "past_v_0" => cache_ref(&self.dit_v[0])?,
                "past_k_1" => cache_ref(&self.dit_k[1])?, "past_v_1" => cache_ref(&self.dit_v[1])?,
                "past_k_2" => cache_ref(&self.dit_k[2])?, "past_v_2" => cache_ref(&self.dit_v[2])?,
                "past_k_3" => cache_ref(&self.dit_k[3])?, "past_v_3" => cache_ref(&self.dit_v[3])?,
            ])
            .map_err(|e| e.to_string())?;
        let mel = extract_vec(&outputs, "mel", frames * MEL_DIM)?;
        let mut k = std::array::from_fn(|_| Vec::new());
        let mut v = std::array::from_fn(|_| Vec::new());
        for layer in 0..4 {
            k[layer] = extract_all(&outputs, &format!("present_k_{layer}"))?;
            v[layer] = extract_all(&outputs, &format!("present_v_{layer}"))?;
        }
        Ok((mel, k, v))
    }

    fn decode_mel(&mut self, mel: &[f32]) -> Result<(), String> {
        let frames = mel.len() / MEL_DIM;
        let total = frames + 2;
        let mut input = vec![0.0_f32; MEL_DIM * total];
        for bin in 0..MEL_DIM {
            input[bin * total] = self.vocoder_cache[bin * 2];
            input[bin * total + 1] = self.vocoder_cache[bin * 2 + 1];
            for f in 0..frames {
                input[bin * total + 2 + f] = (mel[bin * frames + f] + 1.0) * 0.5;
            }
        }
        for bin in 0..MEL_DIM {
            self.vocoder_cache[bin * 2] =
                (mel[bin * frames + frames.saturating_sub(2)] + 1.0) * 0.5;
            self.vocoder_cache[bin * 2 + 1] =
                (mel[bin * frames + frames.saturating_sub(1)] + 1.0) * 0.5;
        }
        let mel_ref = TensorRef::from_array_view(([1usize, MEL_DIM, total], input.as_slice()))
            .map_err(|e| e.to_string())?;
        let outputs = self
            .vocos
            .run(ort::inputs!["mel" => mel_ref])
            .map_err(|e| e.to_string())?;
        let bins = 321usize;
        let real = extract_vec(&outputs, "real", bins * total)?;
        let imag = extract_vec(&outputs, "imag", bins * total)?;
        let wav_len = (total - 1) * 160;
        let mut wav = vec![0.0_f32; wav_len];
        self.istft
            .process(&real, &imag, total, &mut wav)
            .map_err(|e| e.to_string())?;
        let mut out = vec![0.0_f32; frames * 160];
        if let Some(last) = self.last_wav {
            let front = &wav[..160];
            let down: Vec<f32> = (0..160)
                .map(|i| (1.0 - i as f32 / 160.0).max(0.0))
                .collect();
            let up: Vec<f32> = (0..160).map(|i| i as f32 / 160.0).collect();
            for i in 0..160 {
                out[i] = last[i] * down[i] + front[i] * up[i];
            }
            out[160..].copy_from_slice(&wav[160..160 + frames * 160 - 160]);
            self.last_wav = Some(wav[wav_len - 160..].try_into().map_err(|_| "wav tail")?);
        } else {
            out.copy_from_slice(&wav[..frames * 160]);
            self.last_wav = Some(wav[wav_len - 160..].try_into().map_err(|_| "wav tail")?);
        }
        for chunk in out.chunks(CHUNK) {
            let mut c = vec![0.0_f32; CHUNK];
            c[..chunk.len()].copy_from_slice(chunk);
            self.pending_out.push_back(c);
        }
        Ok(())
    }
}
