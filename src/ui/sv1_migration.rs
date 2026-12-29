use eframe::egui::*;

/// Confirms importing an old SV1 project as the new version. Accepting
/// converts the project automatically with every migration applied.
pub fn dialog(ctx: &Context) -> Option<bool> {
    let mut answer = None;
    let modal = Modal::new(Id::new("sv1-project-conversion"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .corner_radius(4)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(480.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.heading(crate::i18n::t("Project Conversion"));
            ui.label(crate::i18n::t(
                "Convert this SV1 project? Pitch and tension will be updated, and AI retakes and phoneme strengths will be reset. A new project will be saved as a copy.",
            ));
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let accent = crate::ui::theme::accent(ui);
                let yes_btn = Button::new(
                    RichText::new(crate::i18n::t("Yes")).color(crate::ui::theme::CANVAS()),
                )
                .corner_radius(4);
                if crate::ui::prompt::action_button(ui, yes_btn, vec2(96.0, 30.0), true, accent)
                    .clicked()
                {
                    answer = Some(true);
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
                    answer = Some(false);
                }
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            answer = Some(false);
        }
    }
    answer
}
