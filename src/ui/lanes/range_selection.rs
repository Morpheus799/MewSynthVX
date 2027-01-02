use super::{active_lane, parameter_unavailable, selection};
use crate::{
    app::App,
    model::{Parameter, QUARTER},
};
use std::collections::{BTreeMap, BTreeSet};

fn target(app: &App) -> Parameter {
    if app.parameter_lane.focused
        && let Some(lane) = active_lane(app)
    {
        lane.foreground.clone()
    } else if app.editor.current_track().is_instrument() {
        Parameter::Loudness
    } else {
        Parameter::Pitch
    }
}

pub fn selection_available(app: &App) -> bool {
    if app.editor.track_focus
        || app.editor.group_focus
        || app.piano_collapsed
        || app.gesture.is_some()
        || app.editor.is_editing()
        || app.editor.current_track().is_instrumental()
        || app.editor.active_ref().is_none()
        || app.editor.group().is_none()
        || (!app.editor.current_track().is_instrument() && crate::ui::phonemes::phoneme_active(app))
    {
        return false;
    }
    let parameter = target(app);
    selection::editable(app, &parameter) && parameter_unavailable(app, &parameter).is_none()
}

pub fn has_notes(app: &App) -> bool {
    !app.editor.selected.is_empty()
        && app.editor.active_ref().is_some_and(|reference| {
            app.editor.notes().iter().any(|note| {
                app.editor.selected.contains(&note.id) && reference.note_range(note).is_some()
            })
        })
}

fn note_ranges(app: &App) -> Vec<(i64, i64)> {
    let Some(reference) = app.editor.active_ref() else {
        return Vec::new();
    };
    let mut intervals: Vec<_> = app
        .editor
        .notes()
        .iter()
        .filter(|n| app.editor.selected.contains(&n.id))
        .filter_map(|n| reference.note_range(n))
        .map(|(a, b)| {
            (
                a.saturating_sub(reference.blick_offset),
                b.saturating_sub(reference.blick_offset),
            )
        })
        .collect();
    intervals.sort_unstable();
    intervals
}

fn select(app: &mut App, parameter: Parameter, times: BTreeSet<i64>) {
    let reference = app.editor.active_ref().unwrap();
    let lane = if app.editor.current_track().is_instrument() {
        Some(&app.view.instrument_lanes.curve).filter(|l| l.visible && l.foreground == parameter)
    } else {
        active_lane(app)
            .filter(|l| l.foreground == parameter)
            .or_else(|| {
                app.view
                    .lanes
                    .iter()
                    .find(|l| l.visible && l.foreground == parameter)
            })
    };
    app.parameter_lane.owner = Some(selection::Owner {
        track: app.editor.track,
        reference: reference.id,
        group: reference.group_id.clone(),
        lane: lane.map_or(0, |l| l.id),
        target: parameter,
    });
    app.parameter_lane.focused = true;
    app.parameter_lane.range_revision = Some((app.editor.instance, app.editor.revision));
    app.parameter_lane.others.clear();
    app.parameter_lane.anchor = times.first().copied();
    app.parameter_lane.selected = times;
}

fn points_in(app: &App, target: &Parameter, ranges: &[(i64, i64)]) -> BTreeSet<i64> {
    let mut times = BTreeSet::new();
    if let Some(curve) = app.editor.automation(target) {
        for &(a, b) in ranges {
            let begin = curve.points.partition_point(|p| p.0 < a);
            let end = curve.points.partition_point(|p| p.0 < b);
            times.extend(curve.points[begin..end].iter().map(|p| p.0));
        }
    }
    times
}

fn parameters(app: &App) -> Vec<Parameter> {
    if app.editor.current_track().is_instrument() {
        return vec![
            Parameter::Vibrato,
            Parameter::Loudness,
            Parameter::Breathiness,
        ];
    }
    let mut parameters: Vec<_> = Parameter::ALL
        .into_iter()
        .filter(|p| selection::editable(app, p) && parameter_unavailable(app, p).is_none())
        .collect();
    if let Some(group) = app.editor.group() {
        parameters.extend(group.vocal_modes.keys().cloned().map(Parameter::VocalMode));
    }
    parameters
}

fn select_ranges(app: &mut App, ranges: &[(i64, i64)]) {
    let foreground = target(app);
    let mut by_parameter: BTreeMap<_, _> = parameters(app)
        .into_iter()
        .chain(std::iter::once(foreground.clone()))
        .filter_map(|p| {
            let times = points_in(app, &p, ranges);
            (!times.is_empty()).then(|| (super::script_selection::key(&p), times))
        })
        .collect();
    if by_parameter.is_empty() {
        super::parameter_clear(app);
        return;
    }
    let points = by_parameter
        .remove(&super::script_selection::key(&foreground))
        .unwrap_or_default();
    select(app, foreground, points);
    app.parameter_lane.others = by_parameter;
}

pub fn select_all_parameters(app: &mut App) {
    if !selection_available(app) {
        return;
    }
    let reference = app.editor.active_ref().unwrap();
    let range = (
        reference
            .blick_absolute_begin
            .saturating_sub(reference.blick_offset),
        reference
            .visible_end()
            .saturating_sub(reference.blick_offset),
    );
    select_ranges(app, &[range]);
}

pub fn select_note_parameters(app: &mut App) {
    if !selection_available(app) {
        return;
    }
    let ranges = note_ranges(app);
    if ranges.is_empty() {
        return;
    }
    select_ranges(app, &ranges);
}

pub fn add_anchors(app: &mut App) {
    if !selection_available(app) {
        return;
    }
    let ranges = note_ranges(app);
    if ranges.is_empty() {
        return;
    }
    let parameter = target(app);
    app.editor.begin("Add Anchor Points");
    let curve = app.editor.group_mut().unwrap().automation_mut(&parameter);
    let default = parameter.default_value() as f32;
    let mut times = BTreeSet::new();
    for (a, b) in ranges {
        let duration = b.saturating_sub(a);
        let positions = if duration <= QUARTER / 4 {
            [a + duration / 2; 2]
        } else {
            [a + QUARTER / 8, b - QUARTER / 8]
        };
        times.extend(positions);
    }
    // Sample the original curve before inserting any points into cubic segments.
    let anchors: Vec<_> = times
        .iter()
        .filter(|&&t| curve.points.binary_search_by_key(&t, |p| p.0).is_err())
        .map(|&t| (t, f64::from(curve.sample(t, default))))
        .collect();
    for (time, value) in anchors {
        curve.insert(time, value);
    }
    app.editor.finish();
    select(app, parameter, times);
}

pub(super) fn selected_curves(app: &App) -> Vec<(Parameter, &BTreeSet<i64>)> {
    let Some(owner) = &app.parameter_lane.owner else {
        return vec![];
    };
    let mut result = vec![(owner.target.clone(), &app.parameter_lane.selected)];
    if app.parameter_lane.range_revision.is_some() {
        for (key, times) in &app.parameter_lane.others {
            if let Some(p) = super::script_selection::parameter(key)
                && selection::editable(app, &p)
                && parameter_unavailable(app, &p).is_none()
            {
                result.push((p, times));
            }
        }
    }
    result
}

pub(super) fn delete_points(app: &mut App, label: &str) {
    // Leave the notes in place even when they defined the parameter range.
    let selected: Vec<_> = selected_curves(app)
        .into_iter()
        .filter(|(_, times)| !times.is_empty())
        .map(|(p, times)| (p, times.clone()))
        .collect();
    if !selected.is_empty() {
        app.editor.begin(label);
        if let Some(group) = app.editor.group_mut() {
            for (parameter, times) in selected {
                if group.automation(&parameter).is_some() {
                    group
                        .automation_mut(&parameter)
                        .points
                        .retain(|p| !times.contains(&p.0));
                }
            }
        }
        app.editor.finish();
    }
    super::parameter_clear(app);
}
