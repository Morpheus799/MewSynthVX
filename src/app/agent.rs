use super::App;
use crate::agent_bridge::ProjectInfo;
use eframe::egui::Context;

impl App {
    pub(super) fn poll_agent_bridge(&mut self, ctx: &Context) {
        self.bridge.configure_with_audio(
            self.preferences.agent_bridge,
            self.preferences.agent_permission,
            self.preferences.agent_audio,
            ctx,
        );
        if !self.preferences.agent_bridge {
            return;
        }
        let active = self.editor.project_id;
        let inventory = || vec![ProjectInfo::new(&self.editor,
            self.path.as_deref().and_then(|p|p.file_name()).map(|s|s.to_string_lossy().into_owned())
                .unwrap_or_else(|| crate::i18n::t("Current project").into()))];
        let Some(id) = self.bridge.route(active, inventory) else {
            return;
        };
        if self.bridge.awaiting_approval() {
            return;
        }
        if id == active {
            let busy = self.agent_busy(ctx);
            self.bridge
                .poll_target(&mut self.editor, &self.synthesis, busy);
        } else {
            self.bridge.project_closed(id);
        }
    }

    pub(super) fn agent_approval(&mut self, ctx: &Context) {
        if !self.bridge.awaiting_approval() {
            return;
        }
        let Some(id) = self.bridge.target_project() else {
            return;
        };
        if id == self.editor.project_id {
            let busy = self.agent_busy(ctx);
            self.bridge
                .dialog(ctx, &mut self.editor, &self.synthesis, busy);
        } else {
            self.bridge.project_closed(id)
        }
    }
}
