//! Paint-only timeline feedback. Do not allocate input areas or move the user's viewport.
use crate::{
    agent_bridge::{Activity, Phase},
    i18n::t,
    model::{TimeAxis, beats},
};
use eframe::egui::*;
pub(crate) fn color(activity: &Activity) -> Color32 {
    let rgb = match activity.phase {
        Phase::Editing => Color32::from_rgb(178, 140, 255),
        Phase::Preview => Color32::from_rgb(115, 181, 255),
        Phase::Review => Color32::from_rgb(255, 186, 76),
        Phase::Applied => Color32::from_rgb(57, 207, 160),
    };
    rgb.gamma_multiply(activity.opacity)
}
pub(super) fn label(activity: &Activity, time: &TimeAxis) -> String {
    let mut text = t(match activity.phase {
        Phase::Editing => "Agent editing",
        Phase::Preview => "Agent preview",
        Phase::Review => "Agent awaiting approval",
        Phase::Applied => "Agent applied edits",
    })
    .to_owned();
    let regions = &activity.regions;
    if let Some(track) = regions.tracks.first() {
        text.push_str(&format!(" · T{track}"));
        if regions.tracks.len() > 1 {
            text.push_str(&format!(" +{}", regions.tracks.len() - 1))
        }
    }
    for (i, &(a, b)) in regions.spans.iter().take(3).enumerate() {
        let from = time.bar_at(a).0.saturating_add(1);
        let to = time.bar_at(b.saturating_sub(1).max(a)).0.saturating_add(1);
        text.push_str(if i == 0 { " · #" } else { ", #" });
        text.push_str(&from.to_string());
        if to > from {
            text.push_str(&format!("–{to}"))
        }
    }
    if regions.spans.len() > 3 {
        text.push('…')
    }
    text
}
pub(super) fn paint(ui: &Ui, rect: Rect, a: &Activity, x: impl Fn(f64) -> f32) {
    let clip = rect.intersect(ui.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let painter = ui.painter().with_clip_rect(clip);
    let tint = color(a);
    let top = rect.top() + 0.5;
    for &(left, right) in &a.regions.spans {
        let l = x(beats(left));
        let r = x(beats(right)).max(l + 3.0);
        if l > clip.right() || r < clip.left() {
            continue;
        }
        let bar = Rect::from_min_max(
            pos2(l.max(clip.left()), top),
            pos2(r.min(clip.right()), top + 3.0),
        );
        painter.rect_filled(bar, 1.0, tint);
        if rect.height() > 16.0 {
            for edge in [l, r] {
                painter.vline(edge, top..=top + 6.0, Stroke::new(1.5, tint));
            }
        }
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(if a.opacity < 1.0 {
            32
        } else {
            100
        }));
}
