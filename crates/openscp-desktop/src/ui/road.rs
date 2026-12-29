//! Native counterpart of roadSeries.ts, roadSchema.ts and roadDraft.ts.
use super::*;
use uuid::Uuid;
const DENSITIES: [(&str, &str, &str, &str); 3] = [
    ("low", "lowStreet", "低密度", "Low density"),
    ("medium", "mediumStreet", "中密度", "Medium density"),
    ("high", "highStreet", "高密度", "High density"),
];
const RECIPES: [(&str, &str, &str); 7] = [
    ("dirt", "土路", "Dirt road"),
    ("lowStreet", "低密度街道", "Low street"),
    ("mediumStreet", "中密度街道", "Medium street"),
    ("highStreet", "高密度街道", "High street"),
    ("mediumAvenue", "中密度大道", "Medium avenue"),
    ("highAvenue", "高密度大道", "High avenue"),
    ("streetcar", "有轨电车大道", "Streetcar avenue"),
];
const STRIPS: [(&str, &str, &str, f64, u32, &str); 7] = [
    ("forward", "正向车道", "Forward", 3.2, 0x435371, "↑"),
    ("backward", "反向车道", "Backward", 3.2, 0x435371, "↓"),
    ("walk", "人行道", "Sidewalk", 3., 0x64748b, "⋮"),
    ("margin", "路肩", "Shoulder", 1., 0x475569, "┊"),
    ("median", "中央分隔带", "Median", 2., 0x887446, "┃"),
    ("trees", "绿化带", "Trees", 2., 0x287858, "●"),
    ("rail", "轨道", "Rail", 6., 0x635a86, "║"),
];
fn section(recipe: &str) -> Vec<Value> {
    let recipes: Value = serde_json::from_str(include_str!(
        "../../../../src/pages/studio/components/road/roadRecipes.json"
    ))
    .unwrap();
    let t = &recipes[recipe];
    let lanes = t["lanes"].as_u64().unwrap();
    let offset = t["offset"].as_f64().unwrap();
    let w = t["width"].as_f64().unwrap();
    let walk = t["walkWidth"].as_f64().unwrap();
    let gap = t["walkOffset"].as_f64().unwrap() - offset - lanes as f64 * w;
    let mut parts = vec![];
    let mut push = |kind: &str, width: f64| parts.push(strip(kind, (width * 1e9).round() / 1e9));
    push("walk", walk);
    if gap > 0. {
        push("margin", gap)
    }
    for _ in 0..lanes {
        push("backward", w)
    }
    if offset > 0. {
        push(
            if recipe == "streetcar" {
                "rail"
            } else {
                "median"
            },
            offset * 2.,
        )
    }
    for _ in 0..lanes {
        push("forward", w)
    }
    if gap > 0. {
        push("margin", gap)
    }
    push("walk", walk);
    parts
}
fn strip(kind: &str, width: f64) -> Value {
    json!({"id":Uuid::new_v4().to_string(),"kind":kind,"width":width})
}
fn mirror(parts: &mut [Value], from_left: bool) {
    for i in 0..parts.len() / 2 {
        let j = parts.len() - 1 - i;
        let (to, from) = if from_left { (j, i) } else { (i, j) };
        let kind = match text(&parts[from]["kind"]) {
            "forward" => "backward",
            "backward" => "forward",
            v => v,
        };
        parts[to]["kind"] = json!(kind);
        parts[to]["width"] = parts[from]["width"].clone()
    }
}
pub(super) fn read(data: &mut Value, index: Option<usize>) -> Result<usize, CommandError> {
    let doc = &mut data["schema"];
    if doc["format"] == "openscp.road-asset/1" {
        let recipe = text(&doc["recipe"]);
        let density = if recipe.starts_with("low") || recipe == "dirt" {
            "low"
        } else if recipe.starts_with("medium") {
            "medium"
        } else {
            "high"
        };
        *doc = json!({"format":"openscp.road-series/2","template":doc,"assets":[{"density":density,"schema":doc}]});
    }
    if doc["format"] != "openscp.road-series/2"
        || !doc["template"].is_object()
        || !doc["assets"].is_array()
        || array(&doc["assets"])
            .iter()
            .any(|a| !a["schema"].is_object() || !DENSITIES.iter().any(|d| a["density"] == d.0))
    {
        return Err(support::invalid("road_series_invalid"));
    }
    let cards = array(&doc["assets"]);
    Ok(index
        .or_else(|| {
            cards
                .iter()
                .position(|a| a["schema"]["identity"] == doc["lastEditedIdentity"])
        })
        .unwrap_or(0)
        .min(cards.len().saturating_sub(1)))
}
#[derive(Clone, Copy)]
pub(in crate::ui::shell) enum RoadAction {
    Select(usize),
    Create(usize, bool),
    Remove,
    Recipe(usize),
    Pick(usize),
    Insert(usize),
    Move(isize),
    Delete,
    Mirror(bool),
    Lights(&'static str),
    Width(f64),
}
use RoadAction::*;
impl Desk {
    fn cards(&self) -> &[Value] {
        array(&self.data["schema"]["assets"])
    }
    fn member(&self) -> &Value {
        self.cards()
            .get(self.row)
            .map(|v| &v["schema"])
            .unwrap_or(&self.data["schema"]["template"])
    }
    pub(super) fn road_fields(&self) -> Value {
        let s = self.member();
        let m = &self.data["manifest"];
        let tpl = &self.data["schema"]["template"];
        let mut fields = json!({"gamePackage":tpl["gamePackage"],"scriptsPackage":tpl["scriptsPackage"],
        "metadata":{"name":m["name"],"author":m["author"],"version":m["version"],"description":m["description"]}});
        if self.cards().is_empty() {
            return fields;
        }
        for k in ["title", "description", "unitCost"] {
            fields[k] = s[k].clone()
        }
        fields["frontageEnabled"] = json!(s["frontageEnabled"].as_bool().unwrap_or(true));
        fields["ornateBridge"] = json!(s["ornateBridge"].as_bool().unwrap_or(false));
        fields["structures"] = if s["structures"].is_object() {
            s["structures"].clone()
        } else {
            json!({"enabled":false,"bridge":false,"tunnel":false,"bridgeSnap":false})
        };
        fields["menu"] = json!({"iconPng":text(&s["menu"]["iconPng"]),"marqueePng":text(&s["menu"]["marqueePng"]),"position":s["menu"]["position"]});
        if let Some(part) = array(&s["section"]).get(self.strip) {
            fields["width"] = part["width"].clone()
        }
        fields
    }
    pub(super) fn flush_road(&mut self) -> Result<(), String> {
        let v = &self.form.value;
        if v["width"].as_f64().is_some_and(|w| w <= 0.) {
            return Err("road_schema_invalid".into());
        }
        let d = &mut self.data;
        for key in ["name", "author", "version", "description"] {
            d["manifest"][key] = v["metadata"][key].clone()
        }
        let doc = &mut d["schema"];
        for key in ["gamePackage", "scriptsPackage"] {
            doc["template"][key] = v[key].clone();
            for card in doc["assets"].as_array_mut().unwrap() {
                card["schema"][key] = v[key].clone()
            }
        }
        if let Some(card) = doc["assets"].get_mut(self.row) {
            let s = &mut card["schema"];
            for key in [
                "title",
                "description",
                "unitCost",
                "frontageEnabled",
                "structures",
                "ornateBridge",
                "menu",
            ] {
                s[key] = v[key].clone()
            }
            if let Some(part) = s["section"].get_mut(self.strip) {
                part["width"] = v["width"].clone()
            }
            doc["lastEditedIdentity"] = s["identity"].clone()
        }
        Ok(())
    }
    fn road_action(&mut self, action: RoadAction, l: Locale) -> Result<(), String> {
        let doc = &mut self.data["schema"];
        let template = doc["template"].clone();
        let cards = doc["assets"].as_array_mut().unwrap();
        match action {
            Select(i) if i < cards.len() => {
                self.row = i;
                self.strip = 0;
                return Ok(());
            }
            Create(i, duplicate) => {
                let (density, recipe, zh, en) = DENSITIES[i];
                if cards.iter().any(|c| c["density"] == density) {
                    return Ok(());
                }
                let mut card = if duplicate && self.row < cards.len() {
                    cards[self.row]["schema"].clone()
                } else {
                    template
                };
                let identity = loop {
                    let id = Uuid::new_v4().as_fields().0;
                    if id != 0 && !cards.iter().any(|c| c["schema"]["identity"] == id) {
                        break id;
                    }
                };
                card["identity"] = json!(identity);
                card["title"] = json!(format!("{} · {}", text(&card["title"]), l.t(zh, en)));
                card["recipe"] = json!(recipe);
                card["baseRecipe"] = json!(recipe);
                if !duplicate || array(&card["section"]).is_empty() {
                    card["section"] = json!(section(recipe))
                } else {
                    for p in card["section"].as_array_mut().unwrap() {
                        p["id"] = json!(Uuid::new_v4().to_string())
                    }
                }
                if card["structures"].is_null() {
                    card["structures"] =
                        json!({"enabled":false,"bridge":false,"tunnel":false,"bridgeSnap":false})
                }
                if card["streetlights"].is_null() {
                    card["streetlights"] = json!("original")
                }
                card.as_object_mut().unwrap().remove("composition");
                self.row = cards.len();
                self.strip = 0;
                cards.push(json!({"density":density,"schema":card}))
            }
            Remove if self.row < cards.len() => {
                cards.remove(self.row);
                self.row = self.row.min(cards.len().saturating_sub(1));
                self.strip = 0
            }
            _ => {
                let Some(card) = cards.get_mut(self.row) else {
                    return Ok(());
                };
                let s = &mut card["schema"];
                match action {
                    Recipe(i) => {
                        let recipe = RECIPES[i].0;
                        s["recipe"] = json!(recipe);
                        if recipe == "dirt" {
                            s.as_object_mut().unwrap().remove("baseRecipe");
                        } else {
                            s["baseRecipe"] = json!(recipe)
                        }
                        s["section"] = json!(section(recipe));
                        s.as_object_mut().unwrap().remove("composition");
                        self.strip = 0;
                    }
                    Lights(k) => s["streetlights"] = json!(k),
                    _ => {
                        if !s["section"].is_array() {
                            let recipe = text(&s["recipe"]);
                            if !RECIPES.iter().any(|v| v.0 == recipe) {
                                return Err("road_schema_invalid".into());
                            }
                            s["section"] = json!(section(recipe));
                            s.as_object_mut().unwrap().remove("composition");
                        }
                        let parts = s["section"].as_array_mut().unwrap();
                        let n = self.strip;
                        match action {
                            Pick(i) if i < parts.len() => {
                                self.strip = i;
                                return Ok(());
                            }
                            Insert(i) => {
                                let (kind, _, _, w, _, _) = STRIPS[i];
                                self.strip = (n + 1).min(parts.len());
                                parts.insert(self.strip, strip(kind, w))
                            }
                            Move(dir) if n < parts.len() => {
                                let dest = n.saturating_add_signed(dir).min(parts.len() - 1);
                                parts.swap(n, dest);
                                self.strip = dest
                            }
                            Delete if n < parts.len() => {
                                parts.remove(n);
                                self.strip = n.min(parts.len().saturating_sub(1))
                            }
                            Mirror(left) => mirror(parts, left),
                            Width(delta) if n < parts.len() => {
                                let next = parts[n]["width"].as_f64().unwrap_or(0.) + delta;
                                if next > 0. {
                                    parts[n]["width"] = json!((next * 1e9).round() / 1e9)
                                }
                            }
                            _ => return Ok(()),
                        }
                    }
                }
            }
        }
        let last = cards.get(self.row).map(|c| c["schema"]["identity"].clone());
        if let Some(id) = last {
            doc["lastEditedIdentity"] = id
        } else {
            doc.as_object_mut().unwrap().remove("lastEditedIdentity");
        }
        self.modified = true;
        Ok(())
    }
}
impl Studio {
    pub(in crate::ui::shell) fn road(&mut self, action: RoadAction, cx: &mut Context<Self>) {
        self.edit_special(cx, |d, l| d.road_action(action, l))
    }
}

impl Desk {
    pub(super) fn road_view(&self, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
        let l = p.language;
        let cards = self.cards();
        let mut left = scroll("road-density").child(heading(l.t("道路系列", "Road series")));
        for (i, (id, _, zh, en)) in DENSITIES.iter().enumerate() {
            left = left.child(muted(p, l.t(zh, en)).mt_2());
            if let Some(index) = cards.iter().position(|c| c["density"] == *id) {
                left = left.child(
                    item(("member", i), index == self.row, cx, move |s, _, cx| {
                        s.road(Select(index), cx)
                    })
                    .child(
                        div()
                            .truncate()
                            .child(text(&cards[index]["schema"]["title"]).to_owned()),
                    ),
                );
            } else {
                left = left.child(
                    row()
                        .flex_wrap()
                        .child(ctl(
                            ("new-road", i),
                            l.t("新建", "New"),
                            false,
                            cx,
                            move |s, _, cx| s.road(Create(i, false), cx),
                        ))
                        .when(!cards.is_empty(), |r| {
                            r.child(ctl(
                                ("copy-road", i),
                                l.t("复制当前", "Duplicate"),
                                false,
                                cx,
                                move |s, _, cx| s.road(Create(i, true), cx),
                            ))
                        }),
                );
            }
        }
        let mut body = scroll("road-edit");
        if cards.is_empty() {
            body = body
                .child(heading(l.t("创建道路", "Create a road")))
                .child(muted(
                    p,
                    l.t(
                        "选择道路密度，然后设置车道、人行道与路灯。",
                        "Select a density, then lay out lanes, sidewalks and lighting.",
                    ),
                ));
        } else {
            let member = self.member();
            let mut recipes = row().flex_wrap();
            for (i, (id, zh, en)) in RECIPES.iter().enumerate() {
                recipes = recipes.child(ctl(
                    ("recipe", i),
                    l.t(zh, en),
                    member["recipe"] == *id,
                    cx,
                    move |s, _, cx| s.road(Recipe(i), cx),
                ))
            }
            let parts = array(&member["section"]);
            let total: f64 = parts.iter().filter_map(|part| part["width"].as_f64()).sum();
            let mut section = div()
                .id("road-section")
                .flex()
                .w_full()
                .h(px(156.))
                .flex_none()
                .overflow_x_scroll();
            for (i, part) in parts.iter().enumerate() {
                let Some((_, zh, en, _, color, mark)) = STRIPS.iter().find(|v| part["kind"] == v.0)
                else {
                    continue;
                };
                let width = part["width"].as_f64().unwrap_or_default();
                let chosen = i == self.strip;
                section = section.child(
                    stack()
                        .id(("road-strip", i))
                        .flex_none()
                        .w(relative((width / total) as f32))
                        .min_w(px(36.))
                        .h_full()
                        .bg(rgb(*color))
                        .text_color(rgb(0xffffff))
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .border_2()
                        .border_color(rgb(if chosen { 0x7ac8ff } else { p.side }))
                        .cursor_pointer()
                        .on_click(cx.listener(move |s, _, _, cx| s.road(Pick(i), cx)))
                        .child(div().text_size(px(24.)).child(*mark))
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .text_size(px(11.))
                                .truncate()
                                .child(l.t(zh, en)),
                        )
                        .child(div().text_size(px(11.)).child(format!("{width:.2}"))),
                )
            }
            let mut tools = row().flex_wrap();
            for (i, (caption, act)) in [
                ("←", Move(-1)),
                ("→", Move(1)),
                ("− 0.1 m", Width(-0.1)),
                ("+ 0.1 m", Width(0.1)),
                (l.t("删除条带", "Remove strip"), Delete),
                (l.t("左侧镜像", "Mirror left"), Mirror(true)),
                (l.t("右侧镜像", "Mirror right"), Mirror(false)),
            ]
            .into_iter()
            .enumerate()
            {
                tools = tools.child(ctl(("strip-op", i), caption, false, cx, move |s, _, cx| {
                    s.road(act, cx)
                }))
            }
            let mut insert = row().flex_wrap();
            for (i, (_, zh, en, _, _, _)) in STRIPS.iter().enumerate() {
                insert = insert.child(ctl(
                    ("insert", i),
                    format!("+ {}", l.t(zh, en)),
                    false,
                    cx,
                    move |s, _, cx| s.road(Insert(i), cx),
                ))
            }
            let mut lights = row().flex_wrap();
            for (i, (id, zh, en)) in [
                ("original", "原版", "Original"),
                ("both", "双侧", "Both"),
                ("left", "左侧", "Left"),
                ("right", "右侧", "Right"),
                ("none", "无路灯", "None"),
            ]
            .into_iter()
            .enumerate()
            {
                lights = lights.child(ctl(
                    ("lights", i),
                    l.t(zh, en),
                    member["streetlights"].as_str().unwrap_or("original") == id,
                    cx,
                    move |s, _, cx| s.road(Lights(id), cx),
                ))
            }
            body = body
                .gap_3()
                .child(heading(l.t("道路配方", "Road recipes")))
                .child(recipes)
                .child(
                    row()
                        .justify_between()
                        .child(heading(l.t("横断面", "Cross section")))
                        .child(muted(p, format!("{total:.2} m"))),
                )
                .when(!parts.is_empty(), |v| v.child(section).child(tools))
                .child(insert)
                .child(heading(l.t("路灯", "Streetlights")))
                .child(lights);
            left = left.child(ctl(
                "remove-road",
                l.t("移除当前道路", "Remove road"),
                false,
                cx,
                |s, w, cx| s.remove_member(w, cx),
            ))
        }
        div()
            .flex()
            .gap_2()
            .min_h_0()
            .flex_1()
            .child(panel(p).w(px(182.)).flex_none().child(left))
            .child(panel(p).min_w_0().flex_1().child(body))
            .child(
                panel(p)
                    .w(px(282.))
                    .flex_none()
                    .child(heading(l.t("道路设置", "Road settings")))
                    .child(self.form.show(p, cx, form, busy)),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{json, mirror, read, section};
    #[test]
    fn previous_single_road_keeps_identity_and_upgrades_to_its_density() {
        let mut data = json!({"schema":{"format":"openscp.road-asset/1","recipe":"mediumAvenue","identity":7,"extra":"keep"}});
        assert_eq!(read(&mut data, None).unwrap(), 0);
        let card = &data["schema"]["assets"][0];
        assert_eq!(card["density"], "medium");
        assert_eq!(card["schema"]["identity"], 7);
        assert_eq!(card["schema"]["extra"], "keep")
    }
    #[test]
    fn mirrored_strips_keep_ids_and_invert_traffic() {
        let mut parts = section("streetcar");
        let n = parts.len();
        assert_eq!(parts[n / 2]["kind"], "rail");
        assert_eq!(parts[n / 2]["width"], 12.);
        let id = parts[n - 3]["id"].clone();
        parts[2]["width"] = json!(5.125);
        mirror(&mut parts, true);
        assert_eq!(parts[n - 3]["kind"], "forward");
        assert_eq!(parts[n - 3]["width"], 5.125);
        assert_eq!(parts[n - 3]["id"], id)
    }
}
