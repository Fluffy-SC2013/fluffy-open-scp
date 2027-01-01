//! ModAssetWorkbench.onOpenPackage / parseTgiText / submitTgi.
//! Use the package viewer's native read-only asset session for the inspected
//! property. Keep an existing authored draft intact while viewing references.
use super::*;

const LOT: u32 = 0x00b1b104;
pub(super) struct Sheet {
    file: Option<PathBuf>,
    input: Entity<InputState>,
    rows: Vec<[u32; 3]>,
    page: usize,
}
fn parse(text: &str) -> Option<[u32; 3]> {
    let mut fields = text.split([':', ',', '/']);
    let mut out = [0; 3];
    for n in &mut out {
        let part = fields.next()?.trim();
        let hex = part
            .strip_prefix("0x")
            .or_else(|| part.strip_prefix("0X"))
            .unwrap_or(part);
        *n = u32::from_str_radix(hex, 16).ok()?;
    }
    fields.next().is_none().then_some(out)
}
fn label([kind, group, id]: [u32; 3]) -> String {
    format!("0x{kind:08X}:0x{group:08X}:0x{id:08X}")
}
pub(super) fn begin(
    s: &mut Studio,
    w: &mut Window,
    cx: &mut Context<Studio>,
    file: Option<PathBuf>,
) {
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    if b.assets.child
        || !array(&b.draft.data["nearbyDraft"]).is_empty()
        || !array(&b.draft.data["lodModels"]).is_empty()
    {
        return;
    }
    b.assets.section = Section::Scene;
    b.assets.tgi = Some(Sheet {
        file: None,
        input: field(w, cx, ""),
        rows: vec![],
        page: 0,
    });
    cx.notify();
    if let Some(path) = file {
        read(s, cx, path)
    }
}
fn read(s: &mut Studio, cx: &mut Context<Studio>, path: PathBuf) {
    let l = s.language;
    s.read_service(
        cx,
        move |_| {
            let file = dbpf::Package::open(&path).map_err(support::invalid)?;
            let rows = file
                .entries()
                .iter()
                .filter(|r| r.id.type_id == LOT)
                .map(|e| [e.id.type_id, e.id.group, e.id.instance])
                .collect::<Vec<_>>();
            Ok((path, rows))
        },
        move |s, (path, rows), cx| {
            if let Some(sheet) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .and_then(|b| b.assets.tgi.as_mut())
            {
                if rows.is_empty() {
                    s.failed = Some(
                        l.t(
                            "该资源包没有 Lot 属性。",
                            "No Lot properties found in this package.",
                        )
                        .into(),
                    );
                }
                sheet.file = Some(path);
                sheet.rows = rows;
                sheet.page = 0;
                cx.notify()
            }
        },
    )
}
fn choose(s: &mut Studio, cx: &mut Context<Studio>) {
    let q = crate::ui::path_dialog::pick(
        cx,
        PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(s.language.t("选择资源包", "Select package").into()),
        },
    );
    cx.spawn(async move |this, cx| {
        if let Ok(Ok(Some(mut files))) = q.await
            && let Some(path) = files.pop()
        {
            let _ = this.update(cx, |s, cx| read(s, cx, path));
        }
    })
    .detach()
}
pub(super) fn view(sheet: &Sheet, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let input = sheet.input.clone();
    let path = sheet.file.clone();
    let name = path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| l.t("未选择资源包", "No package selected").into());
    let mut pane = panel(p)
        .w_full()
        .flex_1()
        .child(
            row()
                .justify_between()
                .child(heading(l.t("TGI 解析", "Parse TGI")))
                .child(ctl("asset-tgi-close", "×", false, cx, |s, _, cx| {
                    s.edit_behavior(cx, |b, _| b.assets.tgi = None)
                })),
        )
        .child(muted(
            p,
            l.t(
                "选择资源包并输入 TGI，或直接选择下方的 Lot 属性。",
                "Choose a package and enter its TGI, or select a Lot property below.",
            ),
        ))
        .child(
            row()
                .min_w_0()
                .child(path_text(p, "asset-tgi-path", &name).text_color(rgb(p.muted)))
                .child(
                    ctl(
                        "asset-tgi-file",
                        l.t("选择资源包", "Select package"),
                        false,
                        cx,
                        |s, _, cx| choose(s, cx),
                    )
                    .debug_selector(|| "asset-tgi-file".into()),
                ),
        )
        .child(Input::new(&sheet.input))
        .child(
            ctl(
                "asset-tgi-open",
                l.t("解析并打开", "Open property"),
                true,
                cx,
                move |s, _, cx| {
                    let value = parse(&val(&input, cx));
                    if let (Some(path), Some(key)) = (path.clone(), value)
                        && sheet_match(s, &key)
                    {
                        s.edit_behavior(cx, |b, _| {
                            b.assets.native = Some((path, key));
                            b.assets.tgi = None;
                            b.assets.section = Section::Scene;
                            b.assets.camera = View::default();
                        })
                    } else {
                        s.failed = Some(
                            l.t(
                                "请选择资源包中的有效 Lot 属性 TGI。",
                                "Choose a valid Lot property TGI in the selected package.",
                            )
                            .into(),
                        );
                        cx.notify();
                    }
                },
            )
            .debug_selector(|| "asset-tgi-open".into()),
        );
    let mut list = scroll("asset-tgi-candidates");
    for (i, &key) in sheet.rows.iter().enumerate().skip(sheet.page * 30).take(30) {
        let input = sheet.input.clone();
        list = list.child(
            item(("asset-tgi", i), false, cx, move |_, w, cx| {
                input.update(cx, |v, cx| v.set_value(label(key), w, cx))
            })
            .child(label(key)),
        );
    }
    let count = sheet.rows.len().div_ceil(30);
    if count > 1 {
        pane = pane.child(
            row()
                .justify_between()
                .child(ctl("asset-tgi-prev", "‹", false, cx, |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        if let Some(t) = b.assets.tgi.as_mut() {
                            t.page = t.page.saturating_sub(1)
                        }
                    })
                }))
                .child(muted(p, format!("{} / {count}", sheet.page + 1)))
                .child(ctl("asset-tgi-next", "›", false, cx, move |s, _, cx| {
                    s.edit_behavior(cx, |b, _| {
                        if let Some(t) = b.assets.tgi.as_mut() {
                            t.page = (t.page + 1).min(count - 1)
                        }
                    })
                })),
        );
    }
    stack().flex_1().child(pane.child(list))
}
fn sheet_match(s: &Studio, key: &[u32; 3]) -> bool {
    s.shell
        .flow
        .behavior
        .as_ref()
        .and_then(|b| b.assets.tgi.as_ref())
        .is_some_and(|sheet| sheet.rows.contains(key))
}
#[cfg(test)]
mod tests {
    use super::{LOT, label, parse};
    #[::core::prelude::v1::test]
    fn studio_asset_native_lot_tgi_accepts_vue_formats() {
        let key = [LOT, 0x40e1c000, 0xe917279c];
        assert_eq!(parse(&label(key)), Some(key));
        assert_eq!(parse("00B1B104/40E1C000/0Xe917279C"), Some(key));
        assert_eq!(parse("0x00B1B104, 0x40e1c000, 0xe917279c"), Some(key));
        assert_eq!(parse("a:b:c:d"), None);
        assert_eq!(parse("a:invalid:c"), None);
    }
}
