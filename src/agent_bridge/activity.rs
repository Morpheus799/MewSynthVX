//! Passive feedback only. Positions come from validated editor operations, never agent labels.
use super::{Editor, Request};
use crate::model::{GroupRef, Note, QUARTER};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Editing,
    Preview,
    Review,
    Applied,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Regions {
    pub spans: Vec<(i64, i64)>,
    pub tracks: Vec<usize>,
}
impl Regions {
    pub(super) fn mark(&mut self, track: usize, start: i64, end: i64) {
        if track > 0 && !self.tracks.contains(&track) {
            self.tracks.push(track)
        }
        if end < 0 {
            return;
        }
        let mut a = start.max(0);
        let mut b = end.max(a);
        // Group adjacent notes, keep gaps between separate passages visible.
        let gap = QUARTER / 4;
        let first = self
            .spans
            .partition_point(|&(_, y)| y.saturating_add(gap) < a);
        let mut last = first;
        while let Some(&(x, y)) = self.spans.get(last) {
            if x > b.saturating_add(gap) {
                break;
            }
            a = a.min(x);
            b = b.max(y);
            last += 1;
        }
        if first == last {
            self.spans.insert(first, (a, b))
        } else {
            self.spans[first] = (a, b);
            self.spans.drain(first + 1..last);
        }
        if self.spans.len() > 64 {
            let i = self
                .spans
                .windows(2)
                .enumerate()
                .min_by_key(|(_, pair)| pair[1].0 - pair[0].1)
                .unwrap()
                .0;
            self.spans[i].1 = self.spans.remove(i + 1).1;
        }
    }
    pub(super) fn local(&mut self, t: usize, r: &GroupRef, start: i64, end: i64) {
        let a = start
            .saturating_add(r.blick_offset)
            .max(r.blick_absolute_begin);
        let b = end.saturating_add(r.blick_offset).min(r.visible_end());
        if a <= b {
            self.mark(t, a, b)
        }
    }
    pub(super) fn note(&mut self, t: usize, r: &GroupRef, n: &Note) {
        self.local(t, r, n.onset, n.onset.saturating_add(n.duration))
    }
    pub(super) fn curve(
        &mut self,
        t: usize,
        r: &GroupRef,
        before: &[(i64, f64)],
        after: &[(i64, f64)],
    ) {
        let mut left = before.iter().peekable();
        let mut right = after.iter().peekable();
        while left.peek().is_some() || right.peek().is_some() {
            let x = match (left.peek(), right.peek()) {
                (Some(a), Some(b)) if a == b => {
                    left.next();
                    right.next();
                    continue;
                }
                (Some(a), Some(b)) if a.0 <= b.0 => left.next().unwrap().0,
                (Some(_), None) => left.next().unwrap().0,
                _ => right.next().unwrap().0,
            };
            self.local(t, r, x, x)
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Progress(Arc<Mutex<Regions>>);
impl Progress {
    pub fn update(&self, f: impl FnOnce(&mut Regions)) {
        if let Ok(mut regions) = self.0.lock() {
            f(&mut regions)
        }
    }
}
pub(crate) struct Activity {
    pub phase: Phase,
    pub regions: Regions,
    pub opacity: f32,
}
pub(super) struct Indicator {
    instance: u64,
    revision: u64,
    progress: Progress,
    phase: Phase,
    finished: Option<Instant>,
}
impl Indicator {
    pub fn new(editor: &Editor, progress: Progress, phase: Phase) -> Self {
        Self {
            instance: editor.instance,
            revision: editor.revision,
            progress,
            phase,
            finished: None,
        }
    }
    pub fn direct(q: &Request, e: &Editor) -> Self {
        let progress = Progress::default();
        if let Some(i) = q.args["trackIndex"]
            .as_u64()
            .and_then(|i| i.checked_sub(1))
            .map(|i| i as usize)
            && let Some(track) = e.project.tracks.get(i)
        {
            progress.update(|regions| {
                regions.tracks.push(i + 1);
                if let Some(gi) = q.args["groupIndex"].as_u64().and_then(|g| g.checked_sub(1))
                    && let Some(r) = track.references().nth(gi as usize)
                    && let Some(g) = e.project.group(&r.group_id)
                {
                    if let Some(ni) = q.args["noteIndex"].as_u64().and_then(|n| n.checked_sub(1)) {
                        if let Some(n) = g.notes.get(ni as usize) {
                            regions.note(i + 1, r, n)
                        }
                    } else if let (Some(a), Some(b)) = (g.notes.first(), g.notes.last()) {
                        regions.local(i + 1, r, a.onset, b.onset.saturating_add(b.duration));
                    }
                }
            });
        }
        Self::new(e, progress, Phase::Review)
    }
    pub fn show(&self, e: &Editor) -> Option<Activity> {
        if e.instance != self.instance || e.revision != self.revision {
            return None;
        }
        let opacity = if let Some(finished) = self.finished {
            let remaining = Duration::from_secs(4).checked_sub(finished.elapsed())?;
            (remaining.as_secs_f32() / 0.8).min(1.)
        } else {
            1.
        };
        let regions = self.progress.0.try_lock().ok()?.clone();
        Some(Activity {
            phase: self.phase,
            regions,
            opacity,
        })
    }
    pub fn review(&mut self) {
        self.phase = Phase::Review
    }
    pub fn finish(&mut self, e: &Editor, phase: Phase) {
        self.revision = e.revision;
        self.phase = phase;
        self.finished = Some(Instant::now())
    }
    pub fn active(&self) -> bool {
        self.finished.is_none()
    }
}
