use super::{App, FileAction, ui::theme::*};
use eframe::egui::*;

fn button(ui: &Ui, rect: Rect, id: &str, label: &str, hint: &str) -> bool {
    let resp = ui
        .interact(rect, Id::new(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint);
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink(2.), 4, BUTTON_HOVER());
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(17.),
        if resp.hovered() { TEXT() } else { MUTED() },
    );
    resp.clicked()
}
impl App {
    pub(super) fn project_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, 0, BACKGROUND());
        painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1., EDGE()));
        let active = self.editor.project_id;
        let n = self.tabs.order.len();
        let tab_width = ((rect.width() - 42.) / n.max(1) as f32).clamp(136., 204.);
        let total = n as f32 * tab_width;
        let overflow = total > rect.width() - 42.;
        let left = rect.left() + 5.;
        let right = if overflow {
            rect.right() - 89.
        } else {
            rect.right() - 37.
        };
        let area = Rect::from_min_max(pos2(left, rect.top()), pos2(right, rect.bottom()));
        let mut new = false;
        let mut activate = None;
        let mut close = None;
        let mut reorder = None;
        let control = |x| Rect::from_min_size(pos2(x, rect.top()), vec2(26., rect.height()));
        if overflow {
            if button(
                ui,
                control(right),
                "previous-tabs",
                "‹",
                crate::i18n::t("Scroll left"),
            ) {
                self.tabs.scroll -= tab_width
            }
            if button(
                ui,
                control(right + 26.),
                "next-tabs",
                "›",
                crate::i18n::t("Scroll right"),
            ) {
                self.tabs.scroll += tab_width
            }
            if ui.rect_contains_pointer(area) {
                let d = ui.input(|i| i.smooth_scroll_delta);
                self.tabs.scroll -= d.x + d.y;
            }
        }
        if self.tabs.reveal
            && let Some(i) = self.tabs.order.iter().position(|id| *id == active)
        {
            let x = i as f32 * tab_width;
            self.tabs.scroll = self.tabs.scroll.min(x).max(x + tab_width - area.width());
            self.tabs.reveal = false;
        }
        self.tabs.scroll = self.tabs.scroll.clamp(0., (total - area.width()).max(0.));
        let plus = if overflow {
            right + 54.
        } else {
            left + total + 3.
        };
        new |= button(
            ui,
            control(plus),
            "add-project",
            "+",
            &format!("{}  Ctrl+N", crate::i18n::t("New")),
        );
        if !overflow && plus + 28. < right {
            let empty = Rect::from_min_max(pos2(plus + 28., rect.top()), rect.max);
            new |= ui
                .interact(empty, Id::new("empty-tab-strip"), Sense::click())
                .double_clicked();
        }
        let painter = painter.with_clip_rect(area.intersect(ui.clip_rect()));
        let origin = left - self.tabs.scroll;
        for (index, &id) in self.tabs.order.iter().enumerate() {
            let current = id == active;
            let editor = if current {
                &self.editor
            } else {
                &self.tabs.parked[&id].editor
            };
            let mut label = self.tab_name(id);
            let path = if current {
                self.path.as_ref().or(self.migration_source.as_ref())
            } else {
                let d = &self.tabs.parked[&id];
                d.path.as_ref().or(d.migration_source.as_ref())
            };
            let tab = Rect::from_min_size(
                pos2(origin + index as f32 * tab_width, rect.top() + 2.),
                vec2(tab_width - 2., rect.height() - 2.),
            );
            if !tab.intersects(area) {
                continue;
            }
            let key = Id::new(("project-tab", id));
            let cross = Rect::from_center_size(tab.right_center() - vec2(14., 0.), vec2(21., 21.));
            let body = Rect::from_min_max(tab.min, pos2(cross.left(), tab.bottom()));
            let reply = ui
                .interact(body.intersect(area), key, Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(
                    path.map(|p| p.display().to_string())
                        .unwrap_or_else(|| label.clone()),
                );
            let exit = ui
                .interact(cross.intersect(area), key.with("close"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(crate::i18n::t("Close Project"));
            if reply.clicked() {
                activate = Some(id)
            }
            if reply.middle_clicked() || exit.clicked() || exit.middle_clicked() {
                close = Some(id)
            }
            if reply.drag_started() {
                self.tabs.dragging = Some(id)
            }
            let hovering = reply.hovered() || exit.hovered();
            let accent = track_accent(editor.current_track().is_instrument());
            if current || hovering {
                painter.rect_filled(
                    tab,
                    CornerRadius {
                        nw: 5,
                        ne: 5,
                        ..Default::default()
                    },
                    if current { PANEL() } else { BUTTON_HOVER() },
                );
            }
            if current {
                painter.hline(tab.x_range(), tab.bottom() - 1., Stroke::new(2., accent));
            }
            let mut x = tab.left() + 11.;
            if let Some(marker) = self.bridge.activity(editor) {
                let color = crate::ui::agent_activity::color(&marker);
                painter.text(
                    pos2(x, tab.center().y),
                    Align2::LEFT_CENTER,
                    "AI",
                    FontId::proportional(11.),
                    color,
                );
                x += 21.;
            }
            if editor.dirty() {
                painter.circle_filled(
                    pos2(x + 3., tab.center().y),
                    3.,
                    if current { accent } else { TEXT() },
                );
                x += 12.;
            }
            let font = FontId::proportional(12.5);
            let width = body.right() - x - 3.;
            let color = if current || hovering { TEXT() } else { MUTED() };
            if label.chars().count() > 64 {
                label = label.chars().take(64).collect()
            }
            let mut galley = painter.layout_no_wrap(label.clone(), font.clone(), color);
            while galley.size().x > width && label.pop().is_some() {
                galley = painter.layout_no_wrap(format!("{label}…"), font.clone(), color);
            }
            painter.galley(
                pos2(x, tab.center().y - galley.size().y / 2.),
                galley,
                color,
            );
            if exit.hovered() {
                painter.rect_filled(cross, 4, BUTTON_ACTIVE());
            }
            if current || hovering {
                let c = cross.center();
                let pen = Stroke::new(1.2, if exit.hovered() { TEXT() } else { MUTED() });
                for sign in [-1., 1.] {
                    let d = vec2(3.5, sign * 3.5);
                    painter.line_segment([c - d, c + d], pen);
                }
            }
            if self.tabs.dragging.is_some()
                && ui.input(|i| {
                    i.pointer
                        .hover_pos()
                        .is_some_and(|p| tab.contains(p) && area.contains(p))
                })
            {
                painter.rect_stroke(
                    tab.shrink(1.),
                    4,
                    Stroke::new(1., accent),
                    StrokeKind::Inside,
                );
                if ui.input(|i| i.pointer.primary_released()) {
                    reorder = Some(index)
                }
            }
        }
        if let (Some(id), Some(to)) = (self.tabs.dragging, reorder)
            && let Some(from) = self.tabs.order.iter().position(|key| *key == id)
        {
            self.tabs.order.remove(from);
            self.tabs.order.insert(to, id);
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.tabs.dragging = None
        }
        if let Some(id) = close {
            self.close_tab(id, &ctx)
        } else if let Some(id) = activate {
            self.activate_tab(id)
        } else if new {
            self.request_file(FileAction::New, &ctx)
        }
    }
}
