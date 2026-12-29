use eframe::egui::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StructureAction {
    Update,
    Keep,
    Cancel,
}

/// Asks whether to rewrite the project with the latest SVP structure version
/// when saving over a file that was created by an older version.
pub fn dialog(
    ctx: &Context,
    old_version: i32,
    new_version: i32,
    remember: &mut bool,
) -> Option<StructureAction> {
    let mut action = None;
    let modal = Modal::new(Id::new("save-structure-update"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .corner_radius(4)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(440.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.heading(crate::i18n::t("Update Project Structure"));
            ui.label(crate::lformat!(
                "This project uses structure version {old_version}. Update it to the latest structure version {new_version}?",
            ));
            ui.add_space(2.0);
            ui.checkbox(
                remember,
                crate::i18n::t("Do Not Ask Again Until the Project Is Reopened"),
            );
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let accent = crate::ui::theme::accent(ui);
                let update_btn = Button::new(
                    RichText::new(crate::i18n::t("Yes"))
                        .color(crate::ui::theme::CANVAS()),
                )
                .corner_radius(4);
                if crate::ui::prompt::action_button(ui, update_btn, vec2(96.0, 30.0), true, accent)
                    .clicked()
                {
                    action = Some(StructureAction::Update);
                }
                let keep_btn = Button::new(crate::i18n::t("No")).corner_radius(4);
                if crate::ui::prompt::action_button(
                    ui,
                    keep_btn,
                    vec2(96.0, 30.0),
                    true,
                    crate::ui::theme::BUTTON(),
                )
                .clicked()
                {
                    action = Some(StructureAction::Keep);
                }
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            action = Some(StructureAction::Cancel);
        }
    }
    action
}
