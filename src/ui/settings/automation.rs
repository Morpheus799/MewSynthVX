use super::{search, widgets};
use crate::{
    agent_bridge::{
        Bridge, Permission, Status,
        onboarding::{self, Format},
    },
    i18n::t,
    ui::settings::Preferences,
    ui::theme,
};
use eframe::egui::*;

#[derive(Clone, Default)]
struct CopyState {
    format: Format,
    expanded: bool,
    notice: Option<(Status, Permission, Format, bool)>,
}

pub(super) fn show(bridge: &mut Bridge, preferences: &mut Preferences, ui: &mut Ui) {
    widgets::section(ui, t("Automation"));
    search::group(
        ui,
        &[
            t("Enable Local Agent Bridge"),
            t("Project edit permission"),
            t("External agent configuration"),
            t("Read only"),
            t("Ask for approval"),
            t("Automatic"),
            t("Copy configuration"),
            t("Bridge JSON"),
            "Agent JSON",
            t("MCP configuration"),
            t("Allow agents to access audio clips"),
        ],
        |ui| {
            widgets::toggle(
                ui,
                t("Enable Local Agent Bridge"),
                &mut preferences.agent_bridge,
            );
            let enabled = preferences.agent_bridge;
            let permission = &mut preferences.agent_permission;
            let modes = [Permission::Auto, Permission::Ask, Permission::Read];
            let width = modes
                .iter()
                .map(|mode| widgets::button_width(ui, t(mode.label())))
                .sum::<f32>()
                + 2.0 * ui.spacing().item_spacing.x;
            widgets::row_sized(
                ui,
                t("Project edit permission"),
                None,
                width.max(200.),
                |ui| {
                    // Settings rows lay out their controls from right to left.
                    ui.add_enabled_ui(enabled, |ui| {
                        if ui.available_width() < width {
                            theme::dropdown("agent-permission")
                                .width(ui.available_width())
                                .truncate()
                                .selected_text(t(permission.label()))
                                .show_ui(ui, |ui| {
                                    for mode in modes.into_iter().rev() {
                                        ui.selectable_value(permission, mode, t(mode.label()));
                                    }
                                });
                        } else {
                            for mode in modes {
                                ui.selectable_value(permission, mode, t(mode.label()));
                            }
                        }
                    });
                    None
                },
            );
            let hint = if !enabled {
                "External agents cannot read or edit projects while the bridge is disabled."
            } else {
                match permission {
                    Permission::Read => {
                        "Agents can inspect the project. All edit requests are denied."
                    }
                    Permission::Ask => {
                        "Agents can read the project. Review each change before it is applied."
                    }
                    Permission::Auto => {
                        "Any connected local agent can apply undoable edits without asking. This does not grant playback, save or export access."
                    }
                }
            };
            widgets::description(ui, t(hint));

            let permission = *permission;
            ui.add_enabled_ui(enabled, |ui| {
                widgets::toggle(
                    ui,
                    t("Allow agents to access audio clips"),
                    &mut preferences.agent_audio,
                );
                widgets::description(
                    ui,
                    t("Any connected agent can read temporary WAV clips, including backing tracks in a mix, without further approval. Audio may be sent to an external model."),
                );

            });
            bridge.configure_with_audio(enabled, permission, preferences.agent_audio, ui.ctx());
            let status = bridge.status(enabled);
            ui.horizontal_wrapped(|ui| {
                let color = match status {
                    Status::Ready => theme::accent(ui),
                    Status::Failed | Status::Occupied => ui.visuals().warn_fg_color,
                    _ => theme::MUTED(),
                };
                ui.colored_label(color, t(status.label()));
                if enabled && bridge.failure().is_some() && ui.button(t("Retry")).clicked() {
                    bridge.retry();
                    ui.ctx().request_repaint();
                }
            });
            if let Some(error) = bridge.failure().filter(|_| status == Status::Failed) {
                ui.label(RichText::new(crate::i18n::message(error)).small());
            }
            ui.add_space(5.);
            copy_controls(ui, status, permission);
        },
    );
}

fn copy_controls(ui: &mut Ui, status: Status, permission: Permission) {
    let id = Id::new("external-agent-config");
    let mut state = ui.data(|d| d.get_temp::<CopyState>(id)).unwrap_or_default();
    let mut copy = false;
    widgets::row_sized(ui, t("External agent configuration"), None, 275., |ui| {
        let button = ui.button(t("Copy configuration"));
        copy = button.clicked();
        theme::dropdown("agent-config-format")
            .selected_text(t(state.format.label()))
            .width(ui.available_width().min(145.))
            .truncate()
            .show_ui(ui, |ui| {
                for format in [Format::Guide, Format::Mcp, Format::Json] {
                    ui.selectable_value(&mut state.format, format, t(format.label()));
                }
            });
        Some(button)
    });
    widgets::description(
        ui,
        t(match state.format {
            Format::Guide => {
                "Paste these instructions into your external assistant. No credentials are included."
            }
            Format::Mcp => {
                "Copy this JSON into an MCP client to launch the local server over stdio."
            }
            Format::Json => {
                "Discovery settings for a local bridge client. This is not an MCP launch configuration."
            }
        }),
    );
    if state
        .notice
        .is_some_and(|(s, p, f, _)| (s, p, f) != (status, permission, state.format))
    {
        state.notice = None;
    }
    ui.toggle_value(&mut state.expanded, t("Preview copied content"));
    if copy || state.expanded {
        match onboarding::configuration(state.format, status, permission) {
            Ok(text) => {
                if copy {
                    let ok = arboard::Clipboard::new()
                        .and_then(|mut c| c.set_text(text.clone()))
                        .is_ok();
                    #[cfg(target_os = "linux")]
                    if ok {
                        // Keep ownership after this temporary clipboard handle is dropped.
                        ui.ctx().copy_text(text.clone());
                    }
                    state.notice = Some((status, permission, state.format, ok));
                    state.expanded |= !ok;
                }
                if state.expanded {
                    ui.add(
                        TextEdit::multiline(&mut text.as_str())
                            .desired_width(f32::INFINITY)
                            .font(TextStyle::Monospace)
                            .desired_rows(5),
                    );
                }
            }
            Err(error) => {
                state.notice = None;
                ui.colored_label(ui.visuals().error_fg_color, crate::i18n::message(&error));
            }
        }
    }
    if let Some((_, _, _, ok)) = state.notice {
        ui.label(
            RichText::new(t(if ok {
                "Configuration copied."
            } else {
                "Clipboard unavailable. Select and copy the preview manually."
            }))
            .small(),
        );
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}
