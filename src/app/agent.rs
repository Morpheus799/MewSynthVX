use super::{App, tabs};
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
        // Keep pending audio moving even during another project's approval.
        if let Some(id) = self.bridge.audio_target() {
            if id == active {
                self.bridge.poll_audio(&self.editor, &self.synthesis);
            } else if self.tabs.parked.contains_key(&id) {
                self.warm_tab(id, true);
                let doc = &self.tabs.parked[&id];
                self.bridge
                    .poll_audio(&doc.editor, doc.runtime.as_ref().unwrap());
            } else {
                self.bridge.project_closed(id);
            }
        }
        let inventory = || {
            // Don't let an unbound client attach to the temporary first tab.
            if self.desktop.restoring() {
                return Vec::new();
            }
            if self.host.is_plugin() {
                return vec![ProjectInfo::new(
                    &self.editor,
                    tabs::name(&self.editor, self.path.as_deref(), &self.tabs),
                )];
            }
            self.tabs
                .order
                .iter()
                .map(|&id| {
                    let (editor, path) = if id == active {
                        (
                            &self.editor,
                            self.path.as_deref().or(self.migration_source.as_deref()),
                        )
                    } else {
                        let doc = &self.tabs.parked[&id];
                        (
                            &doc.editor,
                            doc.path.as_deref().or(doc.migration_source.as_deref()),
                        )
                    };
                    ProjectInfo::new(editor, tabs::name(editor, path, &self.tabs))
                })
                .collect()
        };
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
        } else if self.tabs.parked.contains_key(&id) {
            self.warm_tab(id, true);
            let doc = self.tabs.parked.get_mut(&id).unwrap();
            self.bridge.poll_target(
                &mut doc.editor,
                doc.runtime.as_ref().unwrap(),
                self.pending.is_some() || self.allow_close,
            );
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
        } else if self.tabs.parked.contains_key(&id) {
            self.warm_tab(id, true);
            let doc = self.tabs.parked.get_mut(&id).unwrap();
            self.bridge.dialog(
                ctx,
                &mut doc.editor,
                doc.runtime.as_ref().unwrap(),
                self.pending.is_some() || self.allow_close,
            );
        } else {
            self.bridge.project_closed(id)
        }
    }
}
