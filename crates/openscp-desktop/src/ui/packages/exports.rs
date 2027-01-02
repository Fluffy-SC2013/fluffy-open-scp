//! Model exports share one source. A direct RW4 and a model reached from
//! an asset may live in different packages, even when their TGIs match.
use super::*;
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use package::LodModelRef;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Textures,
    White,
    Textured,
}
impl Action {
    fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Textures => l.t("导出六槽贴图", "Export six texture slots"),
            Self::White => l.t("导出白模", "Export white model"),
            Self::Textured => l.t("导出带贴图模型", "Export textured model"),
        }
    }
}
fn actions(textures: bool, textured_model: bool) -> &'static [Action] {
    if !textures {
        &[Action::White]
    } else if textured_model {
        &[Action::Textures, Action::White, Action::Textured]
    } else {
        &[Action::Textures, Action::White]
    }
}
fn same(a: &LodModelRef, b: &LodModelRef) -> bool {
    a.package_id == b.package_id && a.tgi == b.tgi
}
impl Browser {
    pub(super) fn model_export(&self) -> Option<LodModelRef> {
        let (package_id, tgi) = self.selected()?;
        if !self.workspace.preview_mode || self.deck.loading.is_some() {
            return None;
        }
        if let Some(model) = &self.deck.model {
            return model.export_target(&self.deck.prop.models, package_id);
        }
        if self.deck.meshes && tgi.type_id == rows::RW4 {
            return Some(LodModelRef { package_id, tgi });
        }
        if tgi.type_id == rows::PROP && self.workspace.unit && self.deck.prop.scene.is_some() {
            return self
                .deck
                .prop
                .models
                .first()
                .map(|(_, target)| target.clone());
        }
        None
    }
    pub(super) fn slots_ready(&self, target: &LodModelRef) -> bool {
        self.deck.prop.slots.iter().any(|known| same(known, target))
    }
}
impl Studio {
    pub(super) fn source_export_menu(&self, cx: &Context<Self>) -> Option<Div> {
        let b = &self.shell.browser;
        if b.deck.loading.is_some() || b.deck.busy {
            return None;
        }
        let formats = b.package_formats();
        if formats.is_empty() {
            return None;
        }
        let owner = cx.weak_entity();
        let origin = b.selected();
        let l = self.language;
        let choices = Button::new("resource-export-choices").map(crate::ui::pressable)
            .small()
            .label(l.t("导出", "Export"))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for &format in &formats {
                    let ext = format!("{format:?}").to_ascii_lowercase();
                    let label = if matches!(format, Format::Raw) {
                        l.t("原始数据", "Raw data").to_owned()
                    } else {
                        ext.to_uppercase()
                    };
                    let owner = owner.clone();
                    let origin = origin.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            if s.shell.browser.selected() == origin
                                && s.shell.browser.package_formats().iter().any(|f| {
                                    std::mem::discriminant(f) == std::mem::discriminant(&format)
                                })
                            {
                                s.export_file(format, &ext, cx);
                            }
                        });
                    }));
                }
                menu
            });
        Some(
            div()
                .flex_none()
                .debug_selector(|| "pkg-export".into())
                .child(choices),
        )
    }
    pub(super) fn probe_model_export(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some(target) = b.model_export() else {
            return;
        };
        if b.deck
            .model
            .as_ref()
            .is_some_and(|m| m.vehicle_slots.is_some())
            || b.slots_ready(&target)
            || b.deck.prop.probing.iter().any(|m| same(m, &target))
        {
            return;
        }
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        b.deck.prop.probing.push(target.clone());
        // Holding the session owns any cross-package handles used by this worker.
        let session = b.deck.prop.model_sources();
        let origin = b.selected();
        let probe = target.clone();
        let task = preview_job::spawn(cx, preview_job::READ, b.selected.as_ref(), move || {
            let _session = session;
            Ok(properties::slots::probe(&app, &probe))
        });
        cx.spawn(async move |this, cx| {
            // This optional capability check must not take down the viewer.
            let ready = task.await.unwrap_or(false);
            let _ = this.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                if b.selected() != origin || !b.deck.prop.probing.iter().any(|m| same(m, &target)) {
                    return;
                }
                b.deck.prop.probing.retain(|m| !same(m, &target));
                if ready && !b.slots_ready(&target) {
                    b.deck.prop.slots.push(target);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(in crate::ui::shell::packages) fn model_export_menu(
        &self,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let b = &self.shell.browser;
        let target = b.model_export()?;
        let options = match b.deck.model.as_ref().and_then(|m| m.vehicle_slots.as_ref()) {
            Some(slots) => actions(true, slots.single_material()),
            None => actions(b.slots_ready(&target), true),
        };
        let owner = cx.weak_entity();
        let l = self.language;
        let button = Button::new("model-export-choices").map(crate::ui::pressable)
            .small()
            .label(l.t("导出", "Export"))
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for &action in options {
                    let owner = owner.clone();
                    let target = target.clone();
                    menu = menu.item(PopupMenuItem::new(action.label(l)).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                if !s
                                    .shell
                                    .browser
                                    .model_export()
                                    .is_some_and(|m| same(&m, &target))
                                {
                                    return;
                                }
                                match action {
                                    Action::White => s.save_mesh_glb(target.clone(), None, cx),
                                    Action::Textures | Action::Textured => s.export_materials(
                                        target.clone(),
                                        action == Action::Textured,
                                        cx,
                                    ),
                                }
                            });
                        },
                    ));
                }
                menu
            });
        Some(
            div()
                .flex_none()
                .debug_selector(|| "model-export-menu".into())
                .child(button),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Action, Locale, LodModelRef, Tgi, actions, rows, same};
    #[test]
    fn preview_menu_uses_three_actions_only_for_textured_meshes() {
        assert_eq!(
            actions(true, true),
            &[Action::Textures, Action::White, Action::Textured]
        );
        assert_eq!(actions(false, true), &[Action::White]);
        assert_eq!(actions(true, false), &[Action::Textures, Action::White]);
        let a = LodModelRef {
            package_id: 12,
            tgi: Tgi {
                type_id: rows::RW4,
                group: 7,
                instance: 5,
            },
        };
        let mut b = a.clone();
        b.package_id += 1;
        assert!(!same(&a, &b));
        for action in actions(true, true) {
            assert_ne!(action.label(Locale(false)), action.label(Locale(true)));
        }
    }
}
