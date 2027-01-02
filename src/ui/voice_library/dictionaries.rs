use crate::{
    app::App,
    i18n::t,
    synthesis::settings::VoiceSelection,
};
use eframe::egui::*;

pub(crate) fn choice(app: &mut App, ui: &mut Ui, voice: &VoiceSelection) {
    let settings = &app.synthesis.library.settings;
    let Some(entry) = app.synthesis.library.entry(voice) else { return };
    let Some(family) = entry.family else { return };
    let data = &settings.phoneme_data;
    let automatic = settings.default_phonemes(&voice.database_id, family, voice.revision)
        .map_or_else(|| t("Not specified").to_owned(), |version| {
            format!("{} · {}", t("Automatic"), version.label())
        });
    let original = data.selected(&voice.database_id, voice.revision);
    let mut chosen = original;
    let label = chosen.and_then(|source| data.name(source)).unwrap_or(&automatic);
    ui.label(t("Phoneme data"));
    ComboBox::from_id_salt(("voice-phonemes", &voice.database_id, voice.revision))
        .selected_text(label)
        .width(ui.available_width().min(366.))
        .wrap()
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, None, &automatic);
            for source in data.sources() {
                let Some(path) = data.path(source) else { continue };
                if let Some(name) = data.name(source) {
                    ui.selectable_value(&mut chosen, Some(source), name)
                        .on_hover_text(path.display().to_string());
                }
            }
        });
    if chosen != original {
        let mut next = data.clone();
        next.select(voice.clone(), chosen);
        app.synthesis.replace_phoneme_data(next);
    }
}
