use crate::model::{Meter, Project, Tempo, TimeAxis};
use serde::{Deserialize, Serialize};
use std::time::Instant;

const MIN_BPM: f64 = 20.0;
const MAX_BPM: f64 = 999.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostTempoPoint {
    pub position_quarters: f64,
    pub bpm: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostMeterPoint {
    pub bar_index: i32,
    pub numerator: u32,
    pub denominator: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostTransportSnapshot {
    pub playing: bool,
    pub recording: bool,
    pub cycle_active: bool,
    pub sample_rate: f64,
    pub project_time_samples: i64,
    pub project_time_seconds: f64,
    pub project_time_music: Option<f64>,
    pub tempo_bpm: Option<f64>,
    pub time_sig_numerator: Option<i32>,
    pub time_sig_denominator: Option<i32>,
    pub cycle_start_music: Option<f64>,
    pub cycle_end_music: Option<f64>,
    pub ara_tempo_map: Vec<HostTempoPoint>,
    pub ara_meter_map: Vec<HostMeterPoint>,
    #[serde(skip)]
    pub observed_at: Option<Instant>,
}

impl Default for HostTransportSnapshot {
    fn default() -> Self {
        Self {
            playing: false,
            recording: false,
            cycle_active: false,
            sample_rate: 48_000.0,
            project_time_samples: 0,
            project_time_seconds: 0.0,
            project_time_music: None,
            tempo_bpm: None,
            time_sig_numerator: None,
            time_sig_denominator: None,
            cycle_start_music: None,
            cycle_end_music: None,
            ara_tempo_map: Vec::new(),
            ara_meter_map: Vec::new(),
            observed_at: None,
        }
    }
}

impl HostTransportSnapshot {
    pub fn has_tempo_info(&self) -> bool {
        !self.ara_tempo_map.is_empty()
            || self
                .tempo_bpm
                .is_some_and(|bpm| bpm.is_finite() && (MIN_BPM..=MAX_BPM).contains(&bpm))
    }

    pub fn effective_seconds(&self, time: &TimeAxis) -> f64 {
        if let Some(quarters) = self.project_time_music
            && quarters.is_finite()
        {
            return time
                .seconds_at(crate::model::ticks(quarters.max(0.0)))
                .max(0.0);
        }
        self.project_time_seconds.max(0.0)
    }

    /// Position for UI display: extrapolate from the last audio callback using
    /// its capture timestamp so the playhead advances smoothly between blocks.
    pub fn display_seconds_at(&self, time: &TimeAxis, now: Instant) -> f64 {
        let base = self.effective_seconds(time);
        if !self.playing || self.observed_at.is_none() {
            return base;
        }
        let elapsed = self
            .observed_at
            .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f64())
            .clamp(0.0, 0.15);
        let display = base + elapsed;
        // A new host block confirms the wrap. Do not draw past a known loop end
        // or jump back early while the host is prerolling outside its loop.
        if self.cycle_active
            && let (Some(start), Some(end)) = (self.cycle_start_music, self.cycle_end_music)
            && start.is_finite() && end.is_finite() && end > start
        {
            let start = time.seconds_at(crate::model::ticks(start));
            let end = time.seconds_at(crate::model::ticks(end));
            if base >= start && base < end {
                return display.min(end);
            }
        }
        display
    }

    pub fn update_context_fields(&mut self, src: &HostTransportSnapshot) {
        self.playing = src.playing;
        self.recording = src.recording;
        self.cycle_active = src.cycle_active;
        self.sample_rate = src.sample_rate;
        self.project_time_samples = src.project_time_samples;
        self.project_time_seconds = src.project_time_seconds;
        self.project_time_music = src.project_time_music;
        self.tempo_bpm = src.tempo_bpm;
        self.time_sig_numerator = src.time_sig_numerator;
        self.time_sig_denominator = src.time_sig_denominator;
        self.cycle_start_music = src.cycle_start_music;
        self.cycle_end_music = src.cycle_end_music;
        self.observed_at = src.observed_at;
    }
}

/// Synchronizes a project's `TimeAxis` to host tempo and meter markers when available.
/// Returns `true` if `project.time` changed.
pub fn sync_time_axis_from_host(project: &mut Project, host: &HostTransportSnapshot) -> bool {
    let mut updated = project.time.clone();

    if !host.ara_tempo_map.is_empty() {
        let mut raw = Vec::with_capacity(host.ara_tempo_map.len());
        for point in &host.ara_tempo_map {
            if point.bpm.is_finite() {
                raw.push(Tempo {
                    position: crate::model::ticks(point.position_quarters.max(0.0)),
                    bpm: point.bpm.clamp(MIN_BPM, MAX_BPM),
                    extra: Default::default(),
                });
            }
        }
        raw.sort_by_key(|t| t.position);
        let mut tempos: Vec<Tempo> = Vec::with_capacity(raw.len());
        for tempo in raw {
            if let Some(last) = tempos.last_mut()
                && last.position == tempo.position
            {
                // Later marker at the same tick defines the active tempo going forward.
                last.bpm = tempo.bpm;
            } else {
                tempos.push(tempo);
            }
        }
        if let Some(first) = tempos.first_mut() {
            first.position = 0;
        }
        if !tempos.is_empty() {
            updated.tempo = tempos;
        }
    } else if let Some(bpm) = host.tempo_bpm.filter(|b| b.is_finite()) {
        let clamped = bpm.clamp(MIN_BPM, MAX_BPM);
        if let Some(first) = updated.tempo.first_mut() {
            first.bpm = clamped;
            first.position = 0;
            updated.tempo.truncate(1);
        }
    }

    if !host.ara_meter_map.is_empty() {
        let mut meters = Vec::with_capacity(host.ara_meter_map.len());
        for point in &host.ara_meter_map {
            let num = point.numerator.clamp(1, 32);
            let den = normalize_denominator(point.denominator);
            meters.push(Meter {
                index: point.bar_index.max(0),
                numerator: num,
                denominator: den,
                extra: Default::default(),
            });
        }
        if let Some(first) = meters.first_mut() {
            first.index = 0;
        }
        meters.sort_by_key(|m| m.index);
        meters.dedup_by_key(|m| m.index);
        if !meters.is_empty() {
            updated.meter = meters;
        }
    } else if let (Some(num), Some(den)) = (host.time_sig_numerator, host.time_sig_denominator)
        && num > 0
        && den > 0
    {
        let num = (num as u32).clamp(1, 32);
        let den = normalize_denominator(den as u32);
        if let Some(first) = updated.meter.first_mut() {
            first.index = 0;
            first.numerator = num;
            first.denominator = den;
            updated.meter.truncate(1);
        }
    }

    if updated != project.time {
        project.time = updated;
        true
    } else {
        false
    }
}

fn normalize_denominator(value: u32) -> u32 {
    match value {
        1 | 2 | 4 | 8 | 16 | 32 => value,
        v => v.next_power_of_two().clamp(1, 32),
    }
}
