use super::{prompt, theme};
use crate::{agent_bridge::Preview, i18n::t};
use eframe::egui::*;

fn display(value: &str) -> String {
    if value.is_empty() {
        return t("(empty)").into();
    }
    // Names and lyrics are project/client input. Keep them out of translated UI labels.
    let mut text = String::new();
    for c in value.chars() {
        if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            text.extend(c.escape_default());
        } else {
            text.push(c);
        }
    }
    text
}

pub(crate) fn show(
    ctx: &Context,
    preview: &Preview,
    project: &str,
    seconds: u64,
    first: bool,
) -> Option<bool> {
    let mut decision = None;
    Window::new(t(preview.title))
        .id(Id::new("external-agent-approval"))
        .default_pos(ctx.content_rect().right_top() + vec2(-415., 88.))
        .order(Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .frame(
            prompt::form_frame()
                .inner_margin(12)
                .stroke(Stroke::new(1., theme::MUTED())),
        )
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.0).clamp(220.0, 370.0));
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.weak(crate::lformat!("External agent · {} s remaining", seconds));
            ui.strong(display(project));
            ui.label(display(&preview.track));
            if let Some(line) = &preview.location {
                ui.weak(display(line));
            }
            ScrollArea::vertical()
                .max_height((ctx.content_rect().height() * 0.38).min(280.0))
                .show(ui, |ui| {
                    for change in &preview.changes {
                        ui.separator();
                        ui.label(RichText::new(t(change.label)).strong());
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(display(&change.before));
                            ui.label("→");
                            ui.colored_label(theme::accent(ui), display(&change.after));
                        });
                    }
                });
            ui.weak(t("This edit can be undone. It will not save the file."));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let accent = theme::accent(ui);
                let allow = Button::new(RichText::new(t("Allow once")).color(theme::CANVAS()));
                if prompt::action_button(
                    ui,
                    allow,
                    vec2(116., 30.),
                    !first && ui.input(|i| i.focused),
                    accent,
                )
                .clicked()
                {
                    decision = Some(true);
                }
                let deny = prompt::action_button(
                    ui,
                    Button::new(t("Reject")),
                    vec2(88., 30.),
                    true,
                    theme::BUTTON(),
                );
                if deny.clicked() {
                    decision = Some(false);
                }
            });
        });
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        Some(false)
    } else {
        decision
    }
}
