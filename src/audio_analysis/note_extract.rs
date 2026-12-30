use rustfft::{FftPlanner, num_complex::Complex};

use crate::synthesis::audio::{ChannelLayout, RenderedAudio, conversion};

use super::a2s_model::{Audio2ScoreModel, IntervalTrie};

const ANALYSIS_RATE: u32 = 48_000;
const PYIN_RATE: usize = 8_000;
const PYIN_HOP: usize = 40; // 5ms at 8 kHz
const PYIN_BINS: usize = 128;
const CHUNK_5MS_FRAMES: usize = 6000; // 30 seconds at 200 Hz (even for pool_factor=2)
const CHUNK_PAD_5MS_FRAMES: usize = 150; // 0.75 seconds overlap on each side (even)

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ExtractLanguage {
    Auto,
    Japanese,
    Mandarin,
    English,
    Cantonese,
    Spanish,
}

impl ExtractLanguage {
    pub const CHOICES: [Self; 6] = [
        Self::Auto,
        Self::Japanese,
        Self::Mandarin,
        Self::English,
        Self::Cantonese,
        Self::Spanish,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Japanese => "Japanese",
            Self::Mandarin => "Mandarin Chinese",
            Self::English => "English",
            Self::Cantonese => "Cantonese Chinese",
            Self::Spanish => "Spanish",
        }
    }

    pub fn model_index(self) -> Option<usize> {
        match self {
            Self::Auto => None,
            Self::Japanese => Some(0),
            Self::Mandarin => Some(1),
            Self::English => Some(2),
            Self::Cantonese => Some(3),
            Self::Spanish => Some(4),
        }
    }

    pub fn from_model_index(index: usize) -> Self {
        match index {
            0 => Self::Japanese,
            1 => Self::Mandarin,
            2 => Self::English,
            3 => Self::Cantonese,
            4 => Self::Spanish,
            _ => Self::Japanese,
        }
    }

    pub fn to_project_language(self) -> crate::model::Language {
        match self {
            Self::Auto | Self::Japanese => crate::model::Language::Japanese,
            Self::Mandarin => crate::model::Language::Mandarin,
            Self::English => crate::model::Language::English,
            Self::Cantonese => crate::model::Language::Cantonese,
            Self::Spanish => crate::model::Language::Spanish,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExtractNotesOptions {
    pub onset_sensitivity: i32,
    pub transfer_pitch: bool,
    pub pitch_correction: bool,
    pub enable_lyrics: bool,
    pub language: ExtractLanguage,
}

impl Default for ExtractNotesOptions {
    fn default() -> Self {
        Self {
            onset_sensitivity: 80,
            transfer_pitch: false,
            pitch_correction: true,
            enable_lyrics: false,
            language: ExtractLanguage::Auto,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExtractedNote {
    pub onset_seconds: f64,
    pub duration_seconds: f64,
    pub midi_pitch: i32,
    pub detune_cents: i32,
    pub lyric: String,
    pub is_slur: bool,
}

#[derive(Clone, Debug)]
pub struct ExtractedScore {
    pub notes: Vec<ExtractedNote>,
    pub pitch_curve_cents: Vec<(f64, f64)>,
    pub detected_language: ExtractLanguage,
}

#[derive(Clone, Copy)]
struct RawSegment {
    kind: u8, // 0 = rest, 1 = note onset, 2 = slur/continuation
    start_5ms: usize,
    end_5ms: usize,
    midi_pitch: f64,
}

/// Runs `audio2score` transcription on `audio`, returning extracted notes, optional pitch curve,
/// and detected singing language.
pub fn extract_notes_from_audio(
    audio: &RenderedAudio,
    options: &ExtractNotesOptions,
) -> Result<ExtractedScore, String> {
    extract_notes_from_audio_with_model_directory(audio, options, None)
}

pub fn extract_notes_from_audio_with_model_directory(
    audio: &RenderedAudio,
    options: &ExtractNotesOptions,
    model_directory: Option<&std::path::Path>,
) -> Result<ExtractedScore, String> {
    let model = Audio2ScoreModel::for_directory(model_directory)?;
    let model = model.as_ref();
    let mut mono_48k = if audio.sample_rate() == ANALYSIS_RATE && audio.layout() == ChannelLayout::Mono
    {
        audio.samples().to_vec()
    } else {
        conversion::convert(audio, ANALYSIS_RATE, ChannelLayout::Mono)
            .map_err(|e| format!("Resampling to 48 kHz failed: {e}"))?
            .samples()
            .to_vec()
    };

    let hop = model.stft_hop_size.max(1);
    let win = model.stft_window_weights()?;
    if mono_48k.len() < model.stft_fft_size.max(hop * 4) {
        return Err("Audio is too short to extract notes".into());
    }

    // Global full-audio peak normalization (0.1 / (peak + 0.005)).
    normalize_full_audio(&mut mono_48k);

    let total_5ms = mono_48k.len() / hop;
    if total_5ms < 4 {
        return Err("Not enough valid audio frames".into());
    }

    let (full_f0_midi, full_voiced_flag) = estimate_f0_pyin_5ms(&mono_48k, total_5ms);

    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(model.stft_fft_size);

    let mut full_hidden = Vec::with_capacity(total_5ms * 256);
    let mut full_mean_mel = Vec::with_capacity(total_5ms);
    let mut full_onset = Vec::with_capacity(total_5ms);
    let mut full_slur = Vec::with_capacity(total_5ms);
    let mut full_voicing = Vec::with_capacity(total_5ms);
    let mut full_lang = Vec::with_capacity(total_5ms * 5);

    let mut chunk_start_5ms = 0usize;
    while chunk_start_5ms < total_5ms {
        let win_start_5ms = chunk_start_5ms.saturating_sub(CHUNK_PAD_5MS_FRAMES);
        let core_end_5ms = (chunk_start_5ms + CHUNK_5MS_FRAMES).min(total_5ms);
        let win_end_5ms = (core_end_5ms + CHUNK_PAD_5MS_FRAMES).min(total_5ms);
        let win_frames = win_end_5ms - win_start_5ms;

        let mut feats_72 = vec![0.0_f32; win_frames * 72];
        compute_mel_features(
            model,
            &fft,
            &win,
            &mono_48k,
            win_start_5ms,
            &full_f0_midi[win_start_5ms..win_end_5ms],
            &mut feats_72,
        )?;

        let ac = model.forward_acoustic(&feats_72)?;

        let trim_left = chunk_start_5ms - win_start_5ms;
        let keep_end = (trim_left + (core_end_5ms - chunk_start_5ms)).min(ac.frames_5ms);
        for f in trim_left..keep_end {
            full_hidden.extend_from_slice(&ac.hidden[f * 256..(f + 1) * 256]);
            full_mean_mel.push(ac.mean_mel_5ms[f]);
            full_onset.push(ac.onset_prob[f]);
            full_slur.push(ac.slur_prob[f]);
            full_voicing.push(ac.voicing_prob[f]);
            full_lang.extend_from_slice(&ac.lang_logits[f * 5..(f + 1) * 5]);
        }

        chunk_start_5ms = core_end_5ms;
    }

    let final_5ms = full_onset.len();
    let detected_lang_idx = options
        .language
        .model_index()
        .unwrap_or_else(|| detect_language_index(&full_lang, &full_voicing, final_5ms));
    let detected_language = ExtractLanguage::from_model_index(detected_lang_idx);

    let sensitivity = (options.onset_sensitivity as f64).clamp(0.0, 100.0);
    let onset_thresh = (1.0 - sensitivity / 100.0).clamp(0.01, 0.99);
    let voicing_thresh = 0.6;
    let mut segments = segment_notes(
        &full_onset,
        &full_slur,
        &full_voicing,
        onset_thresh,
        voicing_thresh,
    );
    if segments.is_empty() {
        return Err("No vocal notes were detected in the audio".into());
    }

    refine_segment_pitches(
        model,
        &mut segments,
        &full_f0_midi[..final_5ms],
        &full_voiced_flag[..final_5ms],
        &full_mean_mel[..final_5ms],
    )?;

    if options.pitch_correction {
        smooth_pitch_intervals(&model.trie, &mut segments);
    }

    let phone_lists = if options.enable_lyrics {
        // Collapse consecutive slurs onto parent note interval before phoneme decoding.
        let mut collapsed_intervals: Vec<(usize, usize, bool)> = Vec::new();
        let mut orig_indices: Vec<usize> = Vec::new();
        for (idx, seg) in segments.iter().enumerate() {
            if seg.kind == 2 && !collapsed_intervals.is_empty() {
                collapsed_intervals.last_mut().unwrap().1 = seg.end_5ms;
            } else {
                collapsed_intervals.push((seg.start_5ms, seg.end_5ms, seg.kind != 0));
                orig_indices.push(idx);
            }
        }
        let decoded = model.decode_phonemes(
            &full_hidden,
            final_5ms,
            &collapsed_intervals,
            detected_lang_idx,
        )?;
        let mut by_seg = vec![Vec::new(); segments.len()];
        for (iv_idx, phones) in decoded.into_iter().enumerate() {
            if let Some(&seg_idx) = orig_indices.get(iv_idx) {
                by_seg[seg_idx] = phones;
            }
        }
        reassign_boundary_phonemes(model, detected_lang_idx, &mut segments, &mut by_seg);
        Some(by_seg)
    } else {
        None
    };

    let dt_5ms = model.frame_step_seconds;
    let start_offset = audio.start_seconds();
    let mut notes = Vec::new();
    let mut note_segments = Vec::new();

    for (idx, seg) in segments.iter().enumerate() {
        if seg.kind == 0 || seg.end_5ms <= seg.start_5ms {
            continue;
        }
        let duration = (seg.end_5ms - seg.start_5ms) as f64 * dt_5ms;
        let onset = start_offset + seg.start_5ms as f64 * dt_5ms;
        let raw_midi = seg.midi_pitch.clamp(24.0, 108.0);
        let midi = raw_midi.floor() as i32;
        let detune_cents = if options.pitch_correction {
            0
        } else {
            let detune_raw = ((raw_midi - midi as f64) * 100.0).trunc() as i32;
            ((detune_raw as f64 / 25.0).floor() as i32) * 25
        };
        let is_slur = seg.kind == 2;
        let lyric = if is_slur {
            "-".into()
        } else if let Some(list) = &phone_lists {
            let syms: Vec<&str> = list[idx]
                .iter()
                .map(String::as_str)
                .filter(|s| !matches!(*s, "silence" | "breath" | "sil" | "br" | "pau"))
                .collect();
            if syms.is_empty() {
                "la".into()
            } else {
                format!(".{}", syms.join(" "))
            }
        } else {
            "la".into()
        };
        let effective_midi = midi as f64 + detune_cents as f64 / 100.0;
        notes.push(ExtractedNote {
            onset_seconds: onset,
            duration_seconds: duration,
            midi_pitch: midi,
            detune_cents,
            lyric,
            is_slur,
        });
        note_segments.push((seg.start_5ms, seg.end_5ms.min(final_5ms), effective_midi));
    }

    if notes.is_empty() {
        return Err("No valid notes could be extracted from the audio".into());
    }

    let pitch_curve_cents = if options.transfer_pitch {
        build_pitch_curve_cents(
            &note_segments,
            &full_f0_midi[..final_5ms],
            dt_5ms,
            start_offset,
        )
    } else {
        Vec::new()
    };

    Ok(ExtractedScore {
        notes,
        pitch_curve_cents,
        detected_language,
    })
}

fn normalize_full_audio(pcm: &mut [f32]) {
    let peak = pcm.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
    let gain = 0.1_f32 / (peak + 0.005_f32);
    for s in pcm {
        *s *= gain;
    }
}

fn resample_to_8k_nuttall4(pcm_48k: &[f32]) -> Vec<f32> {
    const FACTOR: usize = 6;
    const HALF_TAPS: isize = 36;
    const NUTTALL: [f64; 4] = [0.338946, 0.481973, 0.161054, 0.018027];

    let mut kernel = Vec::with_capacity((HALF_TAPS * 2 + 1) as usize);
    let len_f = (HALF_TAPS * 2 + 1) as f64;
    let cutoff = 1.0_f64 / FACTOR as f64;
    let mut sum = 0.0_f64;
    for n in -HALF_TAPS..=HALF_TAPS {
        let nf = n as f64;
        let sinc = if n == 0 {
            cutoff
        } else {
            (std::f64::consts::PI * cutoff * nf).sin() / (std::f64::consts::PI * nf)
        };
        let u = (n + HALF_TAPS) as f64 / (len_f - 1.0);
        let win = NUTTALL[0]
            - NUTTALL[1] * (2.0 * std::f64::consts::PI * u).cos()
            + NUTTALL[2] * (4.0 * std::f64::consts::PI * u).cos()
            - NUTTALL[3] * (6.0 * std::f64::consts::PI * u).cos();
        let w = sinc * win;
        kernel.push(w as f32);
        sum += w;
    }
    let inv_sum = 1.0_f32 / sum as f32;
    for k in &mut kernel {
        *k *= inv_sum;
    }

    let out_len = pcm_48k.len().div_ceil(FACTOR);
    let mut out = Vec::with_capacity(out_len);
    let n_in = pcm_48k.len() as isize;
    for i in 0..out_len {
        let center = (i * FACTOR) as isize;
        let mut acc = 0.0_f32;
        for (k_idx, &coef) in kernel.iter().enumerate() {
            let src = center + (k_idx as isize - HALF_TAPS);
            if src >= 0 && src < n_in {
                acc += pcm_48k[src as usize] * coef;
            }
        }
        out.push(acc);
    }
    out
}

/// Estimates 5ms F0 in MIDI and raw voiced flags using `8000 Hz` / `hop = 40` / `128`-bin pYIN
/// (`40..1000 Hz`), followed by `< 10` frame island removal, `[60, 1000)` Hz clamping, and Hz gap-filling.
fn estimate_f0_pyin_5ms(pcm_48k: &[f32], frames: usize) -> (Vec<f32>, Vec<bool>) {
    let pcm_8k = resample_to_8k_nuttall4(pcm_48k);
    const FMIN_PYIN: f64 = 40.0;
    const FMAX_PYIN: f64 = 1000.0;
    const MIN_LAG: usize = 8;
    const MAX_LAG: usize = 200;
    const YIN_WIN: usize = 256;
    const N_THRESH: usize = 36;

    let mut beta_w = [0.0_f64; N_THRESH];
    let mut th_vals = [0.0_f64; N_THRESH];
    let mut b_sum = 0.0_f64;
    for k in 0..N_THRESH {
        let th = (k + 1) as f64 * (0.9 / N_THRESH as f64);
        let w = th * (1.0 - th).powi(17);
        th_vals[k] = th;
        beta_w[k] = w;
        b_sum += w;
    }
    for w in &mut beta_w {
        *w /= b_sum;
    }

    let log_span = (FMAX_PYIN / FMIN_PYIN).ln();
    let sample_8k = |idx: isize| -> f32 {
        if idx >= 0 && (idx as usize) < pcm_8k.len() {
            pcm_8k[idx as usize]
        } else {
            0.0
        }
    };

    let mut voiced_obs = vec![[1.0e-12_f64; PYIN_BINS]; frames];
    let mut unvoiced_obs = vec![1.0_f64; frames];
    let mut bin_hz_accum = vec![[0.0_f64; PYIN_BINS]; frames];
    let mut bin_w_accum = vec![[0.0_f64; PYIN_BINS]; frames];
    let mut diff = vec![0.0_f64; MAX_LAG + 1];

    for f in 0..frames {
        let center = (f * PYIN_HOP + PYIN_HOP / 2) as isize;
        let win_start = center - ((YIN_WIN + MAX_LAG) / 2) as isize;

        let mut energy = 0.0_f64;
        for j in 0..YIN_WIN {
            let s = sample_8k(win_start + j as isize) as f64;
            energy += s * s;
        }
        if energy < 1.0e-8 {
            continue;
        }

        let mut running = 0.0_f64;
        for (tau, difference) in diff.iter_mut().enumerate().take(MAX_LAG + 1).skip(1) {
            let mut d = 0.0_f64;
            for j in 0..YIN_WIN {
                let delta = sample_8k(win_start + j as isize) as f64
                    - sample_8k(win_start + (j + tau) as isize) as f64;
                d += delta * delta;
            }
            running += d;
            (*difference) = if running > 0.0 {
                d * tau as f64 / running
            } else {
                1.0
            };
        }

        let mut minima = Vec::new();
        for tau in MIN_LAG..MAX_LAG {
            if diff[tau] < diff[tau - 1] && diff[tau] <= diff[tau + 1] {
                let y0 = diff[tau - 1];
                let y1 = diff[tau];
                let y2 = diff[tau + 1];
                let denom = 2.0 * (y0 - 2.0 * y1 + y2);
                let offset = if denom > 1.0e-9 {
                    ((y0 - y2) / denom).clamp(-0.5, 0.5)
                } else {
                    0.0
                };
                let hz = PYIN_RATE as f64 / (tau as f64 + offset);
                if (FMIN_PYIN..=FMAX_PYIN).contains(&hz) {
                    minima.push((diff[tau], hz));
                }
            }
        }
        if minima.is_empty() {
            continue;
        }

        let mut unvoiced_p = 0.0_f64;
        for k in 0..N_THRESH {
            let th = th_vals[k];
            let wk = beta_w[k];
            let n_pass = minima.iter().filter(|&&(val, _)| val < th).count();
            if n_pass == 0 {
                unvoiced_p += wk;
                continue;
            }
            let first_share = if n_pass == 1 { wk } else { 0.99 * wk };
            let rest_share = if n_pass > 1 {
                0.01 * wk / (n_pass - 1) as f64
            } else {
                0.0
            };
            let mut assigned_first = false;
            for &(val, hz) in &minima {
                if val >= th {
                    continue;
                }
                let weight = if !assigned_first {
                    assigned_first = true;
                    first_share
                } else {
                    rest_share
                };
                let b_float = (PYIN_BINS - 1) as f64 * (hz / FMIN_PYIN).ln() / log_span;
                let b_idx = b_float.round().clamp(0.0, (PYIN_BINS - 1) as f64) as usize;
                voiced_obs[f][b_idx] += weight;
                bin_hz_accum[f][b_idx] += weight * hz;
                bin_w_accum[f][b_idx] += weight;
            }
        }
        unvoiced_obs[f] = unvoiced_p.max(1.0e-6);
    }

    const STATES: usize = PYIN_BINS * 2;
    const SIGMA_BINS: f64 = 2.0;
    const MAX_STEP: isize = 12;
    let stay_log = 0.99_f64.ln();
    let switch_log = 0.01_f64.ln();
    let unvoiced_self = 0.99_f64.ln();
    let unvoiced_to_voiced = 0.01_f64.ln();
    let mut gauss_log = [0.0_f64; (MAX_STEP * 2 + 1) as usize];
    let mut g_vals = [0.0_f64; (MAX_STEP * 2 + 1) as usize];
    let mut g_sum = 0.0_f64;
    for d in -MAX_STEP..=MAX_STEP {
        let v = (-0.5 * (d as f64 / SIGMA_BINS).powi(2)).exp();
        g_vals[(d + MAX_STEP) as usize] = v;
        g_sum += v;
    }
    for (dst, &v) in gauss_log.iter_mut().zip(g_vals.iter()) {
        *dst = (v / g_sum).ln();
    }

    let mut back = vec![vec![0u16; STATES]; frames];
    let mut prev = vec![0.0_f64; STATES];
    let mut curr = vec![f64::NEG_INFINITY; STATES];

    let init_log = (0.5 / PYIN_BINS as f64).ln();
    for b in 0..PYIN_BINS {
        prev[b] = init_log + voiced_obs[0][b].ln();
        prev[PYIN_BINS + b] = init_log + (unvoiced_obs[0] / PYIN_BINS as f64).ln();
    }

    for f in 1..frames {
        curr.fill(f64::NEG_INFINITY);
        let u_emit = (unvoiced_obs[f] / PYIN_BINS as f64).ln();
        for b in 0..PYIN_BINS {
            let v_emit = voiced_obs[f][b].ln();
            let lo = (b as isize - MAX_STEP).max(0) as usize;
            let hi = (b as isize + MAX_STEP).min(PYIN_BINS as isize - 1) as usize;
            let mut best_v = f64::NEG_INFINITY;
            let mut best_vp = 0usize;
            let mut best_u = f64::NEG_INFINITY;
            let mut best_up = PYIN_BINS;

            for pb in lo..=hi {
                let gl = gauss_log[(b as isize - pb as isize + MAX_STEP) as usize];
                let cand_vv = prev[pb] + stay_log + gl;
                if cand_vv > best_v {
                    best_v = cand_vv;
                    best_vp = pb;
                }
                let cand_uv = prev[PYIN_BINS + pb] + unvoiced_to_voiced + gl;
                if cand_uv > best_v {
                    best_v = cand_uv;
                    best_vp = PYIN_BINS + pb;
                }
                let cand_uu = prev[PYIN_BINS + pb] + unvoiced_self + gl;
                if cand_uu > best_u {
                    best_u = cand_uu;
                    best_up = PYIN_BINS + pb;
                }
                let cand_vu = prev[pb] + switch_log + gl;
                if cand_vu > best_u {
                    best_u = cand_vu;
                    best_up = pb;
                }
            }
            curr[b] = best_v + v_emit;
            back[f][b] = best_vp as u16;
            curr[PYIN_BINS + b] = best_u + u_emit;
            back[f][PYIN_BINS + b] = best_up as u16;
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let mut path = vec![0usize; frames];
    path[frames - 1] = prev
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(PYIN_BINS);
    for f in (1..frames).rev() {
        path[f - 1] = back[f][path[f]] as usize;
    }

    let mut raw_hz = vec![0.0_f32; frames];
    for f in 0..frames {
        let s = path[f];
        if s < PYIN_BINS {
            let hz = if bin_w_accum[f][s] > 0.0 {
                bin_hz_accum[f][s] / bin_w_accum[f][s]
            } else {
                FMIN_PYIN * (s as f64 / (PYIN_BINS - 1) as f64 * log_span).exp()
            };
            if (60.0..1000.0).contains(&hz) {
                raw_hz[f] = hz as f32;
            }
        }
    }

    let mut i = 0usize;
    while i < frames {
        if raw_hz[i] > 0.0 {
            let start = i;
            while i < frames && raw_hz[i] > 0.0 {
                i += 1;
            }
            if i - start < 10 {
                raw_hz[start..i].fill(0.0);
            }
        } else {
            i += 1;
        }
    }

    let voiced_flag: Vec<bool> = raw_hz.iter().map(|&h| h > 0.0).collect();
    let (v_sum, v_cnt) = raw_hz
        .iter()
        .filter(|&&h| h > 0.0)
        .fold((0.0_f64, 0usize), |(s, c), &h| (s + h as f64, c + 1));
    let mean_voiced_hz = if v_cnt > 0 {
        (v_sum / v_cnt as f64) as f32
    } else {
        262.0_f32
    };

    let mut hz = vec![mean_voiced_hz; frames];
    let mut next_voiced = mean_voiced_hz;
    for f in (0..frames).rev() {
        if voiced_flag[f] {
            next_voiced = raw_hz[f];
            hz[f] = raw_hz[f];
        } else {
            hz[f] = next_voiced;
        }
    }
    for _ in 0..5 {
        for f in 1..frames {
            if !voiced_flag[f] {
                hz[f] = (0.05 * hz[f] as f64 + 0.95 * hz[f - 1] as f64) as f32;
            }
        }
        for f in (0..frames.saturating_sub(1)).rev() {
            if !voiced_flag[f] {
                hz[f] = (0.05 * hz[f] as f64 + 0.95 * hz[f + 1] as f64) as f32;
            }
        }
    }

    let midi = hz
        .into_iter()
        .map(|h| 69.0_f32 + 12.0 * (h / 440.0).log2())
        .collect();
    (midi, voiced_flag)
}

fn compute_mel_features(
    model: &Audio2ScoreModel,
    fft: &std::sync::Arc<dyn rustfft::Fft<f32>>,
    win: &[f32],
    pcm: &[f32],
    start_frame_5ms: usize,
    f0_midi: &[f32],
    out_72: &mut [f32],
) -> Result<(), String> {
    let n = model.stft_fft_size;
    let win_len = win.len();
    let fft_offset = (n.saturating_sub(win_len)) / 2;
    let pad_left = model.stft_pad_left as isize;
    let bins = n / 2 + 1; // 513
    let hop = model.stft_hop_size;
    let n_pcm = pcm.len() as isize;
    let mut buf = vec![Complex::new(0.0_f32, 0.0); n];
    let mut power = vec![0.0_f32; bins];
    let mut mel = vec![0.0_f32; 72];

    for (f_idx, f_out) in out_72.as_chunks_mut::<72>().0.iter_mut().enumerate() {
        let base = ((start_frame_5ms + f_idx) * hop) as isize - pad_left;
        buf.fill(Complex::new(0.0_f32, 0.0));
        for (i, &w) in win.iter().enumerate() {
            let src = base + i as isize;
            let s = if src >= 0 && src < n_pcm {
                pcm[src as usize]
            } else {
                0.0
            };
            buf[fft_offset + i] = Complex::new(s * w, 0.0);
        }
        fft.process(&mut buf);
        for (k, dst) in power.iter_mut().enumerate() {
            *dst = buf[k].re * buf[k].re + buf[k].im * buf[k].im;
        }
        model.project_mel_frame(&power, &mut mel)?;
        for b in 0..71 {
            f_out[b] = (mel[b].max(0.0) + 1.0e-5_f32).ln();
        }
        f_out[71] = f0_midi[f_idx];
    }
    Ok(())
}

fn detect_language_index(lang_probs: &[f32], voicing: &[f32], frames: usize) -> usize {
    let mut accum = [0.0_f64; 5];
    let mut weight_sum = 0.0_f64;
    for (f, &v) in voicing.iter().enumerate().take(frames) {
        let w = v as f64;
        for l in 0..5 {
            accum[l] += lang_probs[f * 5 + l] as f64 * w;
        }
        weight_sum += w;
    }
    if weight_sum <= 0.0 {
        return 0;
    }
    accum
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn segment_notes(
    onset: &[f32],
    slur: &[f32],
    voicing: &[f32],
    onset_thresh: f64,
    voicing_thresh: f64,
) -> Vec<RawSegment> {
    let n = onset.len();
    if n < 3 {
        return Vec::new();
    }
    let r = 20usize; // Default local-maximum peak radius (20 * 5ms = 100ms).
    let mut peaks = Vec::new();
    for t in 1..(n - 1) {
        let v = onset[t];
        if (v as f64) >= onset_thresh && onset[t - 1] <= v && onset[t + 1] <= v {
            let lo = t.saturating_sub(r);
            let hi = (t + r + 1).min(n - 1);
            if (lo..=hi).all(|k| onset[k] <= v) {
                peaks.push(t);
            }
        }
    }

    let make_voiced = |s: usize, e: usize| -> RawSegment {
        let lo = s.saturating_sub(4);
        let hi = (s + 4).min(n - 1);
        let mut s_onset = 0.0_f64;
        let mut s_slur = 0.0_f64;
        for k in lo..=hi {
            s_onset += onset[k] as f64;
            s_slur += slur[k] as f64;
        }
        let kind = if s_slur > s_onset * 0.5 { 2 } else { 1 };
        RawSegment {
            kind,
            start_5ms: s,
            end_5ms: e,
            midi_pitch: 60.0,
        }
    };

    let mut out = Vec::new();
    let mut active = false;
    let mut silence_start = 0usize;
    let mut note_start = 0usize;
    let mut peak_idx = 0usize;

    for frame in 0..n {
        while peak_idx < peaks.len() && peaks[peak_idx] < frame {
            peak_idx += 1;
        }
        let is_peak = peak_idx < peaks.len() && peaks[peak_idx] == frame;
        if !active {
            if is_peak {
                out.push(RawSegment {
                    kind: 0,
                    start_5ms: silence_start,
                    end_5ms: frame,
                    midi_pitch: 60.0,
                });
                active = true;
                note_start = frame;
            } else if frame > silence_start + 2 * r {
                let start = frame - r;
                if (start..frame).all(|k| (voicing[k] as f64) >= voicing_thresh) {
                    out.push(RawSegment {
                        kind: 0,
                        start_5ms: silence_start,
                        end_5ms: start,
                        midi_pitch: 60.0,
                    });
                    active = true;
                    note_start = start;
                }
            }
        } else if is_peak {
            out.push(make_voiced(note_start, frame));
            note_start = frame;
        } else if frame > note_start + 2 * r {
            let end = frame - r;
            if (end..frame).all(|k| (voicing[k] as f64) <= voicing_thresh) {
                out.push(make_voiced(note_start, end));
                active = false;
                silence_start = end;
            }
        }
    }
    if active && n > note_start {
        out.push(make_voiced(note_start, n));
    }
    out
}

fn refine_segment_pitches(
    model: &Audio2ScoreModel,
    segments: &mut [RawSegment],
    f0_midi_5ms: &[f32],
    voiced_flag: &[bool],
    mean_mel_5ms: &[f32],
) -> Result<(), String> {
    let norm = model.note_std_normalizer()?;
    let n5 = f0_midi_5ms.len();
    let mut f0_norm_5ms = vec![0.0_f32; n5];
    let mut global_sum = 0.0_f64;
    let mut global_cnt = 0usize;
    for f in 0..n5 {
        let fn_v = norm
            .normalize_scalar(2, f0_midi_5ms[f])
            .map_err(|e| format!("F0 normalization failed: {e}"))?;
        f0_norm_5ms[f] = fn_v;
        if voiced_flag[f] {
            global_sum += fn_v as f64;
            global_cnt += 1;
        }
    }
    let global_mean_norm = if global_cnt > 0 {
        (global_sum / global_cnt as f64) as f32
    } else {
        0.0_f32
    };

    for seg in segments.iter_mut() {
        let s5 = seg.start_5ms.min(n5);
        let e5 = seg.end_5ms.min(n5);
        if e5 <= s5 {
            continue;
        }
        let len5 = e5 - s5;
        let dur_sec = len5 as f64 * 0.005;
        let raw_ctx = [
            if seg.kind == 0 { 1.0_f32 } else { 0.0_f32 },
            if seg.kind == 2 { 1.0_f32 } else { 0.0_f32 },
            0.0_f32,
            (dur_sec.max(0.0) + 0.001).ln() as f32,
        ];
        let mut norm_ctx = [0.0_f32; 4];
        norm.normalize(&raw_ctx, &mut norm_ctx)
            .map_err(|e| format!("Note feature normalization failed: {e}"))?;

        let mut feat10 = vec![0.0_f32; len5 * 10];
        let mut feat2 = vec![0.0_f32; len5 * 2];

        for idx in 0..len5 {
            let f = s5 + idx;
            let rel = if len5 == 1 {
                0.5_f32
            } else {
                idx as f32 / (len5 - 1) as f32
            };
            let centered = f0_norm_5ms[f] - global_mean_norm;
            let mel_m = mean_mel_5ms[f];
            let row10 = &mut feat10[idx * 10..(idx + 1) * 10];
            row10[0] = mel_m;
            row10[1] = norm_ctx[0];
            row10[2] = norm_ctx[1];
            row10[3] = norm_ctx[3];
            row10[4] = if voiced_flag[f] { 1.0_f32 } else { 0.0_f32 };
            row10[5] = centered;
            for b in 0..4 {
                let phase = (rel - (b as f32 - 1.0) / 4.0) * 2.0 * std::f32::consts::PI;
                row10[6 + b] = 0.5 * phase.cos() + 0.5;
            }
            feat2[idx * 2] = centered;
            feat2[idx * 2 + 1] = mel_m;
        }

        let (weights, offsets) = model.forward_pitch_refinement(&feat10, &feat2)?;
        let mut w_sum = 0.0_f64;
        let mut p_sum = 0.0_f64;
        for idx in 0..len5 {
            let w = weights[idx] as f64;
            let corrected = ((f0_norm_5ms[s5 + idx] - global_mean_norm) + offsets[idx]) as f64;
            w_sum += w;
            p_sum += w * corrected;
        }
        let est_norm = if w_sum > 0.0 {
            global_mean_norm as f64 + p_sum / w_sum
        } else {
            global_mean_norm as f64
        };
        seg.midi_pitch = norm
            .denormalize_scalar(2, est_norm as f32)
            .map_err(|e| format!("Pitch denormalization failed: {e}"))? as f64;
    }
    Ok(())
}

fn pitch_candidates_for_est(est: f64) -> Vec<(u8, f64)> {
    let lo = (est - 1.0).floor() as i32;
    let hi = (est + 1.0).ceil() as i32;
    let mut base_pitches = Vec::new();
    let mut base_probs = Vec::new();
    let mut sum_w = 0.0_f64;
    for c in lo..=hi {
        let w = (-4.0 * (c as f64 - est).powi(2)).exp();
        base_pitches.push(c);
        base_probs.push(w);
        sum_w += w;
    }
    if sum_w <= 0.0 {
        return vec![(est.round().clamp(1.0, 127.0) as u8, 0.0)];
    }
    for p in &mut base_probs {
        *p /= sum_w;
    }
    let octave_mass = 0.5 * base_probs[0];
    let mut out = Vec::with_capacity(base_pitches.len() * 3);
    for (&c, &p) in base_pitches.iter().zip(base_probs.iter()) {
        let main_w = p * (1.0 - octave_mass);
        let main_c = c.clamp(1, 127) as u8;
        out.push((main_c, (main_w + 1.0e-10).ln()));
        let oct_w = octave_mass * p * 0.5;
        let oct_lp = (oct_w + 1.0e-10).ln();
        out.push(((c + 12).clamp(1, 127) as u8, oct_lp));
        out.push(((c - 12).clamp(1, 127) as u8, oct_lp));
    }
    out
}

fn score_pitch_transition(trie: &IntervalTrie, history: &[u8]) -> f64 {
    let len = history.len();
    if len <= 1 || history[len - 1] == 0 {
        return 0.0;
    }
    let start = len.saturating_sub(4).max(1);
    let mut keys = Vec::with_capacity(4);
    for i in start..len {
        let prev = history[i - 1];
        let curr = history[i];
        if prev == 0 || curr == 0 {
            keys.clear();
        } else {
            let key = (curr as i32 - prev as i32 + 24).clamp(0, 47) as u8;
            keys.push(key);
        }
    }
    if keys.is_empty() {
        0.0
    } else {
        trie.query_interval_log_prob(&keys)
    }
}

fn smooth_pitch_intervals(trie: &IntervalTrie, segments: &mut [RawSegment]) {
    #[derive(Clone)]
    struct PitchBeam {
        pitches: Vec<u8>,
        score: f64,
    }

    const BEAM_WIDTH: usize = 20;
    let mut beams = vec![PitchBeam {
        pitches: Vec::with_capacity(segments.len()),
        score: 0.0,
    }];

    for seg in segments.iter() {
        if seg.kind == 0 {
            for b in &mut beams {
                b.pitches.push(0);
            }
            continue;
        }
        let cands = pitch_candidates_for_est(seg.midi_pitch);
        let mut next_beams = Vec::with_capacity(beams.len() * cands.len());
        for beam in &beams {
            for &(cand_pitch, cand_lp) in &cands {
                let mut next = beam.clone();
                next.pitches.push(cand_pitch);
                next.score += score_pitch_transition(trie, &next.pitches) + cand_lp;
                next_beams.push(next);
            }
        }
        next_beams.sort_by(|a, b| b.score.total_cmp(&a.score));
        next_beams.truncate(BEAM_WIDTH);
        beams = next_beams;
    }

    if let Some(best) = beams.first() {
        for (segment, &pitch) in segments.iter_mut().zip(&best.pitches) {
            if segment.kind != 0 && pitch > 0 {
                segment.midi_pitch = f64::from(pitch);
            }
        }
    }
}

fn phone_class<'a>(
    lang_set: Option<&'a crate::synthesis::voice::PhoneSet>,
    phone: &str,
) -> Option<&'a str> {
    let ls = lang_set?;
    let info = ls.lookup(phone)?;
    ls.classes_by_symbol.get(info.stored_index).map(String::as_str)
}

fn is_silence_phone(lang_set: Option<&crate::synthesis::voice::PhoneSet>, phone: &str) -> bool {
    matches!(phone, "silence" | "breath" | "sil" | "br" | "pau")
        || matches!(phone_class(lang_set, phone), Some("silence" | "breath"))
}

fn is_vowel_or_diphthong(
    lang_set: Option<&crate::synthesis::voice::PhoneSet>,
    phone: &str,
) -> bool {
    matches!(phone_class(lang_set, phone), Some("vowel" | "diphthong"))
}

fn find_next_voiced_segment(segments: &[RawSegment], start: usize) -> Option<usize> {
    let mut idx = start;
    while idx < segments.len() {
        if segments[idx].kind == 1 {
            return Some(idx);
        }
        if segments.get(idx + 1).is_some_and(|s| s.kind == 0) {
            return None;
        }
        idx += 1;
    }
    None
}

/// Boundary consonant reassignment across rests and voiced notes:
/// moves rest-initial coda phones back to the preceding note, rest-trailing onset phones forward
/// to the following note, and voiced-note trailing non-vowel consonants onto the following vowel-initial note.
fn reassign_boundary_phonemes(
    model: &Audio2ScoreModel,
    lang_index: usize,
    segments: &mut [RawSegment],
    seg_phones: &mut [Vec<String>],
) {
    let lang_set = model.language_phone_set(lang_index);

    // Pass A: voiced segments whose decoded phones contain "sil" or "br" become rests.
    for i in 0..segments.len() {
        if segments[i].kind == 1
            && seg_phones[i]
                .iter()
                .any(|p| p == "sil" || p == "br")
        {
            segments[i].kind = 0;
        }
    }

    // Passes B/C/D: rebalance boundary consonants across rests and consecutive voiced notes.
    for i in 0..segments.len() {
        if segments[i].kind == 0 {
            let mut prev_voiced = None;
            let mut j = i;
            while j > 0 {
                j -= 1;
                if segments[j].kind == 1 {
                    prev_voiced = Some(j);
                    break;
                }
            }
            if let Some(prev_idx) = prev_voiced {
                while seg_phones[i]
                    .first()
                    .is_some_and(|p| !is_silence_phone(lang_set, p))
                {
                    let moved = seg_phones[i].remove(0);
                    seg_phones[prev_idx].push(moved);
                }
            }
            if let Some(next_idx) = find_next_voiced_segment(segments, i) {
                while seg_phones[i]
                    .last()
                    .is_some_and(|p| !is_silence_phone(lang_set, p))
                {
                    let moved = seg_phones[i].pop().unwrap();
                    seg_phones[next_idx].insert(0, moved);
                }
            }
        } else if segments[i].kind == 1
            && !seg_phones[i].is_empty()
            && !matches!(seg_phones[i][0].as_str(), "silence" | "sil")
            && seg_phones[i]
                .last()
                .is_some_and(|p| !is_vowel_or_diphthong(lang_set, p))
            && let Some(next_idx) = find_next_voiced_segment(segments, i + 1)
                && seg_phones[next_idx]
                    .first()
                    .is_some_and(|p| is_vowel_or_diphthong(lang_set, p))
                {
                    let moved = seg_phones[i].pop().unwrap();
                    seg_phones[next_idx].insert(0, moved);
                }
    }
}

fn build_pitch_curve_cents(
    note_segments: &[(usize, usize, f64)],
    f0_midi_5ms: &[f32],
    dt_5ms: f64,
    start_offset: f64,
) -> Vec<(f64, f64)> {
    let n5 = f0_midi_5ms.len();
    let mut curve = Vec::new();
    for &(s5, e5, base_midi) in note_segments {
        if e5 <= s5 || s5 >= n5 {
            continue;
        }
        let lo_f = s5;
        let hi_f = e5.min(n5);
        let mut pts = Vec::new();
        for f in lo_f..hi_f {
            let is_end = f == lo_f || f + 1 == hi_f;
            let keep = if is_end {
                true
            } else if f >= 2 && f + 2 < n5 {
                let v = f0_midi_5ms[f];
                let wlo = f - 2;
                let whi = f + 2;
                (wlo..=whi).all(|j| f0_midi_5ms[j] <= v) || (wlo..=whi).all(|j| f0_midi_5ms[j] >= v)
            } else {
                false
            };
            if keep {
                let cents = (f0_midi_5ms[f] as f64 - base_midi) * 100.0;
                if cents.abs() <= 1200.0 {
                    pts.push((start_offset + f as f64 * dt_5ms, cents));
                }
            }
        }
        simplify_vertical_rdp(&pts, 20.0, &mut curve);
    }
    curve
}

fn simplify_vertical_rdp(pts: &[(f64, f64)], tol_cents: f64, out: &mut Vec<(f64, f64)>) {
    let n = pts.len();
    if n <= 2 {
        out.extend_from_slice(pts);
        return;
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((i0, i1)) = stack.pop() {
        if i1 <= i0 + 1 {
            continue;
        }
        let (t0, y0) = pts[i0];
        let (t1, y1) = pts[i1];
        let dt = t1 - t0;
        let mut max_err = 0.0_f64;
        let mut max_idx = i0;
        for (i, point) in pts.iter().enumerate().take(i1).skip(i0 + 1) {
            let (t, y) = *point;
            let interp = if dt.abs() > 1.0e-12 {
                y0 + (y1 - y0) * ((t - t0) / dt)
            } else {
                y0
            };
            let err = (y - interp).abs();
            if err > max_err {
                max_err = err;
                max_idx = i;
            }
        }
        if max_err > tol_cents {
            keep[max_idx] = true;
            stack.push((i0, max_idx));
            stack.push((max_idx, i1));
        }
    }
    for (idx, &k) in keep.iter().enumerate() {
        if k {
            out.push(pts[idx]);
        }
    }
}
