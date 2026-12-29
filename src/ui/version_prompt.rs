use eframe::egui::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Yes,
    No,
    Skip,
}

/// Asks whether to continue opening a project whose file version is older than
/// the latest one this program writes.
pub fn dialog(ctx: &Context, version: i32, latest: i32) -> Option<Action> {
    let mut action = None;
    let modal = Modal::new(Id::new("old-version-open"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .corner_radius(4)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(460.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.heading(crate::i18n::t("Project Version"));
            ui.label(crate::lformat!(
                "This project uses version {version}, which is older than the latest version {latest}. This program can only save it in the newer version. Continue?"
            ));
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let accent = crate::ui::theme::accent(ui);
                let yes_btn = Button::new(
                    RichText::new(crate::i18n::t("Yes"))
                        .color(crate::ui::theme::CANVAS()),
                )
                .corner_radius(4);
                if crate::ui::prompt::action_button(ui, yes_btn, vec2(96.0, 30.0), true, accent)
                    .clicked()
                {
                    action = Some(Action::Yes);
                }
                let no_btn = Button::new(crate::i18n::t("No")).corner_radius(4);
                if crate::ui::prompt::action_button(
                    ui,
                    no_btn,
                    vec2(96.0, 30.0),
                    true,
                    crate::ui::theme::BUTTON(),
                )
                .clicked()
                {
                    action = Some(Action::No);
                }
                let skip_btn = Button::new(crate::i18n::t("Do Not Ask Again")).corner_radius(4);
                if crate::ui::prompt::action_button(
                    ui,
                    skip_btn,
                    vec2(150.0, 30.0),
                    true,
                    crate::ui::theme::BUTTON(),
                )
                .clicked()
                {
                    action = Some(Action::Skip);
                }
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            action = Some(Action::No);
        }
    }
    action
}
