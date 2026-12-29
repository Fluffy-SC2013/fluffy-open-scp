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

#[cfg(windows)]
impl Studio {
    pub(in crate::ui::shell) fn document_window(
        &mut self,
        root: &std::path::Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = "README.md";
        let second = "文档与功能测试.md";
        std::fs::write(root.join(first),"# 项目简介\n\nMarkdown **preview**\n\n```js\nconst val = 18\nconsole.log('hellow world', val)\n```\n\n```\nSchema / Theme JSON\n  → Runtime\n```").unwrap();
        std::fs::write(root.join(second), "Hello world").unwrap();
        self.go(Page::Docs, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            macro_rules! wait {
                ($ms:expr) => {
                    cx.background_executor()
                        .timer(Duration::from_millis($ms))
                        .await
                };
            }
            let hold = std::env::var("OPENSCP_DOCUMENT_SMOKE")
                .ok()
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or(0);
            for path in [first, second, first] {
                for _ in 0..240 {
                    wait!(35);
                    if this.update(cx, |s, _| !s.shell.working).unwrap() {
                        break;
                    }
                }
                this.update_in(cx, |s, w, cx| s.activate_document(path.into(), w, cx))
                    .unwrap();
                for _ in 0..240 {
                    wait!(35);
                    if this
                        .update(cx, |s, _| {
                            s.shell
                                .desk
                                .tabs
                                .current()
                                .is_some_and(|v| v.original.path == path)
                        })
                        .unwrap()
                    {
                        break;
                    }
                }
                this.update(cx, |s, _| {
                    assert_eq!(s.shell.desk.tabs.current().unwrap().original.path, path)
                })
                .unwrap();
            }
            this.update_in(cx, |s, w, cx| {
                let input = s.shell.desk.tabs.current().unwrap().input.clone();
                let old = input.read(cx).value().to_string();
                input.update(cx, |v, cx| v.set_value(format!("{old}\n"), w, cx));
                assert!(s.shell.desk.documents_changed(cx));
            })
            .unwrap();
            wait!(400);
            eprintln!("Document editor ready");
            wait!(hold);
            cx.update(|w, cx| {
                super::super::window_smoke::click(w, cx, -107., 84.);
            })
            .unwrap();
            wait!(500);
            this.update(cx, |s, _| assert!(s.shell.desk.tabs.previewing()))
                .unwrap();
            eprintln!("Document preview ready");
            wait!(hold);
            this.update_in(cx, |s, w, cx| s.close_document(second.into(), w, cx))
                .unwrap();
            this.update(cx, |s, _| {
                assert_eq!(s.shell.desk.tabs.current().unwrap().original.path, first)
            })
            .unwrap();
            cx.update(|w, _| w.remove_window()).unwrap();
            eprintln!("GPUI document window passed");
        })
        .detach();
    }
}
