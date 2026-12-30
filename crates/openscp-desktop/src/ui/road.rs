//! Native counterpart of roadSeries.ts, roadSchema.ts and roadDraft.ts.
use super::*;
use uuid::Uuid;
#[path = "road_workbench.rs"]
mod workbench;
pub(super) use workbench::{Tab, Workbench};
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
    ("margin", "路缘空间", "Curb space", 1., 0x475569, "−"),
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
    InsertAt(usize, usize),
    Preset(usize),
    Move(isize),
    Delete,
    Mirror(bool),
    Lights(&'static str),
    Width(f64),
    OneWay,
    Reverse,
    Duplicate,
    Drop(usize, usize),
    Undo,
    Redo,
    ApplyBridge(bool),
    Toggle(&'static str, bool),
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
        fields["gallery"] = Value::Array(array(&m["gallery"]).iter().map(|pic|json!({"zh-CN":text(&pic["caption"]["zh-CN"]),"en-US":text(&pic["caption"]["en-US"])})).collect());
        fields["metadata"]["version"] = m["distribution"]
            .get("version")
            .or_else(|| m.get("version"))
            .cloned()
            .unwrap_or(json!("0.1.0"));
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
        if let Some(w) = v["width"].as_f64()
            && let Some(part) = array(&self.member()["section"]).get(self.strip)
            && part["width"] != w
        {
            self.road
                .remember(Workbench::snapshot(self.member()), self.strip);
        }
        let d = &mut self.data;
        for key in ["name", "author", "version", "description"] {
            d["manifest"][key] = v["metadata"][key].clone();
            if key == "version" && d["manifest"]["distribution"].get("version").is_some() {
                d["manifest"]["distribution"]["version"] = v["metadata"][key].clone();
            }
        }
        if let Some(gallery) = d["manifest"]["gallery"].as_array_mut() {
            for (entry, update) in gallery.iter_mut().zip(array(&v["gallery"])) {
                for lang in ["zh-CN", "en-US"] {
                    let caption = text(&update[lang]).trim();
                    if caption != text(&entry["caption"][lang]) {
                        self.road.art_dirty = true;
                        if caption.is_empty() {
                            if let Some(captions) = entry["caption"].as_object_mut() {
                                captions.remove(lang);
                            }
                        } else {
                            entry["caption"][lang] = json!(caption);
                        }
                    }
                }
            }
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
            if let Some(parts) = s["section"].as_array_mut()
                && self.strip < parts.len()
                && parts[self.strip]["width"] != v["width"]
            {
                set_width(parts, self.strip, v["width"].clone(), self.road.pair)
            }
            doc["lastEditedIdentity"] = s["identity"].clone()
        }
        Ok(())
    }
    fn road_action(&mut self, action: RoadAction, _l: Locale) -> Result<(), String> {
        if matches!(action, Select(_) | Create(_, _) | Remove) {
            self.road.change_member();
        }
        let doc = &mut self.data["schema"];
        let template = doc["template"].clone();
        let previous = doc["lastEditedIdentity"].clone();
        let cards = doc["assets"].as_array_mut().unwrap();
        match action {
            Select(i) if i < cards.len() => {
                self.row = i;
                self.strip = 0;
                return Ok(());
            }
            Create(i, duplicate) => {
                let (density, recipe, _, _) = DENSITIES[i];
                if cards.iter().any(|c| c["density"] == density) {
                    return Ok(());
                }
                let doc_title = text(&template["title"]).trim().to_string();
                let mut card = if let Some(source) = cards
                    .iter()
                    .find(|a| a["schema"]["identity"] == previous)
                    .or_else(|| cards.last())
                    .filter(|_| duplicate)
                {
                    source["schema"].clone()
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
                card["title"] = json!(doc_title);
                let copy_recipe = card["recipe"].as_str().unwrap_or(recipe).to_owned();
                card["recipe"] = json!(recipe);
                card["baseRecipe"] = json!(recipe);
                if !duplicate || array(&card["section"]).is_empty() {
                    card["section"] = json!(section(
                        if duplicate && RECIPES.iter().any(|v| v.0 == copy_recipe) {
                            &copy_recipe
                        } else {
                            recipe
                        }
                    ))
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
                self.strip = 0;
                self.road.legacy = false;
                cards.push(json!({"density":density,"schema":card}));
                cards.sort_by_key(|a| DENSITIES.iter().position(|d| a["density"] == d.0));
                self.row = cards.iter().position(|a| a["density"] == density).unwrap();
            }
            Remove if self.row < cards.len() && cards.len() > 1 => {
                cards.remove(self.row);
                self.row = self.row.min(cards.len().saturating_sub(1));
                self.strip = 0
            }
            _ => {
                let Some(card) = cards.get_mut(self.row) else {
                    return Ok(());
                };
                let s = &mut card["schema"];
                if matches!(action, Undo | Redo) {
                    self.road
                        .history(s, &mut self.strip, matches!(action, Undo));
                    self.modified = true;
                    return Ok(());
                }
                if matches!(
                    action,
                    OneWay
                        | Recipe(_)
                        | Insert(_)
                        | InsertAt(_, _)
                        | Preset(_)
                        | Move(_)
                        | Delete
                        | Duplicate
                        | Mirror(_)
                        | Width(_)
                        | Reverse
                        | Drop(_, _)
                ) {
                    self.road.remember(Workbench::snapshot(s), self.strip);
                    self.road.legacy = false;
                }
                match action {
                    ApplyBridge(ornate) => {
                        s["ornateBridge"] = json!(ornate);
                        self.road.legacy = false;
                    }
                    Toggle(key, value) => {
                        if key == "frontageEnabled" {
                            s[key] = json!(value);
                        } else {
                            if s["structures"].is_null() {
                                s["structures"] = json!({"enabled":false,"bridge":true,"tunnel":true,"bridgeSnap":false});
                            }
                            s["structures"][key] = json!(value);
                            self.road.legacy = false;
                            if !workbench::can_preview(s, self.road.view) {
                                self.road.view = "ground";
                            }
                        }
                    }
                    OneWay | Preset(_) => {
                        s["section"] = if let Preset(index) = action {
                            json!(section(RECIPES[index].0))
                        } else {
                            json!([
                                strip("walk", 3.),
                                strip("forward", 3.2),
                                strip("forward", 3.2),
                                strip("forward", 3.2),
                                strip("forward", 3.2),
                                strip("walk", 3.)
                            ])
                        };
                        if s["baseRecipe"].is_null() {
                            s["baseRecipe"] = if s["recipe"] == "dirt" {
                                json!("lowStreet")
                            } else {
                                s["recipe"].clone()
                            };
                        }
                        s.as_object_mut().unwrap().remove("composition");
                        self.strip = 0;
                    }
                    Recipe(i) => {
                        let recipe = RECIPES[i].0;
                        s["recipe"] = json!(recipe);
                        if matches!(recipe, "streetcar" | "dirt") {
                            s["streetlights"] = json!("original");
                        }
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
                            if let Pick(index) = action {
                                self.strip = index;
                                return Ok(());
                            }
                            let recipe = text(&s["recipe"]);
                            if !RECIPES.iter().any(|v| v.0 == recipe) {
                                return Err("road_schema_invalid".into());
                            }
                            s["section"] = json!(section(recipe));
                            s.as_object_mut().unwrap().remove("composition");
                        }
                        if s["baseRecipe"].is_null() && !matches!(action, Pick(_)) {
                            s["baseRecipe"] = if s["recipe"] == "dirt" {
                                json!("lowStreet")
                            } else {
                                s["recipe"].clone()
                            };
                        }
                        let parts = s["section"].as_array_mut().unwrap();
                        let n = self.strip;
                        match action {
                            Pick(i) if i < parts.len() => {
                                self.strip = i;
                                return Ok(());
                            }
                            Insert(i) | InsertAt(i, _) => {
                                let (kind, _, _, w, _, _) = STRIPS[i];
                                self.strip = if let InsertAt(_, gap) = action {
                                    gap.min(parts.len())
                                } else {
                                    parts.len()
                                };
                                parts.insert(self.strip, strip(kind, w))
                            }
                            Move(dir) if n < parts.len() => {
                                let dest = n.saturating_add_signed(dir).min(parts.len() - 1);
                                parts.swap(n, dest);
                                self.strip = dest
                            }
                            Reverse if n < parts.len() => {
                                let kind = match text(&parts[n]["kind"]) {
                                    "forward" => "backward",
                                    "backward" => "forward",
                                    _ => return Ok(()),
                                };
                                parts[n]["kind"] = json!(kind);
                            }
                            Duplicate if n < parts.len() => {
                                let mut part = parts[n].clone();
                                part["id"] = json!(Uuid::new_v4().to_string());
                                self.strip = n + 1;
                                parts.insert(self.strip, part);
                            }
                            Drop(from, to) if from < parts.len() && to <= parts.len() => {
                                let part = parts.remove(from);
                                self.strip = if from < to { to - 1 } else { to };
                                parts.insert(self.strip, part);
                            }
                            Delete if n < parts.len() => {
                                parts.remove(n);
                                self.strip = n.min(parts.len().saturating_sub(1))
                            }
                            Mirror(left) => mirror(parts, left),
                            Width(delta) if n < parts.len() => {
                                let next = parts[n]["width"].as_f64().unwrap_or(0.) + delta;
                                if next > 0. {
                                    set_width(
                                        parts,
                                        n,
                                        json!((next * 1e9).round() / 1e9),
                                        self.road.pair,
                                    )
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
    // RoadSeriesWorkbench creates and removes a card transactionally. Never
    // expose a new card or forget the previous one until both revisions match.
    pub(super) fn change_road_series(&mut self, action: RoadAction, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = current(self);
        if let Err(error) = d.flush(cx, l) {
            self.failed = Some(error);
            cx.notify();
            return;
        }
        let data = d.data.clone();
        let project = d.project.clone();
        let row = d.row;
        self.service(
            cx,
            move |a| {
                let mut candidate = Desk::new(project.clone(), Kind::Road, data, Some(row))?;
                candidate.road_action(action, l).map_err(support::invalid)?;
                candidate.reset();
                let stored = call(a, &project, Kind::Road.save(), candidate.payload(), l)?;
                Desk::new(project, Kind::Road, stored, Some(candidate.row))
            },
            move |s, mut ready, _| {
                let old = current(s);
                ready.road = std::mem::take(&mut old.road);
                ready.road.change_member();
                ready.road.tab = Tab::Assets;
                ready.road.legacy = false;
                ready.reset();
                s.shell.flow.special = Some(ready);
                s.saved = true;
            },
        );
    }
    pub(in crate::ui::shell) fn road(&mut self, action: RoadAction, cx: &mut Context<Self>) {
        self.edit_special(cx, |d, l| d.road_action(action, l))
    }
}

fn set_width(parts: &mut [Value], n: usize, width: Value, pair: bool) {
    parts[n]["width"] = width.clone();
    if pair {
        let i = parts.len() - 1 - n;
        let a = text(&parts[n]["kind"]);
        let b = text(&parts[i]["kind"]);
        if a == b || matches!((a, b), ("forward", "backward") | ("backward", "forward")) {
            parts[i]["width"] = width;
        }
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
