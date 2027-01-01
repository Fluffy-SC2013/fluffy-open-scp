//! NearbyEditor.vue and annexProject.prepareAnnex. Each child is an
//! independent asset project compiled by the host's normal Actions entry.
use super::*;
use base64::Engine;
#[path = "behavior_thumb.rs"]
pub(super) mod thumb;

const SLOTS: [u32; 16] = [
    0x7d11699a, 0x7d116999, 0x7d116998, 0x7d11699f, 0x7d11699e, 0x7d11699d, 0x7d11699c, 0x7d116993,
    0x7d116992, 0x7c693d5e, 0x7c693d5f, 0x7c693d5c, 0x7c693d5d, 0x7c693d5a, 0x7c693d5b, 0x7c693d58,
];

pub(super) fn prepare(
    a: &Services,
    parent: &str,
    existing: &[Value],
    mut row: Value,
    size: [f32; 2],
    scene: Option<Value>,
    l: Locale,
) -> Result<Value, CommandError> {
    let slot = (0u64..16)
        .find(|n| !existing.iter().any(|item| item["slot"] == *n))
        .ok_or_else(|| support::invalid(l.t("附楼槽已满。", "All annex slots are occupied.")))?;
    let base_name = row["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("LOTM");
    let mut name = base_name.to_string();
    let mut serial = 2;
    while existing.iter().any(|r| r["name"] == name) {
        name = format!("{base_name} {serial}");
        serial += 1;
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let project = format!("{parent}/annexes/{id}");
    let result = a.block_on(code_flow(
        &a.state,
        FlowRequest {
            project: parent.into(),
            action: "create-annex".into(),
            payload: json!({"id":id,"name":name,"model":row["model"]}),
        },
    ))?;
    let asset = result["asset"]
        .as_str()
        .ok_or_else(|| support::invalid("ANNEX_MODEL"))?;
    let (base, _) = workflow::asset_draft(a, &project).map_err(support::invalid)?;
    let mut data = base.authored.clone();
    data.as_object_mut().unwrap().remove("modelRemoved");
    data["source"] = json!("lotm");
    data["assetPath"] = json!(asset);
    data["nativeLotm"] = json!(asset);
    data["nativeBlender"] = json!(scene.is_some());
    data["lotSize"] = json!(size);
    data["menu"] = json!({"enabled":true,"label":name,"description":name,"uiPosition":(slot+1)*100,"entries":[{"id":"menu-1","dimension":"city","categoryInstance":"899BEA70"}]});
    if let Some(scene) = scene {
        data["pendingScene"] = scene;
    }
    let lot=data["pendingScene"].get("lot").filter(|v|v.is_object()).cloned().unwrap_or_else(|| json!({
        "meta":{"format":"openscp.lot-ground","version":1,"name":name,"size":size,"width":64,"height":64,"metersPerPixel":size[0]/64.,"baseTile":1,"tilePeriod":null,
            "colors":vec![[128,128,128,1];4],"slots":[true,false,false,false],
            "borderColors":vec![[128,128,128];4],"borderWidths":vec![0;4],"borderPatternIndices":vec![0;4]},
        "mask":base64::engine::general_purpose::STANDARD.encode(vec![0;64*64*4])
    }));
    let levels = lod::generate(a, &project, asset, vec![], l)?;
    if !levels.is_empty() {
        data["lodModels"] = json!(levels);
    }
    let (saved, _) =
        workflow::check_behavior(a, &project, &base, data, true).map_err(support::invalid)?;
    save_ground(&saved, &lot).map_err(support::invalid)?;
    row["name"] = json!(name);
    row["slot"] = json!(slot);
    row["project"] = json!(id);
    row["model"] = json!(asset);
    row["limit"] = json!(1);
    row["radius"] = json!(500);
    Ok(row)
}
pub(super) fn patch(
    data: &mut Value,
    index: usize,
    key: &str,
    input: &str,
    l: Locale,
) -> Result<(), String> {
    let rows = array(&data["nearbyDraft"]);
    let text = input.trim();
    let value = match key {
        "name"
            if !text.is_empty()
                && !rows.iter().enumerate().any(|(j, row)| {
                    j != index && row["name"].as_str().is_some_and(|x| x.trim() == text)
                }) =>
        {
            Some(json!(text))
        }
        "radius" => text
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
            .map(|v| json!(v)),
        "limit" => text
            .parse::<u32>()
            .ok()
            .filter(|v| (1..=16777216).contains(v))
            .map(|v| json!(v)),
        _ => None,
    }
    .ok_or_else(|| {
        l.t(
            "请填写唯一名称、正半径和有效的整数上限。",
            "Use a unique name, positive radius and valid whole-number limit.",
        )
        .to_owned()
    })?;
    if let Some(row) = data["nearbyDraft"].get_mut(index).filter(|v| v.is_object()) {
        row[key] = value;
    }
    Ok(())
}
pub(super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let data = &b.draft.data;
    let rows = array(&data["nearbyDraft"]);
    let l = p.language;
    let mut card = panel(p)
        .flex_none()
        .child(heading(l.t("附楼管理", "Annexes")));
    if data["source"] != "lotm" {
        return card.child(muted(
            p,
            l.t(
                "请先导入主楼 LOTM 或 Blender 模型。",
                "Import a LOTM or Blender host model first.",
            ),
        ));
    }
    let arranging = b.assets.planner.open && !rows.is_empty();
    if !arranging { card = card.w_full().max_w(px(960.)); }
    if !rows.is_empty() {
        card = card.child(trial::toggle(b, p, cx))
    }
    if arranging {
        card = card.child(trial::draw(b, p, cx));
    }
    if !arranging && rows.len() < 16 {
        card = card.child(
            ctl(
                "annex-add",
                l.t("导入附楼（可多选）", "Import annexes (multi-select)"),
                true,
                cx,
                |s, _, cx| s.asset_pick(Binding::Annex, cx),
            )
            .debug_selector(|| "annex-add".into()),
        );
    }
    for (i, row) in rows.iter().enumerate() {
        if arranging && i != b.assets.planner.selected.min(rows.len() - 1) {
            continue;
        }
        let slot = row["slot"].as_u64().unwrap_or(16) as usize;
        let mode = row["mode"].as_str().unwrap_or("nearby");
        let mut line = panel(p).flex_none().child(muted(
            p,
            format!(
                "{} {}   ·   {:08X}  /  {:08X}",
                l.t("槽位", "Slot"),
                slot.saturating_add(1),
                SLOTS.get(slot).unwrap_or(&0),
                0x0cc8be51usize.saturating_add(slot)
            ),
        ));
        if !arranging {
            line = line.child(thumb::view(b, row, i, p, cx));
        }
        let mut buttons = row_buttons(i, rows, mode, p, cx);
        if let Some(key) = row["project"].as_str() {
            for (tab, label, n) in [
                (Section::Model, l.t("附楼场景", "Scene"), 0),
                (Section::Menu, l.t("菜单", "Menu"), 1),
                (Section::Logic, l.t("建筑与行为", "Building & behavior"), 2),
            ] {
                let key = key.to_owned();
                buttons = buttons.child(ctl(
                    ("open-annex", i * 3 + n),
                    label,
                    false,
                    cx,
                    move |s, _, cx| s.open_asset_target(Some(key.clone()), tab, cx),
                ));
            }
        }
        line = line.child(buttons);
        for (k, label) in [
            ("name", l.t("名称", "Name")),
            ("radius", l.t("半径（米）", "Radius (m)")),
            ("limit", l.t("数量上限", "Limit")),
        ] {
            if k == "limit" && matches!(mode, "left" | "right") {
                continue;
            }
            line = line.child(text_field(b, Key::Annex(i, k), k, label, "—", p, cx));
        }
        card = card.child(line.id(("annex-row", i)));
    }
    card.child(muted(
        p,
        l.t(
            "保存主楼后即可编辑附楼项目。移除绑定会保留附楼文件。",
            "Save the host before editing a child project. Removing a binding keeps its files.",
        ),
    ))
}
fn row_buttons(i: usize, rows: &[Value], mode: &str, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut buttons = row().flex_wrap();
    for (n, (value, label)) in [
        ("nearby", l.t("附近", "Nearby")),
        ("adjacent", l.t("相邻", "Adjacent")),
        ("left", l.t("左侧", "Left")),
        ("right", l.t("右侧", "Right")),
    ]
    .into_iter()
    .enumerate()
    {
        let side = matches!(value, "left" | "right");
        if side
            && rows
                .iter()
                .enumerate()
                .any(|(j, r)| j != i && r["mode"] == value)
        {
            continue;
        }
        buttons = buttons.child(ctl(
            ("annex-mode", i * 4 + n),
            label,
            mode == value,
            cx,
            move |s, _, cx| {
                s.edit_behavior(cx, |b, _| {
                    b.mutate(|d| {
                        let row = &mut d.data["nearbyDraft"][i];
                        row["mode"] = json!(value);
                        if side {
                            row["limit"] = json!(1);
                        }
                    })
                })
            },
        ));
    }
    buttons.child(ctl(
        ("annex-remove", i),
        l.t("移除", "Remove"),
        false,
        cx,
        move |s, _, cx| {
            s.edit_behavior(cx, |b, _| {
                b.mutate(|d| {
                    if let Some(rows) = d.data["nearbyDraft"].as_array_mut().filter(|r| i < r.len())
                    {
                        rows.remove(i);
                        if rows.is_empty() {
                            d.data.as_object_mut().unwrap().remove("nearbyDraft");
                        }
                    }
                })
            })
        },
    ))
}
