use super::jsm::JsmModel;
use crate::synthesis::voice::Result;
use std::{collections::HashMap, path::Path};

const START_END_ID: u32 = 0;

/// Joint-sequence model wrapper for Japanese kanji-to-kana conversion (`japanese-kanji-jsm.data`).
pub(crate) struct KanjiJsm(JsmModel);

struct DpState<'a> {
    token_id: Option<u32>,
    log_prob: f64,
    prev_layer: usize,
    prev_idx: usize,
    reading: &'a str,
}

impl KanjiJsm {
    /// Loads and parses a binary kanji JSM file from `path`.
    pub(crate) fn load(path: &Path) -> Result<Self> {
        JsmModel::load(path).map(Self)
    }

    /// Converts a token containing Japanese kanji (and optional inline kana) into kana via Viterbi decoding.
    pub(crate) fn transliterate(&self, text: &str) -> Option<String> {
        let mut char_bounds: Vec<usize> = text.char_indices().map(|(idx, _)| idx).collect();
        let len = char_bounds.len();
        if len == 0 {
            return None;
        }
        char_bounds.push(text.len());

        let mut layers: Vec<Vec<DpState<'_>>> = Vec::with_capacity(len + 1);
        layers.resize_with(len + 1, Vec::new);
        layers[0].push(DpState {
            token_id: Some(START_END_ID),
            log_prob: 0.0,
            prev_layer: 0,
            prev_idx: 0,
            reading: "",
        });
        let mut state_slots: Vec<HashMap<Option<u32>, usize>> = vec![HashMap::new(); len + 1];

        for i in 0..len {
            if layers[i].is_empty() {
                continue;
            }
            let max_span = self.0.max_token_chars.min(len - i);
            let mut matched = false;
            for span in 1..=max_span {
                let sub = &text[char_bounds[i]..char_bounds[i + span]];
                let Some(candidates) = self.0.emissions.get(sub) else {
                    continue;
                };
                matched = true;
                for item in candidates {
                    self.relax_transition(
                        &mut layers,
                        &mut state_slots,
                        i,
                        i + span,
                        item.token_id,
                        item.compact_target.as_ref(),
                    );
                }
            }
            if !matched {
                let ch_slice = &text[char_bounds[i]..char_bounds[i + 1]];
                let next_id = self.0.fallback_ids.get(ch_slice).copied();
                self.relax_transition(&mut layers, &mut state_slots, i, i + 1, next_id, ch_slice);
            }
        }

        let (mut layer, mut idx) = (len, self.best_final_index(&layers[len])?);
        let mut pieces: Vec<&str> = Vec::with_capacity(len);
        while layer > 0 {
            let state = &layers[layer][idx];
            if !state.reading.is_empty() {
                pieces.push(state.reading);
            }
            layer = state.prev_layer;
            idx = state.prev_idx;
        }
        pieces.reverse();
        Some(pieces.concat())
    }

    fn relax_transition<'a>(
        &self,
        layers: &mut [Vec<DpState<'a>>],
        state_slots: &mut [HashMap<Option<u32>, usize>],
        from_layer: usize,
        to_layer: usize,
        next_id: Option<u32>,
        reading: &'a str,
    ) {
        let mut best = (f64::NEG_INFINITY, 0usize);
        for (prev_idx, prev_state) in layers[from_layer].iter().enumerate() {
            let score =
                prev_state.log_prob + self.0.transition_log_prob(prev_state.token_id, next_id);
            if score > best.0 {
                best = (score, prev_idx);
            }
        }
        if !best.0.is_finite() {
            return;
        }
        if let Some(&slot) = state_slots[to_layer].get(&next_id) {
            if best.0 > layers[to_layer][slot].log_prob {
                layers[to_layer][slot] = DpState {
                    token_id: next_id,
                    log_prob: best.0,
                    prev_layer: from_layer,
                    prev_idx: best.1,
                    reading,
                };
            }
        } else {
            let slot = layers[to_layer].len();
            layers[to_layer].push(DpState {
                token_id: next_id,
                log_prob: best.0,
                prev_layer: from_layer,
                prev_idx: best.1,
                reading,
            });
            state_slots[to_layer].insert(next_id, slot);
        }
    }

    fn best_final_index(&self, final_layer: &[DpState<'_>]) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (idx, state) in final_layer.iter().enumerate() {
            let total =
                state.log_prob + self.0.transition_log_prob(state.token_id, Some(START_END_ID));
            if best.is_none_or(|(_, best_score)| total > best_score) {
                best = Some((idx, total));
            }
        }
        best.map(|(idx, _)| idx)
    }
}
