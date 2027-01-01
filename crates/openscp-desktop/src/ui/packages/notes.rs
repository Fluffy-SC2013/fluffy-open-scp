//! Read-only annotations for the inspected resource. Authoring belongs to the notes workspace.
use super::*;
use crate::ui::shell::library::preview;
use service::effect_annotations::*;

#[derive(IntoElement)]
struct Markdown(ElementId, SharedString, Palette);

impl RenderOnce for Markdown {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        preview::body(self.2, self.0, self.1, w, cx)
    }
}

pub(super) struct Sheet {
    name: String,
    t: Tgi,
    notes: Vec<service::ResourceAnnotation>,
    effects: Vec<sc_store::EffectAnnotation>,
}
fn read(app: &Services, name: String, t: Tgi) -> Result<Sheet, CommandError> {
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
        Ok(Sheet {
            name,
            t,
            notes,
            effects,
        })
    })
}
impl Studio {
    pub(super) fn package_notes(&mut self, t: Tgi, cx: &mut Context<Self>) {
        let name = self.shell.browser.workspace.name(&t);
        self.read_service(
            cx,
            move |app| read(app, name, t),
            |s, sheet, _| s.shell.browser.notes = Some(sheet),
        )
    }
    pub(in crate::ui::shell) fn close_resource_notes(&mut self, cx: &mut Context<Self>) -> bool {
        if self.shell.page != Page::Packages || self.shell.browser.notes.take().is_none() {
            return false;
        }
        cx.notify();
        true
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
                    .child(
                        explorer::small_button(
                            "pkg-sheet-close",
                            IconName::Close,
                            l.t("关闭", "Close"),
                            p,
                            cx,
                            |s, _, cx| {
                                s.close_resource_notes(cx);
                            },
                        )
                        .debug_selector(|| "pkg-sheet-close".into()),
                    ),
            )
            .child(div().truncate().child(sheet.name.clone()))
            .child(muted(p, workspace::label(&sheet.t)).font_family("Consolas"));
        let mut list = scroll("pkg-note-list").gap_3();
        if sheet.notes.is_empty() && sheet.effects.is_empty() {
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
                    .child(heading(n.title.clone()).w_full().truncate())
                    .child(muted(p, n.topic.clone()))
                    .child(Markdown(
                        ("pkg-note-body", id as usize).into(),
                        n.content.clone().into(),
                        p,
                    )),
            );
        }
        if !sheet.effects.is_empty() {
            list = list.child(heading(l.t("效果语义批注", "Effect annotations")));
        }
        for n in &sheet.effects {
            list = list.child(
                stack()
                    .flex_none()
                    .gap_1()
                    .child(heading(n.tag.clone()).w_full().truncate())
                    .child(muted(
                        p,
                        format!("{:08X}:{:08X}:{:08X}", n.type_id, n.group_id, n.instance),
                    ))
                    .child(Markdown(
                        ("pkg-effect-body", n.id as usize).into(),
                        n.note.clone().into(),
                        p,
                    )),
            );
        }
        overlay.child(panel.child(list))
    }
}
