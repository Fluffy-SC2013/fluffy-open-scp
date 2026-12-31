//! Typed field navigation for the configuration sections shared by project tools.
use super::*;
use gpui_component::switch::Switch;
use serde_json::Value;

type Access = fn(&mut Studio) -> &mut Form;
#[derive(Default, Clone)]
pub(super) struct Form {
    pub value: Value,
    path: String,
    input: Option<Edit>,
    modified: bool,
    page: usize,
}
#[derive(Clone)]
struct Edit {
    path: String,
    input: Entity<InputState>,
    initial: String,
}
fn pointer(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}
fn field_name(key: &str, l: Locale) -> String {
    let pair = match key {
        "regionName" => ("区域名称", "Region name"),
        "regionDescription" => ("区域描述", "Region description"),
        "cityName" => ("地区名称", "District name"),
        "cityDescription" => ("地区描述", "District description"),
        "seaLevel" => ("海平面 (m)", "Sea level (m)"),
        "terrainOffset" => ("地形偏移 (m)", "Terrain offset (m)"),
        "seed" => ("种子", "Seed"),
        "language" => ("语言", "Language"),
        "asset" => ("资源文件", "Asset"),
        "name" => ("名称", "Name"),
        "title" => ("标题", "Title"),
        "author" => ("作者", "Author"),
        "description" => ("描述", "Description"),
        "version" => ("版本", "Version"),
        "file" => ("文件名", "File name"),
        "package" => ("资源包", "Package"),
        "group" => ("资源组", "Group"),
        "sources" => ("源文件", "Sources"),
        "shared_sources" => ("共享资源", "Shared sources"),
        "labels" => ("本地化名称与介绍", "Localized titles and descriptions"),
        "images" => ("图片", "Images"),
        "recipe" => ("配方", "Recipe"),
        "forest" => ("森林", "Forest"),
        "artwork" => ("正交透视图", "Isometric artwork"),
        "terrain" => ("地形", "Terrain"),
        "locale" => ("语言包", "Locale package"),
        "document" => ("场景文档", "Scene document"),
        "property" => ("属性", "Property"),
        "source_package" => ("源包", "Source package"),
        "slot" => ("材质槽", "Material slot"),
        "delta_meters" => ("高程增量（米）", "Height offset (m)"),
        "action" => ("操作", "Action"),
        "thumb" => ("地图选择封面", "Map selection cover"),
        "loadingBackdrop" => ("加载界面封面", "Loading screen cover"),
        "browseSellSheet" => ("存档封面", "Saved game cover"),
        "app" => ("应用资源", "Application assets"),
        "launcher" => ("启动器", "Launcher"),
        "game" => ("游戏数据", "Game data"),
        "panel" => ("面板", "Panel"),
        "enabled" => ("启用", "Enabled"),
        "width" => ("宽度", "Width"),
        "height" => ("高度", "Height"),
        "kind" => ("类型", "Kind"),
        "value" => ("值", "Value"),
        "rules" => ("规则", "Rules"),
        "entries" => ("条目", "Entries"),
        "assets" => ("资产", "Assets"),
        "menu" => ("菜单", "Menu"),
        "color" => ("颜色", "Color"),
        "nameZh" => ("中文名称", "Chinese name"),
        "nameEn" => ("英文名称", "English name"),
        "zh" => ("中文名称", "Chinese name"),
        "en" => ("英文名称", "English name"),
        "appPath" => ("应用资源包", "Application package"),
        "menuPath" => ("菜单资源包", "Menu package"),
        "zhPath" => ("中文语言包", "Chinese locale"),
        "enPath" => ("英文语言包", "English locale"),
        "metadata" => ("项目信息", "Project details"),
        "structures" => ("桥梁与隧道", "Structures"),
        "bridge" => ("桥梁", "Bridge"),
        "tunnel" => ("隧道", "Tunnel"),
        "bridgeSnap" => ("桥梁吸附", "Snap to bridge"),
        "ornateBridge" => ("装饰桥梁", "Ornate bridge"),
        "unitCost" => ("单位造价", "Unit cost"),
        "frontageEnabled" => ("允许临街建筑", "Allow frontage"),
        "gamePackage" => ("游戏资源包", "Game package"),
        "scriptsPackage" => ("模拟脚本包", "Scripts package"),
        "iconPng" => ("图标路径", "Icon path"),
        "marqueePng" => ("横幅路径", "Marquee path"),
        "position" => ("菜单位置", "Menu position"),
        _ => {
            return map_cities::field_name(key, l).or_else(|| numeric_labels::numeric_label(key, l))
                .unwrap_or(key)
                .to_owned();
        }
    };
    l.t(pair.0, pair.1).to_owned()
}
pub(super) fn label(key: &str, path: &str, l: Locale) -> String {
    if let Ok(i) = key.parse::<usize>() {
        if path.starts_with("/labels/") && i < 4 {
            return [
                l.t("区域名称", "Region name"),
                l.t("区域描述", "Region description"),
                l.t("地区名称", "District name"),
                l.t("地区描述", "District description"),
            ][i]
                .into();
        }
        return format!("#{}", i + 1);
    }
    field_name(key, l)
}
fn text(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        s.to_owned()
    } else {
        v.to_string()
    }
}
impl Form {
    pub fn new(value: Value) -> Self {
        Self {
            value,
            ..Default::default()
        }
    }
    pub fn changed(&self, cx: &App) -> bool {
        self.modified
            || self
                .input
                .as_ref()
                .is_some_and(|e| val(&e.input, cx) != e.initial)
    }
    pub fn replace(&mut self, path: &str, v: Value) {
        if let Some(p) = self.value.pointer_mut(path)
            && *p != v
        {
            *p = v;
            self.modified = true
        }
    }
    pub fn touch(&mut self) {
        self.modified = true
    }
    pub fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
        let Some(edit) = &self.input else {
            return Ok(());
        };
        let raw = val(&edit.input, cx);
        if raw != edit.initial {
            let original = self.value.pointer(&edit.path).ok_or("field.path")?;
            let nullable = matches!(edit.path.as_str(), "/unitCost" | "/menu/position");
            let parsed = if nullable && raw.trim().is_empty() {
                Value::Null
            } else if original.is_number() || nullable {
                let number = raw
                    .trim()
                    .parse::<serde_json::Number>()
                    .map_err(|_| l.t("请输入有效数字。", "Enter a valid number."))?;
                if (original.is_i64() && !nullable || edit.path == "/menu/position")
                    && !number.is_i64()
                    || original.is_u64() && !original.is_i64() && !number.is_u64()
                {
                    return Err(l
                        .t("此字段需要整数。", "This field requires an integer.")
                        .into());
                }
                Value::Number(number)
            } else {
                Value::String(raw)
            };
            self.replace(&edit.path.clone(), parsed)
        }
        self.input = None;
        Ok(())
    }
    pub fn select(
        &mut self,
        path: String,
        w: &mut Window,
        cx: &mut Context<Studio>,
        l: Locale,
    ) -> Result<(), String> {
        self.flush(cx, l)?;
        let Some(value) = self.value.pointer(&path) else {
            return Ok(());
        };
        if value.is_array() || value.is_object() {
            self.path = path;
            self.page = 0;
            return Ok(());
        }
        let initial = if value.is_null() {
            String::new()
        } else {
            text(value)
        };
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(value.is_string())
                .default_value(initial.clone())
        });
        cx.subscribe(&input, |_, _, _: &gpui_component::input::InputEvent, cx| {
            cx.notify()
        })
        .detach();
        input.update(cx, |v, cx| v.focus(w, cx));
        self.input = Some(Edit {
            path,
            initial,
            input,
        });
        Ok(())
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub fn set_text(&self, value: &str, w: &mut Window, cx: &mut Context<Studio>) {
        self.input
            .as_ref()
            .unwrap()
            .input
            .update(cx, |input, cx| input.set_value(value.to_owned(), w, cx))
    }
    pub fn show(&self, p: Palette, cx: &Context<Studio>, get: Access, busy: bool) -> Div {
        let l = p.language;
        let mut top = row().flex_none();
        if let Some((parent, key)) = self.path.rsplit_once('/') {
            let up = parent.to_string();
            top = top
                .child(ctl(
                    "field-back",
                    l.t("返回", "Back"),
                    false,
                    cx,
                    move |s, w, cx| {
                        if s.shell.working {
                            return;
                        }
                        s.failed = get(s).select(up.clone(), w, cx, l).err();
                        cx.notify()
                    },
                ))
                .child(div().flex_1().truncate().child(label(key, parent, l)))
        }
        let data = self.value.pointer(&self.path).unwrap_or(&self.value);
        let count = data
            .as_object()
            .map(|v| v.len())
            .or_else(|| data.as_array().map(|v| v.len()))
            .unwrap_or(0);
        let number = self.page.min(count.saturating_sub(1) / 32);
        let mut list = scroll("fields");
        if count > 32 {
            top = top
                .child(muted(p, format!("{}/{}", number + 1, count.div_ceil(32))))
                .when(number > 0, |d| {
                    d.child(ctl("field-prev", "‹", false, cx, move |s, _, cx| {
                        if !s.shell.working {
                            get(s).page = number - 1;
                            cx.notify()
                        }
                    }))
                })
                .when(count > (number + 1) * 32, |d| {
                    d.child(ctl("field-next", "›", false, cx, move |s, _, cx| {
                        if !s.shell.working {
                            get(s).page = number + 1;
                            cx.notify()
                        }
                    }))
                })
        }
        let mut out = stack().flex_1().min_h_0().gap_2();
        if !self.path.is_empty() || count > 32 {
            out = out.child(top)
        }
        if let Some(edit) = &self.input {
            let name = edit
                .path
                .rsplit_once('/')
                .map(|(path, key)| label(key, path, l))
                .unwrap_or_default();
            out = out.child(
                stack()
                    .gap_1()
                    .flex_none()
                    .child(heading(name))
                    .child(
                        div()
                            .h(px(
                                if self.value.pointer(&edit.path).is_some_and(Value::is_string) {
                                    80.
                                } else {
                                    32.
                                },
                            ))
                            .child(Input::new(&edit.input).h_full().disabled(busy)),
                    )
                    .child(
                        row()
                            .child(ctl(
                                "apply-field",
                                l.t("应用", "Apply"),
                                true,
                                cx,
                                move |s, _, cx| {
                                    if !s.shell.working {
                                        s.failed = get(s).flush(cx, l).err();
                                        cx.notify()
                                    }
                                },
                            ))
                            .child(ctl(
                                "cancel-field",
                                l.t("取消", "Cancel"),
                                false,
                                cx,
                                move |s, _, cx| {
                                    if !s.shell.working {
                                        get(s).input = None;
                                        s.failed = None;
                                        cx.notify()
                                    }
                                },
                            )),
                    ),
            )
        }
        for i in number * 32..((number + 1) * 32).min(count) {
            let (key, v) = if let Some(obj) = data.as_object() {
                let (k, v) = obj.iter().nth(i).unwrap();
                (k.clone(), v)
            } else {
                (i.to_string(), &data[i])
            };
            let path = pointer(&self.path, &key);
            let name = label(&key, &self.path, l);
            if let Some(on) = v.as_bool() {
                list = list.child(
                    row()
                        .h(px(36.))
                        .flex_none()
                        .px_2()
                        .justify_between()
                        .child(div().truncate().child(name))
                        .child(Switch::new(("bool", i)).checked(on).on_click(cx.listener(
                            move |s, v: &bool, _, cx| {
                                if !s.shell.working {
                                    get(s).replace(&path, Value::Bool(*v));
                                    cx.notify()
                                }
                            },
                        ))),
                );
            } else {
                let sub = v
                    .as_object()
                    .map(|v| v.len())
                    .or_else(|| v.as_array().map(|v| v.len()));
                let shown = if let Some(n) = sub {
                    format!("{n}   ›")
                } else if v.is_null() || v == "" {
                    "—".into()
                } else {
                    text(v)
                };
                let active = self.input.as_ref().is_some_and(|e| e.path == path);
                list = list.child(
                    item(("field", i), active, cx, move |s, w, cx| {
                        if !s.shell.working {
                            s.failed = get(s).select(path.clone(), w, cx, l).err();
                            cx.notify()
                        }
                    })
                    .h(px(42.))
                    .child(
                        stack()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(name))
                            .when(sub.is_none(), |d| {
                                d.child(muted(p, shown.clone()).truncate())
                            }),
                    )
                    .when(sub.is_some(), |d| d.child(muted(p, shown))),
                )
            }
        }
        out.child(list.when(count == 0, |d| {
            d.child(muted(p, l.t("没有可编辑的字段", "No editable fields")))
        }))
    }
}
