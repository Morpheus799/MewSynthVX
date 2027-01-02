mod category;
mod catalog;
mod state;
pub(crate) use state::{ResourceKey, ResourceManagerState, ResourceScope};
pub use category::{Category, dialogs, search_products};

use super::{
    child,
    icons::{Icon, IconButton},
    theme::*,
};
use crate::app::App;
use crate::synthesis::{
    instruments::Entry as InstrumentEntry,
    voice::{VoiceCatalogEntry, VoiceProductKey},
};
use eframe::egui::*;
use std::collections::BTreeMap;
pub const SURFACE: Color32 = Color32::from_rgb(27, 27, 27);
pub const CARD: Color32 = Color32::from_rgb(38, 38, 38);
pub const ACCENT: Color32 = Color32::from_rgb(120, 214, 24);
pub const INK: Color32 = Color32::from_rgb(242, 242, 242);
pub const HEADER_HEIGHT: f32 = 68.;
pub(crate) fn error_label(ui: &mut Ui, value: impl Into<String>) {
    let value = crate::i18n::message(&value.into());
    ui.add(Label::new(RichText::new(value).color(Color32::from_rgb(218, 142, 126))).selectable(false).wrap());
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Default,
    Name,
    NameReverse,
    Version,
}
impl Sort {
    pub fn label(self) -> &'static str {
        crate::i18n::t(match self {
            Self::Default => "Default",
            Self::Name => "Name A-Z",
            Self::NameReverse => "Name Z-A",
            Self::Version => "Newest Version",
        })
    }
}
pub fn dialog<T>(
    ctx: &Context,
    id: &str,
    data: &mut T,
    mut header: impl FnMut(&mut T, &mut Ui, Rect) -> bool,
    mut content: impl FnMut(&mut T, &mut Ui),
) -> bool {
    let size = (ctx.content_rect().size() - vec2(32., 40.))
        .min(vec2(1120., 650.))
        .max(vec2(260., 240.));
    let mut close = false;
    let modal = Modal::new(Id::new(id))
        .backdrop_color(Color32::from_black_alpha(105))
        .frame(
            Frame::new()
                .fill(SURFACE)
                .corner_radius(5)
                .stroke(Stroke::new(1., Color32::from_rgb(50, 50, 50))),
        )
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_HEIGHT));
            close = header(data, ui, head);
            ui.painter().hline(
                head.x_range(),
                head.bottom(),
                Stroke::new(1., Color32::from_rgb(20, 20, 20)),
            );
            let margin = (rect.width() * 0.08).clamp(16., 90.);
            let body = Rect::from_min_max(
                pos2(rect.left() + margin, head.bottom() + 26.),
                rect.max - vec2(margin, 16.),
            );
            let mut body = child(ui, body, (id, "content"));
            ScrollArea::vertical()
                .id_salt((id, "scroll"))
                .auto_shrink([false, false])
                .show(&mut body, |ui| {
                    ui.set_width(ui.available_width());
                    content(data, ui);
                });
        });
    close || (modal.is_top_modal && !modal.any_popup_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)))
}
pub struct HeaderAction {
    pub close: bool,
    pub resources: bool,
}

pub fn header(ui: &mut Ui, rect: Rect, close_label: &'static str) -> HeaderAction {
    let main = Rect::from_min_max(
        rect.min + vec2(22., 12.),
        pos2(rect.right() - 18., rect.top() + 54.),
    );
    let mut bar = child(ui, main, "resource-manager-header");
    bar.spacing_mut().interact_size.y = 34.;
    let mut action = HeaderAction { close: false, resources: false };
    bar.horizontal(|ui| {
        if rect.width() >= 420. {
            let (logo, _) = ui.allocate_exact_size(Vec2::splat(27.), Sense::hover());
            Icon::Brand.paint(ui, logo, Color32::WHITE);
            ui.label(
                RichText::new("MewSynthVX")
                    .font(section_title_font())
                    .size(18.)
                    .color(INK),
            );
        }
        ui.label(
            RichText::new(crate::i18n::t("Product Manager"))
                .size(13.)
                .color(MUTED()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            action.close = ui
                .add(
                    IconButton::new(Icon::Close, close_label)
                        .size(Vec2::splat(28.))
                        .icon_size(15.),
                )
                .clicked();
            action.resources = ui
                .add(
                    IconButton::new(Icon::Settings, crate::i18n::t("Resources"))
                        .size(Vec2::splat(28.))
                        .icon_size(18.),
                )
                .clicked();
        });
    });
    action
}
pub fn search(ui: &mut Ui, query: &mut String, width: f32, hint: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
    ui.painter()
        .rect_filled(rect, 4, Color32::from_rgb(43, 43, 43));
    let center = rect.left_center() + vec2(19., -1.);
    ui.painter()
        .circle_stroke(center, 5.5, Stroke::new(1.8, TEXT()));
    ui.painter().line_segment(
        [center + vec2(4., 4.), center + vec2(9., 9.)],
        Stroke::new(1.8, TEXT()),
    );
    let has_text = !query.is_empty();
    let mut input = child(
        ui,
        Rect::from_min_max(
            rect.min + vec2(35., 0.),
            rect.max - vec2(if has_text { 30. } else { 8. }, 0.),
        ),
        ui.id().with("resource-search"),
    );
    input.add_sized(
        input.max_rect().size(),
        TextEdit::singleline(query)
            .frame(Frame::NONE)
            .font(FontId::proportional(14.))
            .hint_text(hint)
            .vertical_align(Align::Center)
            .margin(Vec2::ZERO),
    );
    if has_text {
        let mut clear = child(
            ui,
            Rect::from_center_size(rect.right_center() - vec2(16., 0.), Vec2::splat(24.)),
            "clear-resource-search",
        );
        if clear
            .add(
                IconButton::new(Icon::Close, crate::i18n::t("Clear Search"))
                    .size(Vec2::splat(24.))
                    .icon_size(12.),
            )
            .clicked()
        {
            query.clear();
        }
    }
}
pub fn product<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .corner_radius(13)
        .inner_margin(20)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}
pub fn toolbar_style(ui: &mut Ui) {
    ui.spacing_mut().interact_size.y = 36.;
    ui.visuals_mut().widgets.inactive.bg_fill = CARD;
    ui.visuals_mut().widgets.inactive.weak_bg_fill = CARD;
    crate::ui::theme::set_widget_corner_radius(ui, 4);
}
pub fn sorting(ui: &mut Ui, sort: &mut Sort) {
    let reverse=ui.layout().main_dir()==Direction::RightToLeft;
    if !reverse {ui.label(RichText::new(crate::i18n::t("Sort By")).color(MUTED()));}
    crate::ui::theme::dropdown("resource-manager-sort")
        .width(90.)
        .selected_text(sort.label())
        .show_ui(ui, |ui| {
            for s in [Sort::Default, Sort::Name, Sort::NameReverse, Sort::Version] {
                ui.selectable_value(sort, s, s.label());
            }
        });
    if reverse {ui.label(RichText::new(crate::i18n::t("Sort By")).color(MUTED()));}
}
pub fn more(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(26.), Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, 13, BORDER());
    }
    for offset in [-5., 0., 5.] {
        ui.painter()
            .circle_filled(rect.center() + vec2(0., offset), 1.5, MUTED());
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    let parent = ui.layer_id();
    Popup::menu(&response).show(|ui| {
        crate::ui::popup::register_child(ui.ctx(), parent, ui.layer_id());
        content(ui);
    });
}
pub fn details_action(ui: &mut Ui, expanded: &mut Option<String>, database_id: &str) {
    let open = expanded.as_deref() == Some(database_id);
    if ui.button(crate::i18n::t(if open { "Hide Details" } else { "Details and Diagnostics" })).clicked() {
        *expanded = if open { None } else { Some(database_id.to_owned()) };
        ui.close();
    }
}
fn resource_details_button(ui: &mut Ui, expanded: &mut Option<ResourceKey>, key: ResourceKey) {
    let open = expanded.as_ref() == Some(&key);
    if ui.button(crate::i18n::t(if open { "Hide Details" } else { "Details and Diagnostics" })).clicked() {
        *expanded = if open { None } else { Some(key) };
        ui.close();
    }
}
pub fn action_button(ui: &mut Ui, label: &str, size: Vec2, enabled: bool, outline: bool) -> Response {
    let button = Button::new(RichText::new(label).size(13.).color(if !enabled {
        MUTED()
    } else if outline {
        ACCENT
    } else {
        SURFACE
    }))
    .corner_radius(4)
    .stroke(Stroke::new(0.8, if enabled { ACCENT } else { BORDER() }));
    let fill = if !enabled || outline { CARD } else { ACCENT };
    super::prompt::action_button(ui, button, size, enabled, fill)
}

pub(crate) fn unified_dialogs(app: &mut App, ctx: &Context) {
    if app.instrument_manager {
        app.instrument_manager = false;
        app.resources.open(ResourceScope::Instruments);
    } else if app.voice_manager {
        app.voice_manager = false;
        app.resources.open(ResourceScope::Voices);
    }
    if !app.resources.open { return; }
    let close = dialog(
        ctx,
        "unified-resource-manager",
        app,
        |app, ui, rect| {
            let action = header(ui, rect, crate::i18n::t("Close Product Manager"));
            if action.resources {
                crate::ui::settings::open_resources(app, ui.ctx());
            }
            action.close || action.resources
        },
        |app, ui| unified_content(app, ui),
    );
    if close { app.resources.close(); }
}

fn unified_content(app: &mut App, ui: &mut Ui) {
    toolbar_style(ui);
    let problem_count = catalog::items(app).into_iter().filter(|item| item.is_problem()).count();
    if app.resources.scope == ResourceScope::All && problem_count > 0 {
        Frame::new().fill(Color32::from_rgb(73, 48, 42)).corner_radius(6).inner_margin(10.).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::t("Some resources need attention."));
                if ui.button(crate::lformat!("{} ({problem_count})", crate::i18n::t("Show Problems"))).clicked() {
                    app.resources.scope = ResourceScope::Problems;
                }
            });
        });
        ui.add_space(8.);
    }
    ui.horizontal(|ui| {
        ui.label(crate::i18n::t("Resources"));
        for (scope, label) in [
            (ResourceScope::All, "All"),
            (ResourceScope::Voices, "Voices"),
            (ResourceScope::Instruments, "Instruments"),
            (ResourceScope::Problems, "Problems"),
        ] {
            if ui.selectable_label(app.resources.scope == scope, crate::i18n::t(label)).clicked() {
                app.resources.scope = scope;
            }
        }
        let filter = ui.button(crate::i18n::t("Filter"));
        Popup::from_toggle_button_response(&filter).width(180.).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.checkbox(&mut app.resources.loadable_only, crate::i18n::t("Loadable only"));
        });
        sorting(ui, &mut app.resources.sort);
    });
    search(ui, &mut app.resources.query, ui.available_width(), crate::i18n::t("Search resources"));
    ui.add_space(12.0);
    let query = app.resources.query.trim().to_lowercase();
    let show_voices = matches!(app.resources.scope, ResourceScope::All | ResourceScope::Voices | ResourceScope::Problems);
    let show_instruments = matches!(app.resources.scope, ResourceScope::All | ResourceScope::Instruments | ResourceScope::Problems);
    if show_voices {
        if let Some(catalog) = app.synthesis.library.catalog() {
            let mut groups: BTreeMap<VoiceProductKey, Vec<VoiceCatalogEntry>> = BTreeMap::new();
            for entry in &catalog.entries { groups.entry(entry.product_key()).or_default().push(entry.clone()); }
            for versions in groups.values_mut() { versions.sort_by_key(|entry| std::cmp::Reverse(entry.revision)); }
            let mut groups: Vec<_> = groups.into_iter().collect();
            groups.sort_by(|(_, left), (_, right)| resource_order(&app.resources.sort, &left[0], &right[0], |entry| entry.localized_display_name(), |entry| entry.revision));
            for (product_key, versions) in groups {
                let entry = if app.resources.scope == ResourceScope::Problems {
                    versions.iter().find(|entry| !entry.availability.is_loadable()).cloned()
                } else { select_voice_version(app, &product_key, &versions) };
                let Some(entry) = entry else { continue; };
                let problem = !entry.availability.is_loadable();
                if app.resources.loadable_only && problem { continue; }
                let matches = query.is_empty()
                    || entry.localized_display_name().to_lowercase().contains(&query)
                    || entry.localized_vendor().to_lowercase().contains(&query)
                    || entry.database_id.to_lowercase().contains(&query)
                    || entry.languages.iter().any(|language| language.to_lowercase().contains(&query));
                if (app.resources.scope == ResourceScope::Problems && !problem) || !matches { continue; }
                voice_card(app, ui, &entry, &versions);
            }
        }
    }
    if show_instruments {
        let mut groups: BTreeMap<String, Vec<InstrumentEntry>> = BTreeMap::new();
        for entry in &app.synthesis.instruments.catalog.entries { groups.entry(entry.selection.database_id.clone()).or_default().push(entry.clone()); }
        for versions in groups.values_mut() { versions.sort_by_key(|entry| std::cmp::Reverse(entry.selection.revision)); }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by(|(_, left), (_, right)| resource_order(&app.resources.sort, &left[0], &right[0], |entry| crate::i18n::t(&entry.name), |entry| entry.selection.revision));
        for (database_id, versions) in groups {
            let entry = if app.resources.scope == ResourceScope::Problems {
                versions.iter().find(|entry| entry.auxiliary.is_none()).cloned()
            } else { select_instrument_version(app, &database_id, &versions) };
            let Some(entry) = entry else { continue; };
            let problem = entry.auxiliary.is_none();
            if app.resources.loadable_only && problem { continue; }
            let matches = query.is_empty()
                || entry.name.to_lowercase().contains(&query)
                || crate::i18n::t(&entry.name).to_lowercase().contains(&query)
                || entry.vendor.to_lowercase().contains(&query)
                || database_id.to_lowercase().contains(&query);
            if (app.resources.scope == ResourceScope::Problems && !problem) || !matches { continue; }
            instrument_card(app, ui, &entry, &versions);
        }
        if matches!(app.resources.scope, ResourceScope::All | ResourceScope::Instruments | ResourceScope::Problems) {
            for unavailable in &app.synthesis.instruments.catalog.unavailable {
                let matches = query.is_empty() || unavailable.selection.database_id.to_lowercase().contains(&query);
                if !matches || app.resources.loadable_only || (app.resources.scope == ResourceScope::Problems && unavailable.errors.is_empty()) { continue; }
                product(ui, |ui| {
                    ui.label(RichText::new(crate::lformat!("{} · v{}", crate::i18n::t("Unavailable instrument"), unavailable.selection.revision)).strong().color(INK));
                    ui.weak(unavailable.selection.database_id.clone());
                    error_label(ui, unavailable.errors.join("\n"));
                });
            }
        }
    }
}

fn resource_order<T>(sort: &Sort, left: &T, right: &T, name: impl Fn(&T) -> &str, revision: impl Fn(&T) -> crate::synthesis::voice::VoiceRevision) -> std::cmp::Ordering {
    let names = || name(left).to_lowercase().cmp(&name(right).to_lowercase());
    match sort {
        Sort::NameReverse => names().reverse(),
        Sort::Version => revision(right).cmp(&revision(left)).then_with(names),
        _ => names(),
    }
}

fn select_voice_version(app: &App, key: &VoiceProductKey, versions: &[VoiceCatalogEntry]) -> Option<VoiceCatalogEntry> {
    if let Some(selection) = app.resources.selected_voice_versions.get(key)
        && let Some(entry) = versions.iter().find(|entry| entry.selection() == *selection) { return Some(entry.clone()); }
    if let Some(selection) = app.voice_selection()
        && let Some(entry) = versions.iter().find(|entry| entry.selection() == selection) { return Some(entry.clone()); }
    versions.iter().find(|entry| entry.availability.is_loadable()).or_else(|| versions.first()).cloned()
}

fn select_instrument_version(app: &App, database_id: &str, versions: &[InstrumentEntry]) -> Option<InstrumentEntry> {
    if let Some(revision) = app.resources.selected_instrument_versions.get(database_id)
        && let Some(entry) = versions.iter().find(|entry| &entry.selection.revision == revision) { return Some(entry.clone()); }
    if let Some(entry) = crate::ui::instruments::current(app)
        && entry.selection.database_id == database_id
        && let Some(version) = versions.iter().find(|version| version.selection == entry.selection) { return Some(version.clone()); }
    versions.iter().find(|entry| entry.auxiliary.is_some()).or_else(|| versions.first()).cloned()
}

fn voice_card(app: &mut App, ui: &mut Ui, entry: &VoiceCatalogEntry, versions: &[VoiceCatalogEntry]) {
    let key = ResourceKey::Voice(entry.database_id.clone(), entry.revision);
    let current = app.voice_selection().as_ref() == Some(&entry.selection());
    let loaded = !matches!(app.synthesis.voice_state(&entry.selection()), crate::synthesis::runtime::VoiceState::Unloaded);
    let loadable = entry.availability.is_loadable();
    product(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(entry.localized_display_name()).strong().color(INK));
                ui.weak(format!("{} · {}", entry.localized_vendor(), crate::ui::voice_library::family_name(entry)));
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::lformat!("Version {}", entry.revision));
                    if current { ui.colored_label(ACCENT, crate::i18n::t("Current Track")); }
                    else if loaded { ui.colored_label(ACCENT, crate::i18n::t("Loaded")); }
                    else if !loadable { ui.colored_label(Color32::LIGHT_RED, crate::i18n::t("Unavailable")); }
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut selected = entry.selection();
                crate::ui::theme::dropdown("unified-voice-version").selected_text(format!("v{}", selected.revision)).show_ui(ui, |ui| {
                    for version in versions {
                        if ui.selectable_value(&mut selected, version.selection(), format!("v{}", version.revision)).clicked() {
                            app.resources.selected_voice_versions.insert(entry.product_key(), selected.clone());
                        }
                    }
                });
                if ui.button(crate::i18n::t("Load Voice")).clicked() && loadable { app.load_voice_product(selected); }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if !entry.languages.is_empty() { ui.weak(entry.languages.join(" · ")); }
            if ui.button(crate::i18n::t("Open Folder")).clicked() { if let Err(error) = crate::platform::open_in_file_manager(&entry.directory) { app.error = Some(error); } }
            resource_details_button(ui, &mut app.resources.expanded, key.clone());
            if ui.button(crate::ui::product_removal::Kind::Voice.menu_label()).clicked() { crate::ui::voice_library::request_removal(app, ui.ctx(), entry); }
        });
        if app.resources.expanded.as_ref() == Some(&key) { ui.separator(); crate::ui::voice_library::show_details(app, ui, entry); }
    });
}

fn instrument_card(app: &mut App, ui: &mut Ui, entry: &InstrumentEntry, versions: &[InstrumentEntry]) {
    let key = ResourceKey::Instrument(entry.selection.database_id.clone(), entry.selection.revision);
    let current = crate::ui::instruments::current(app).is_some_and(|current| current.selection == entry.selection);
    let loadable = entry.auxiliary.is_some();
    product(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(crate::i18n::t(&entry.name)).strong().color(INK));
                ui.weak(format!("{} · {}", entry.vendor, crate::i18n::t("Instrument")));
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::lformat!("Version {}", entry.selection.revision));
                    if current { ui.colored_label(ACCENT, crate::i18n::t("Current Track")); }
                    else if !loadable { ui.colored_label(Color32::LIGHT_RED, crate::i18n::t("Failed to load")); }
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut revision = entry.selection.revision;
                crate::ui::theme::dropdown("unified-instrument-version").selected_text(format!("v{}", revision)).show_ui(ui, |ui| {
                    for version in versions {
                        if ui.selectable_value(&mut revision, version.selection.revision, format!("v{}", version.selection.revision)).clicked() {
                            app.resources.selected_instrument_versions.insert(entry.selection.database_id.clone(), revision);
                        }
                    }
                });
                if ui.button(crate::i18n::t("Load Instrument")).clicked() && loadable {
                    app.commit_lyric();
                    if let Err(error) = app.editor.load_instrument_product(entry) { app.error = Some(error); }
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if let Some(room) = &entry.room { ui.weak(crate::i18n::t(room)); }
            if ui.button(crate::i18n::t("Open Folder")).clicked() { if let Err(error) = crate::platform::open_in_file_manager(&entry.main) { app.error = Some(error); } }
            resource_details_button(ui, &mut app.resources.expanded, key.clone());
            if ui.button(crate::ui::product_removal::Kind::Instrument.menu_label()).clicked() { crate::ui::instruments::request_removal(app, ui.ctx(), entry); }
        });
        if app.resources.expanded.as_ref() == Some(&key) {
            ui.separator();
            ui.label(crate::i18n::t("Instrument Resources"));
            ui.weak(entry.main.display().to_string());
            if let Some(auxiliary) = &entry.auxiliary { ui.weak(auxiliary.display().to_string()); }
            if let Some([low, high]) = entry.pitch_range { ui.weak(format!("MIDI {low}–{high}")); }
            crate::ui::instruments::show_settings_version(app, ui, entry);
            if !loadable { error_label(ui, app.synthesis.library.settings.instruments.unavailable_reason()); }
        }
    });
}
