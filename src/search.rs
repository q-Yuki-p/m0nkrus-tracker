use crate::model::AppVendor;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilterTab {
    All,
    Adobe,
    Autodesk,
}

impl FilterTab {
    pub fn matches(self, query: &str, vendor: AppVendor, name: &str, version: &str, newest: Option<&str>) -> bool {
        let selected = match self {
            Self::All => true,
            Self::Adobe => vendor == AppVendor::Adobe,
            Self::Autodesk => vendor == AppVendor::Autodesk,
        };
        if !selected || query.trim().is_empty() {
            return selected;
        }
        let fields = format!("{name} {version} {}", newest.unwrap_or_default()).to_lowercase();
        query.split_whitespace().all(|word| fields.contains(&word.to_lowercase()))
    }
}

pub fn field(ui: &mut egui::Ui, text: &mut String, shortcuts: bool) -> bool {
    let id = ui.make_persistent_id("app_search");
    let mut changed = false;
    if shortcuts {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F)) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        if !text.is_empty() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            text.clear();
            changed = true;
        }
    }
    let width = (ui.available_width() - 40.0).clamp(120.0, 320.0);
    let response = ui.add(egui::TextEdit::singleline(text)
        .id(id)
        .hint_text("Search apps or versions…  Ctrl+F")
        .desired_width(width));
    if !text.is_empty() && ui.button("×").on_hover_text("Clear search (Esc)").clicked() {
        text.clear();
        response.request_focus();
        changed = true;
    }
    changed || response.changed()
}

pub fn magnet_label(ui: &mut egui::Ui, width: f32, magnet: &str) -> egui::Response {
    ui.add_sized([width, 34.0], egui::Label::new(magnet).truncate().show_tooltip_when_elided(false))
        .on_hover_text(magnet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers};

    #[test]
    fn filters_by_vendor_name_and_both_versions() {
        use AppVendor::*;
        let check = |tab: FilterTab, text: &str| {
            tab.matches(text, Adobe, "Adobe Photoshop", "27.1", Some("28.0"))
        };
        assert!(check(FilterTab::All, "  "));
        assert!(check(FilterTab::Adobe, "PHoto 28.0"));
        assert!(check(FilterTab::All, "27.1"));
        assert!(!check(FilterTab::Autodesk, "Photo"));
        assert!(!check(FilterTab::All, "Revit"));
        assert!(FilterTab::Autodesk.matches("2027 revit", Autodesk, "Revit", "2027", None));
    }

    #[test]
    fn keyboard_search() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let key = |key, modifiers| Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers,
        };
        let mut frame = |events, enabled| {
            let input = egui::RawInput { events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| { field(ui, &mut text, enabled); });
            text.clone()
        };
        frame(vec![], true);
        frame(vec![key(Key::F, Modifiers::CTRL)], true);
        assert_eq!(frame(vec![Event::Text("Revit".into())], true), "Revit");
        assert_eq!(frame(vec![key(Key::Escape, Modifiers::NONE)], false), "Revit");
        assert_eq!(frame(vec![key(Key::Escape, Modifiers::NONE)], true), "");
    }

    #[test]
    fn clear_button_removes_query() {
        let ctx = egui::Context::default();
        let mut text = String::from("Revit");
        let mut pos = egui::Pos2::ZERO;
        for step in 0..4 {
            let mut input = egui::RawInput::default();
            if step > 0 {
                input.events.push(Event::PointerMoved(pos));
            }
            if step >= 2 {
                input.events.push(Event::PointerButton {
                    pos, button: egui::PointerButton::Primary,
                    pressed: step == 2, modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run_ui(input, |ui| {
                ui.horizontal(|ui| {
                    field(ui, &mut text, true);
                    pos = ui.min_rect().right_center() - egui::vec2(7.0, 0.0);
                });
            });
        }
        assert!(text.is_empty());
    }

    #[test]
    fn one_tooltip_for_truncated_and_full_links() {
        for width in [85.0, 800.0] {
            let ctx = egui::Context::default();
            let link = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789";
            let mut pos = egui::Pos2::ZERO;
            let mut count = 0;
            for step in 0..8 {
                let input = egui::RawInput {
                    time: Some(step as f64 * 0.25),
                    events: if step == 1 { vec![Event::PointerMoved(pos)] } else { vec![] },
                    ..Default::default()
                };
                let out = ctx.run_ui(input, |ui| {
                    pos = magnet_label(ui, width, link).rect.center();
                });
                count = out.shapes.iter().filter(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text() == link)).count();
            }
            assert_eq!(count, 2, "label and one tooltip at width {width}");
        }
    }
}
