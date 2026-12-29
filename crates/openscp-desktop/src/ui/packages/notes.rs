//! Resource-scoped annotation sheet, independent of the notes workspace draft.
use super::*;
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    text::TextView,
};
use service::effect_annotations::*;

#[derive(IntoElement)]
struct Markdown(ElementId, SharedString, bool);

impl RenderOnce for Markdown {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        TextView::markdown(self.0, self.1, w, cx)
            .selectable(true)
            .scrollable(self.2)
    }
}

struct Draft {
    id: i64,
    topic: Entity<InputState>,
    title: Entity<InputState>,
    body: Entity<InputState>,
    preview: bool,
}
pub(super) struct Sheet {
    path: String,
    name: String,
    t: Tgi,
    notes: Vec<service::ResourceAnnotation>,
    effects: Vec<sc_store::EffectAnnotation>,
    topics: Vec<String>,
    draft: Option<Draft>,
}
fn read(app: &Services, path: String, name: String, t: Tgi) -> Result<Sheet, CommandError> {
    app.block_on(async {
        let type_id = t.type_id;
        let group_id = t.group;
        let instance = t.instance;
        let notes = annotations_for_tgi(
            &app.state,
            AnnotationTgiRequest {
                type_id,
                group_id,
                instance,
            },
        )
        .await?;
        let effects = effect_annotations_for_source(
            &app.state,
            EffectAnnotationTgiRequest {
                type_id,
                group_id,
                instance,
            },
        )
        .await?;
        let topics = annotation_topic_stats(&app.state)
            .await?
            .into_iter()
            .map(|s| s.topic)
            .collect();
        Ok(Sheet {
            path,
            name,
            t,
            notes,
            effects,
            topics,
            draft: None,
        })
    })
}
impl Studio {
    pub(super) fn package_notes(&mut self, path: String, t: Tgi, cx: &mut Context<Self>) {
        let name = self.shell.browser.workspace.name(&t);
        self.service(
            cx,
            move |a| read(a, path, name, t),
            |s, sheet, _| s.shell.browser.notes = Some(sheet),
        );
    }
    fn package_note_form(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = &mut self.shell.browser.notes else {
            return;
        };
        let existing = sheet.notes.iter().find(|n| n.id == id);
        let topic = existing
            .or(sheet.notes.first())
            .map(|n| n.topic.clone())
            .unwrap_or_default();
        let title = existing.map(|n| n.title.clone()).unwrap_or_default();
        let body = existing.map(|n| n.content.clone()).unwrap_or_default();
        sheet.draft = Some(Draft {
            id,
            topic: field(w, cx, topic),
            title: field(w, cx, title),
            body: cx.new(|cx| InputState::new(w, cx).multi_line(true).default_value(body)),
            preview: false,
        });
        cx.notify()
    }
    fn change_package_notes(
        &mut self,
        cx: &mut Context<Self>,
        op: impl FnOnce(&Services) -> Result<(), CommandError> + Send + 'static,
    ) {
        let Some(sheet) = &self.shell.browser.notes else {
            return;
        };
        let (path, name, t) = (sheet.path.clone(), sheet.name.clone(), sheet.t.clone());
        self.service(
            cx,
            move |app| {
                op(app)?;
                read(app, path, name, t)
            },
            |s, sheet, _| {
                let b = &mut s.shell.browser;
                let tag = workspace::id(&sheet.t);
                if sheet.notes.is_empty() {
                    b.workspace.counts.remove(&tag);
                } else {
                    b.workspace.counts.insert(tag, sheet.notes.len());
                }
                b.notes = Some(sheet);
            },
        )
    }
    fn save_package_note(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = &self.shell.browser.notes else {
            return;
        };
        let Some(form) = &sheet.draft else {
            return;
        };
        let title = val(&form.title, cx);
        let topic = val(&form.topic, cx);
        let content = val(&form.body, cx);
        if title.trim().is_empty() || topic.trim().is_empty() {
            self.failed = Some(
                self.language
                    .t("请填写分类和标题。", "Topic and title are required.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let id = form.id;
        let package_path = sheet.path.clone();
        let t = sheet.t.clone();
        self.change_package_notes(cx, move |a| {
            if id > 0 {
                a.block_on(annotation_update(
                    &a.state,
                    AnnotationUpdateRequest {
                        id,
                        topic,
                        title,
                        content,
                    },
                ))?;
            } else {
                a.block_on(annotation_create(
                    &a.state,
                    service::ResourceAnnotationInput {
                        package_path,
                        type_id: t.type_id,
                        group_id: t.group,
                        instance: t.instance,
                        topic,
                        title,
                        content,
                    },
                ))?;
            }
            Ok(())
        })
    }
    pub(super) fn package_note_sheet(
        &self,
        p: Palette,
        _w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let Some(sheet) = &self.shell.browser.notes else {
            return div();
        };
        let l = self.language;
        let overlay = div()
            .absolute()
            .inset_0()
            .flex()
            .justify_end()
            .bg(rgba(0x00000059))
            .occlude();
        let panel = stack()
            .h_full()
            .w(px(480.))
            .max_w_full()
            .p_4()
            .gap_2()
            .bg(rgb(p.surface))
            .border_l_1()
            .border_color(rgb(p.line))
            .child(
                row()
                    .child(heading(l.t("资源批注", "Resource notes")).flex_1())
                    .when(sheet.draft.is_none(), |d| {
                        d.child(ctl(
                            "pkg-note-add",
                            l.t("新建批注", "New note"),
                            true,
                            cx,
                            |s, w, cx| s.package_note_form(0, w, cx),
                        ))
                        .child(explorer::small_button(
                            "pkg-sheet-close",
                            IconName::Close,
                            l.t("关闭", "Close"),
                            p,
                            cx,
                            |s, _, cx| {
                                if !s.shell.working {
                                    s.shell.browser.notes = None;
                                    cx.notify()
                                }
                            },
                        ))
                    }),
            )
            .child(div().truncate().child(sheet.name.clone()))
            .child(muted(p, workspace::label(&sheet.t)).font_family("Consolas"));
        if let Some(form) = &sheet.draft {
            let topics = sheet.topics.clone();
            let topic = form.topic.clone();
            let menu = Button::new("pkg-note-topics")
                .label(l.t("已有分类", "Topics"))
                .small()
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    for name in &topics {
                        let topic = topic.clone();
                        let name = name.clone();
                        menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                            move |_, w, cx| {
                                topic.update(cx, |input, cx| input.set_value(name.clone(), w, cx));
                            },
                        ));
                    }
                    menu
                });
            return overlay.child(
                panel
                    .child(muted(p, l.t("分类", "Topic")))
                    .child(
                        row()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&form.topic).small()),
                            )
                            .when(!sheet.topics.is_empty(), |d| d.child(menu)),
                    )
                    .child(muted(p, l.t("标题", "Title")))
                    .child(Input::new(&form.title).small())
                    .child(
                        row()
                            .justify_between()
                            .child(muted(p, "Markdown"))
                            .child(ctl(
                                "pkg-note-preview",
                                if form.preview {
                                    l.t("编辑", "Edit")
                                } else {
                                    l.t("预览", "Preview")
                                },
                                false,
                                cx,
                                |s, _, cx| {
                                    if let Some(form) = s
                                        .shell
                                        .browser
                                        .notes
                                        .as_mut()
                                        .and_then(|n| n.draft.as_mut())
                                    {
                                        form.preview = !form.preview;
                                        cx.notify()
                                    }
                                },
                            )),
                    )
                    .child(stack().flex_1().child(if form.preview {
                        Markdown("pkg-note-md".into(), form.body.read(cx).value(), true)
                            .into_any_element()
                    } else {
                        Input::new(&form.body).h_full().into_any_element()
                    }))
                    .child(
                        row()
                            .justify_end()
                            .child(ctl(
                                "pkg-note-cancel",
                                l.t("取消", "Cancel"),
                                false,
                                cx,
                                |s, _, cx| {
                                    if let Some(sheet) = &mut s.shell.browser.notes {
                                        sheet.draft = None;
                                        cx.notify()
                                    }
                                },
                            ))
                            .child(ctl(
                                "pkg-note-save",
                                l.t("保存", "Save"),
                                true,
                                cx,
                                |s, _, cx| s.save_package_note(cx),
                            )),
                    ),
            );
        }
        let mut list = scroll("pkg-note-list").gap_3();
        if sheet.notes.is_empty() {
            list = list.child(muted(
                p,
                l.t("当前资源还没有批注。", "No notes for this resource."),
            ));
        }
        for n in &sheet.notes {
            let id = n.id;
            list = list.child(
                stack()
                    .gap_1()
                    .flex_none()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        row()
                            .child(heading(n.title.clone()).flex_1().truncate())
                            .child(ctl(
                                ("pkg-note-edit", id as usize),
                                l.t("编辑", "Edit"),
                                false,
                                cx,
                                move |s, w, cx| s.package_note_form(id, w, cx),
                            ))
                            .child(explorer::small_button(
                                ("pkg-note-delete", id as usize),
                                IconName::Delete,
                                l.t("删除", "Delete"),
                                p,
                                cx,
                                move |s, _, cx| {
                                    s.change_package_notes(cx, move |app| {
                                        app.block_on(annotation_delete(&app.state, id))
                                    })
                                },
                            )),
                    )
                    .child(muted(p, n.topic.clone()))
                    .child(Markdown(
                        ("pkg-note-body", id as usize).into(),
                        n.content.clone().into(),
                        false,
                    )),
            );
        }
        if !sheet.effects.is_empty() {
            list = list.child(heading(l.t("效果语义批注", "Effect annotations")));
        }
        for n in &sheet.effects {
            let id = n.id;
            list = list.child(
                stack()
                    .flex_none()
                    .gap_1()
                    .child(
                        row()
                            .child(heading(n.tag.clone()).flex_1().truncate())
                            .child(explorer::small_button(
                                ("pkg-effect-delete", id as usize),
                                IconName::Delete,
                                l.t("删除", "Delete"),
                                p,
                                cx,
                                move |s, _, cx| {
                                    s.change_package_notes(cx, move |app| {
                                        app.block_on(effect_annotation_delete(&app.state, id))
                                    })
                                },
                            )),
                    )
                    .child(muted(
                        p,
                        format!("{:08X}:{:08X}:{:08X}", n.type_id, n.group_id, n.instance),
                    ))
                    .child(muted(p, n.note.clone())),
            );
        }
        overlay.child(panel.child(list))
    }
}
