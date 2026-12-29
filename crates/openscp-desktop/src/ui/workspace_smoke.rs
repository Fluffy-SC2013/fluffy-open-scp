//! Exercises the native workspaces in the shell smoke's temporary store.
use super::*;
impl Studio {
    pub(in crate::ui::shell) fn smoke_workspace(
        &mut self,
        step: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        const FIRST: &str = "已保存.md";
        const SECOND: &str = "工程记录.md";
        let current = |s: &Studio, cx: &App| {
            val(
                &s.shell.desk.tabs.current().expect("active document").input,
                cx,
            )
        };
        match step {
            203 => self.go(Page::Docs, w, cx),
            204 => {
                assert_eq!(current(self, cx), "中文 · English");
                self.shell.name = field(w, cx, SECOND);
                self.create_entry(false, cx)
            }
            205 => {
                assert_eq!(current(self, cx), "");
                let input = self.shell.desk.tabs.current().unwrap().input.clone();
                input.update(cx, |v, cx| {
                    v.set_value("地形 terrain 🌲", w, cx);
                    v.focus(w, cx)
                });
                assert!(self.format_markdown("##", w, cx));
                assert_eq!(current(self, cx), "## 地形 terrain 🌲");
                assert!(self.shell.desk.documents_changed(cx));
                w.defer(cx, |w, cx| {
                    w.dispatch_keystroke(Keystroke::parse("ctrl-z").unwrap(), cx);
                })
            }
            206 => {
                assert_eq!(current(self, cx), "地形 terrain 🌲");
                self.activate_document(FIRST.into(), w, cx);
                assert_eq!(current(self, cx), "中文 · English");
                assert!(
                    self.shell.text_changed(cx),
                    "a background tab still has edits"
                );
                self.go(Page::Notes, w, cx)
            }
            207 => {
                assert!(!self.shell.desk.notes.is_empty());
                let note = self.shell.desk.notes[0].clone();
                self.open_note(note, cx)
            }
            208 => {
                let note = self.shell.buffer.as_ref().unwrap();
                assert!(matches!(note.original.file, File::Note(_)));
                note.topic.update(cx, |v, cx| v.set_value("渲染", w, cx));
                note.title
                    .update(cx, |v, cx| v.set_value("地形批注", w, cx));
                note.input
                    .update(cx, |v, cx| v.set_value("**Terrain** · GPUI", w, cx));
                self.save_text(cx)
            }
            209 => {
                assert!(
                    self.shell
                        .desk
                        .notes
                        .iter()
                        .any(|n| n.topic == "渲染" && n.content == "**Terrain** · GPUI")
                );
                assert!(self.shell.text_changed(cx));
                assert!(!self.shell.buffer.as_ref().unwrap().changed(cx));
                self.shell.buffer = None;
                self.shell
                    .desk
                    .annotations
                    .query
                    .as_ref()
                    .unwrap()
                    .update(cx, |v, cx| v.set_value("terrain", w, cx));
                self.shell.desk.annotations.expanded = self
                    .shell
                    .desk
                    .notes
                    .iter()
                    .find(|n| n.topic == "渲染")
                    .map(|n| n.id)
            }
            210 => {
                let item = sc_store::EffectAnnotationInput {
                    type_id: 17,
                    group_id: 2,
                    instance: 19,
                    tag: "Water".into(),
                    note: "Waterfalls".into(),
                    source_type_id: Some(9),
                    source_group_id: Some(11),
                    source_instance: Some(13),
                };
                self.service(
                    cx,
                    move |a| {
                        a.block_on(service::effect_annotations::effect_annotation_create(
                            &a.state, item,
                        ))
                    },
                    |s, _, cx| s.read_desk(cx),
                )
            }
            211 => {
                assert!(
                    self.shell
                        .desk
                        .annotations
                        .effects
                        .iter()
                        .any(|n| n.tag == "Water")
                );
                self.shell
                    .desk
                    .annotations
                    .query
                    .as_ref()
                    .unwrap()
                    .update(cx, |v, cx| v.set_value("water", w, cx));
                self.shell.desk.annotations.effect = true;
                self.shell.desk.annotations.expanded = self
                    .shell
                    .desk
                    .annotations
                    .effects
                    .iter()
                    .find(|n| n.tag == "Water")
                    .map(|n| n.id);
                self.change_language(cx)
            }
            212 => self.go(Page::Docs, w, cx),
            213 => {
                self.activate_document(SECOND.into(), w, cx);
                assert_eq!(current(self, cx), "地形 terrain 🌲");
                assert!(self.shell.text_changed(cx));
                self.save_text(cx)
            }
            214 => {
                assert!(!self.shell.text_changed(cx));
                self.close_document(SECOND.into(), w, cx);
                assert_eq!(current(self, cx), "中文 · English");
                self.close_document(FIRST.into(), w, cx);
                assert!(self.shell.desk.tabs.current().is_none());
                self.activate_document(SECOND.into(), w, cx)
            }
            215 => {
                assert_eq!(current(self, cx), "地形 terrain 🌲");
                assert!(!self.shell.text_changed(cx));
                self.change_language(cx);
            }
            _ => unreachable!(),
        }
    }
}
