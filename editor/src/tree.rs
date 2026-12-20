use std::collections::{HashMap, HashSet};

use narcoleptic_runtime::egui::{self, Align2, Color32, FontId, Sense, Stroke, Ui, pos2, vec2};

use crate::document::{Document, Id};

const INDENT: f32 = 14.0;
const DEEPEST: usize = 256;

#[derive(Default)]
pub struct Tree {
    closed: HashSet<Id>,
    filter: String,
    renaming: Option<(Id, String, bool)>,
    rows: Vec<Row>,
    revision: Option<u64>,
    shown: Option<Id>,
}

struct Row {
    id: Id,
    depth: usize,
    parent: bool,
    name: String,
}

struct Dragged(Id);

pub enum TreeAction {
    Select { id: Id, add: bool },
    Focus(Id),
    Adopt { ids: Vec<Id>, parent: Option<Id> },
    Duplicate,
    Delete,
}

impl Tree {
    pub fn reveal(&mut self, document: &Document, id: Id) {
        let mut next = document.parent(id);
        for _ in 0..DEEPEST {
            let Some(parent) = next else { break };
            self.closed.remove(&parent);
            next = document.parent(parent);
        }
        self.revision = None;
        self.shown = Some(id);
    }

    pub fn rename(&mut self, document: &Document, id: Id) {
        self.renaming = Some((id, document.name(id), true));
    }

    fn collect(&mut self, document: &Document) {
        if self.revision == Some(document.revision()) {
            return;
        }
        self.revision = Some(document.revision());
        self.rows.clear();
        let filter = self.filter.trim().to_lowercase();
        if !filter.is_empty() {
            for &id in document.scene().keys() {
                let name = document.name(id);
                if name.to_lowercase().contains(&filter) {
                    self.rows.push(Row {
                        id,
                        depth: 0,
                        parent: false,
                        name,
                    });
                }
            }
            return;
        }
        let families = document.families();
        let mut seen = HashSet::new();
        let roots = families.get(&None).cloned().unwrap_or_default();
        for root in roots.into_iter().chain(document.scene().keys().copied()) {
            self.collect_family(document, &families, root, &mut seen);
        }
    }

    fn collect_family(
        &mut self,
        document: &Document,
        families: &HashMap<Option<Id>, Vec<Id>>,
        root: Id,
        seen: &mut HashSet<Id>,
    ) {
        let mut pending = vec![(root, 0, true)];
        while let Some((id, depth, visible)) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let children = families.get(&Some(id));
            if visible {
                self.rows.push(Row {
                    id,
                    depth,
                    parent: children.is_some(),
                    name: document.name(id),
                });
            }
            let visible = visible && !self.closed.contains(&id);
            let children = children.into_iter().flatten().rev();
            pending.extend(children.map(|&child| (child, depth + 1, visible)));
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        document: &mut Document,
        selected: &[Id],
    ) -> Option<TreeAction> {
        let mut action = None;
        let search = egui::TextEdit::singleline(&mut self.filter)
            .hint_text("Search")
            .desired_width(f32::INFINITY);
        if ui.add(search).changed() {
            self.revision = None;
        }
        self.collect(document);
        let rows = std::mem::take(&mut self.rows);
        let height = ui.spacing().interact_size.y;
        let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
        if let Some(id) = self.shown.take()
            && let Some(row) = rows.iter().position(|row| row.id == id)
        {
            let top = row as f32 * (height + ui.spacing().item_spacing.y);
            let state = egui::scroll_area::State::load(ui.ctx(), ui.make_persistent_id("rows"));
            let offset = state.map_or(0.0, |state| state.clamped_offset().y);
            let space = ui.available_height() - height;
            if top < offset || top > offset + space {
                scroll = scroll.vertical_scroll_offset((top - space * 0.5).max(0.0));
            }
        }
        scroll
            .id_salt("rows")
            .show_rows(ui, height, rows.len(), |ui, visible| {
                for row in &rows[visible] {
                    let found = self.row(ui, document, row, selected, height);
                    action = found.or(action.take());
                }
                let rest = ui.available_rect_before_wrap();
                if rest.height() > 0.0 {
                    let rest = ui.allocate_rect(rest, Sense::hover());
                    if let Some(dragged) = rest.dnd_release_payload::<Dragged>() {
                        let ids = together(dragged.0, selected);
                        action = Some(TreeAction::Adopt { ids, parent: None });
                    }
                }
            });
        self.rows = rows;
        action
    }

    fn row(
        &mut self,
        ui: &mut Ui,
        document: &mut Document,
        row: &Row,
        selected: &[Id],
        height: f32,
    ) -> Option<TreeAction> {
        let id = row.id;
        let indent = row.depth as f32 * INDENT;
        if let Some((renamed, name, fresh)) = &mut self.renaming
            && *renamed == id
        {
            let mut done = false;
            ui.horizontal(|ui| {
                ui.add_space(indent + INDENT);
                let edit = egui::TextEdit::singleline(name).desired_width(f32::INFINITY);
                let response = ui.add(edit);
                if std::mem::take(fresh) {
                    response.request_focus();
                } else if response.lost_focus() {
                    done = true;
                }
            });
            if done {
                let cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
                if let Some((id, name, _)) = self.renaming.take()
                    && !cancelled
                    && document.name(id) != name
                {
                    document.change("Rename", None, |edit| {
                        edit.set(id, "Name", narcoleptic_ecs::Value::String(name));
                    });
                }
            }
            return None;
        }
        let mut action = None;
        let size = vec2(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let visuals = ui.visuals();
        let is_selected = selected.contains(&id);
        let dropping = response.dnd_hover_payload::<Dragged>().is_some();
        let fill = if is_selected {
            visuals.selection.bg_fill
        } else if response.hovered() {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        let text = if is_selected {
            visuals.selection.stroke.color
        } else {
            visuals.text_color()
        };
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        painter.rect_filled(rect, 3.0, fill);
        if dropping {
            let stroke = Stroke::new(1.5, visuals.selection.stroke.color);
            painter.rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
        }
        let left = rect.left() + indent + 4.0;
        let arrow = egui::Rect::from_min_size(pos2(left, rect.top()), vec2(INDENT, height));
        if row.parent {
            let symbol = if self.closed.contains(&id) {
                "⏵"
            } else {
                "⏷"
            };
            let font = FontId::proportional(11.0);
            painter.text(arrow.center(), Align2::CENTER_CENTER, symbol, font, text);
        }
        painter.text(
            pos2(left + INDENT + 2.0, rect.center().y),
            Align2::LEFT_CENTER,
            &row.name,
            egui::TextStyle::Body.resolve(ui.style()),
            text,
        );
        let at = response.interact_pointer_pos();
        let on_arrow = row.parent && at.is_some_and(|at| arrow.contains(at));
        if response.clicked() && on_arrow {
            if !self.closed.remove(&id) {
                self.closed.insert(id);
            }
            self.revision = None;
        } else if response.double_clicked() {
            action = Some(TreeAction::Focus(id));
        } else if response.clicked() {
            let add = ui.input(|input| input.modifiers.command || input.modifiers.shift);
            action = Some(TreeAction::Select { id, add });
        }
        if response.secondary_clicked() && !is_selected {
            action = Some(TreeAction::Select { id, add: false });
        }
        response.dnd_set_drag_payload(Dragged(id));
        if let Some(dragged) = response.dnd_release_payload::<Dragged>()
            && dragged.0 != id
        {
            action = Some(TreeAction::Adopt {
                ids: together(dragged.0, selected),
                parent: Some(id),
            });
        }
        response.context_menu(|ui| {
            if ui.button("Rename").clicked() {
                self.renaming = Some((id, document.name(id), true));
                ui.close();
            }
            if ui.button("Show").clicked() {
                action = Some(TreeAction::Focus(id));
                ui.close();
            }
            if ui.button("Duplicate").clicked() {
                action = Some(TreeAction::Duplicate);
                ui.close();
            }
            if document.parent(id).is_some() && ui.button("Remove from parent").clicked() {
                let ids = vec![id];
                action = Some(TreeAction::Adopt { ids, parent: None });
                ui.close();
            }
            if ui.button("Delete").clicked() {
                action = Some(TreeAction::Delete);
                ui.close();
            }
        });
        action
    }
}

fn together(dragged: Id, selected: &[Id]) -> Vec<Id> {
    if selected.contains(&dragged) {
        selected.to_vec()
    } else {
        vec![dragged]
    }
}
