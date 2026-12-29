//! RasterMaterialPanel.vue. Store paths rather than temporary package handles.
use super::*;
use gpui_component::Sizable;
#[derive(Clone)]
struct Atlas {
    path: String,
    key: package::TgiDto,
}
#[derive(Clone)]
struct Item {
    index: usize,
    id: u32,
    raster: Option<package::TgiDto>,
}
#[derive(Default)]
struct Index {
    atlases: Vec<Atlas>,
    atlas: Option<Atlas>,
    entries: Vec<Item>,
    selected: Option<usize>,
    busy: bool,
    scanned: bool,
}
pub(super) struct Browser {
    docs: Entity<InputState>,
    ids: Entity<InputState>,
    state: Index,
}
fn matches(id: u32, q: &str) -> bool {
    let q = q.trim();
    let q = q
        .strip_prefix("0x")
        .or_else(|| q.strip_prefix("0X"))
        .unwrap_or(q);
    q.is_empty() || format!("{id:08x}").contains(&q.to_ascii_lowercase())
}
fn material(profile: usize) -> u32 {
    if profile == 2 { 0xe5390a98 } else { 0x73684efc }
}
impl Browser {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let docs = field(w, cx, "");
        let ids = field(w, cx, "");
        for input in [&docs, &ids] {
            cx.subscribe(
                input,
                |_, _, event: &gpui_component::input::InputEvent, cx| {
                    if matches!(event, gpui_component::input::InputEvent::Change) {
                        cx.notify()
                    }
                },
            )
            .detach();
        }
        Self {
            docs,
            ids,
            state: Index::default(),
        }
    }
    pub(super) fn reset(&mut self) {
        self.state = Index::default()
    }
    pub(super) fn populate(&mut self, sources: &[Source]) {
        if self.state.scanned {
            return;
        }
        let mut seen = std::collections::BTreeSet::new();
        self.state.atlases = sources
            .iter()
            .filter(|e| e.entry_index.is_some() && seen.insert((&e.owner_path, tgi(&e.owner))))
            .map(|e| Atlas {
                path: e.owner_path.clone(),
                key: e.owner.clone(),
            })
            .collect();
    }
    fn docs(&self, cx: &App) -> Vec<&Atlas> {
        let q = val(&self.docs, cx);
        self.state
            .atlases
            .iter()
            .filter(|a| matches(a.key.instance, &q))
            .take(300)
            .collect()
    }
    fn items(&self, cx: &App) -> Vec<usize> {
        let q = val(&self.ids, cx);
        self.state
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| matches(e.id, &q).then_some(i))
            .take(300)
            .collect()
    }
}
impl Atlas {
    fn source(&self, e: &Item) -> Option<Source> {
        let tgi = e.raster.clone()?;
        Some(Source {
            owner: self.key.clone(),
            owner_path: self.path.clone(),
            path: String::new(),
            tgi,
            entry_index: Some(e.index),
            key: e.id.to_string(),
            owner_package_id: 0,
            package_id: 0,
        })
    }
}
enum Listing {
    Documents(Vec<Atlas>),
    Entries(Atlas, Vec<Item>),
}
fn scan(
    app: &Services,
    dir: String,
    profile: usize,
    atlas: Option<Atlas>,
) -> Result<Listing, CommandError> {
    scope::acquire(app, dir, false, |scope| {
        if let Some(a) = atlas {
            let file = scope
                .packages
                .iter()
                .find(|f| f.path == a.path)
                .ok_or_else(|| support::invalid("package.notFound"))?;
            let req = serde_json::from_value(json!({"packageId":file.package_id,"tgi":a.key}))
                .map_err(support::invalid)?;
            let dict = app.block_on(package::read_decal_dictionary(&app.state, req))?;
            if dict.material.as_ref().map(|m| m.instance) != Some(material(profile)) {
                return Err(support::invalid("resource.notFound"));
            }
            let items = dict
                .entries
                .into_iter()
                .filter_map(|e| {
                    Some(Item {
                        index: e.index,
                        id: e.id?.instance,
                        raster: e.raster.map(|r| package::TgiDto {
                            type_id: if r.type_id == 0 {
                                0x2f4e681c
                            } else {
                                r.type_id
                            },
                            group: r.group,
                            instance: r.instance,
                        }),
                    })
                })
                .collect();
            return Ok(Listing::Entries(a, items));
        }
        let mut docs = vec![];
        for f in &scope.packages {
            let summaries = app.block_on(service::raster_edit::list_property_documents(
                &app.state,
                f.package_id,
                "decal".into(),
            ))?;
            docs.extend(
                summaries
                    .into_iter()
                    .filter(|d| d.material_instance == Some(material(profile)))
                    .map(|d| Atlas {
                        path: f.path.clone(),
                        key: d.tgi,
                    }),
            );
        }
        Ok(Listing::Documents(docs))
    })
}
impl Studio {
    fn raster_scan_atlas(&mut self, atlas: Option<Atlas>, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let r = &mut self.shell.tools.raster;
        let Some(profile) = r.profile else { return };
        if r.browser.state.busy || profile == 0 {
            return;
        }
        if r.sources.paths.is_empty() {
            self.failed = Some(
                self.language
                    .t("请先打开资源包目录。", "Open a package directory first.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let gen_id = r.generation;
        let dir = r.sources.directory.clone();
        let ticket = r.desk.counter;
        r.browser.state.busy = true;
        let task = cx
            .background_executor()
            .spawn(async move { scan(&app, dir, profile, atlas) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let r = &mut s.shell.tools.raster;
                if r.generation != gen_id {
                    return;
                }
                let i = &mut r.browser.state;
                i.busy = false;
                match result {
                    Ok(Listing::Documents(docs)) => {
                        i.atlases = docs;
                        i.scanned = true;
                        i.atlas = None;
                        i.entries.clear();
                        i.selected = None
                    }
                    Ok(Listing::Entries(a, items)) if r.desk.counter == ticket => {
                        if let Some(art) = &mut r.desk.art {
                            if art.owner_path.as_ref() != Some(&a.path)
                                || art.style.meta["decal"]["atlas"]["tgi"] != json!(a.key)
                            {
                                art.owner_path = Some(a.path.clone());
                                art.change(|v| {
                                    v.meta["decal"]["atlas"] =
                                        json!({"name":tgi(&a.key),"tgi":a.key})
                                });
                            }
                        }
                        i.atlas = Some(a);
                        i.entries = items;
                        i.selected = None
                    }
                    Ok(_) => {}
                    Err(e) => s.failed = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn raster_read_item(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let r = &self.shell.tools.raster;
        let i = &r.browser.state;
        let (Some(a), Some(e), Some(profile), Some(app)) = (
            &i.atlas,
            i.selected.and_then(|k| i.entries.get(k)),
            r.profile,
            self.shell.services.clone(),
        ) else {
            return;
        };
        let l = self.language;
        let Some(source) = a.source(e) else {
            self.failed = Some(
                l.t(
                    "该贴花条目没有关联的 Raster。",
                    "This entry has no raster reference.",
                )
                .into(),
            );
            cx.notify();
            return;
        };
        let dir = r.sources.directory.clone();
        self.raster_replace(w, cx, move |s, w, cx| {
            s.raster_open_task(move || files::entry(&app, dir, source, profile, l), w, cx)
        })
    }
    pub(super) fn raster_dictionary(&self, p: Palette, cx: &Context<Self>) -> Div {
        let b = &self.shell.tools.raster.browser;
        let l = self.language;
        let docs = b.docs(cx);
        let state = &b.state;
        let selected = docs.iter().position(|d| {
            state
                .atlas
                .as_ref()
                .is_some_and(|a| a.path == d.path && tgi(&a.key) == tgi(&d.key))
        });
        let mut panel = stack()
            .gap_2()
            .child(ctl(
                "raster-scan-atlas",
                if state.busy {
                    l.t("正在读取…", "Reading…")
                } else {
                    l.t("扫描贴花字典", "Scan decal dictionaries")
                },
                false,
                cx,
                |s, _, cx| s.raster_scan_atlas(None, cx),
            ))
            .child(muted(p, l.t("搜索图集实例 ID", "Find atlas instance ID")))
            .child(Input::new(&b.docs).small().cleanable(true))
            .child(menu(
                "raster-atlas",
                docs.iter()
                    .map(|a| format!("0x{:08X} · {}", a.key.instance, scope::name(&a.path)))
                    .collect(),
                selected,
                l.t("选择图集", "Select atlas"),
                cx,
                |s, i, _, cx| {
                    if let Some(a) = s
                        .shell
                        .tools
                        .raster
                        .browser
                        .docs(cx)
                        .get(i)
                        .copied()
                        .cloned()
                    {
                        s.raster_scan_atlas(Some(a), cx)
                    }
                },
            ));
        if docs.is_empty() && state.scanned {
            panel = panel.child(muted(p, l.t("没有匹配的图集", "No matching atlases")))
        }
        if state.atlas.is_some() {
            let ids = b.items(cx);
            let index = ids.iter().position(|&i| Some(i) == state.selected);
            panel = panel
                .child(muted(p, l.t("搜索贴花条目 ID", "Find decal entry ID")))
                .child(Input::new(&b.ids).small().cleanable(true))
                .child(menu(
                    "raster-entry-select",
                    ids.iter()
                        .map(|&i| {
                            let e = &state.entries[i];
                            format!("{} · 0x{:08X}", e.index, e.id)
                        })
                        .collect(),
                    index,
                    l.t("选择条目", "Select entry"),
                    cx,
                    |s, i, _, cx| {
                        let b = &mut s.shell.tools.raster.browser;
                        b.state.selected = b.items(cx).get(i).copied();
                        cx.notify()
                    },
                ));
            if ids.is_empty() {
                panel = panel.child(muted(p, l.t("没有匹配的条目", "No matching entries")))
            }
            if !state.busy && index.is_some() {
                panel = panel.child(ctl(
                    "raster-load-entry",
                    l.t("载入贴花条目", "Load decal entry"),
                    false,
                    cx,
                    |s, w, cx| s.raster_read_item(w, cx),
                ))
            }
        }
        panel
    }
}
#[cfg(test)]
mod tests {
    use super::{matches, material};
    #[test]
    fn raster_dictionary_routes_profiles_and_filters_hex_ids() {
        assert_eq!(material(1), 0x73684efc);
        assert_eq!(material(2), 0xe5390a98);
        assert!(matches(0x12ab, " 0X0012Ab "));
        assert!(matches(0x12ab, "2A"));
        assert!(!matches(0x12ab, "AA"));
        assert!(matches(0x12ab, ""));
    }
}

#[cfg(test)]
mod real {
    use super::{Listing, Locale, Services, files, scan, service};
    #[test]
    #[ignore = "read-only OPENSCP_DESKTOP_GRAPHICS and adjacent packages"]
    fn raster_real_decal_dictionary() {
        let path = std::path::PathBuf::from(
            std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").expect("OPENSCP_DESKTOP_GRAPHICS"),
        );
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp/raster-tests")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(root.join("managed")).unwrap();
        let root = root.canonicalize().unwrap();
        let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
        store
            .set_workspace_config(&root.join("managed").to_string_lossy())
            .unwrap();
        drop(store);
        let svc = Services::open(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root,
        })
        .unwrap();

        let dir = path.parent().unwrap().display().to_string();
        for profile in [1, 2] {
            let Listing::Documents(list) = scan(&svc, dir.clone(), profile, None).unwrap() else {
                unreachable!()
            };
            eprintln!("profile={profile} dictionaries={}", list.len());
            let a = list.into_iter().next().expect("missing decal dictionary");
            let Listing::Entries(a, items) = scan(&svc, dir.clone(), profile, Some(a)).unwrap()
            else {
                unreachable!()
            };
            let item = items
                .iter()
                .find(|e| e.raster.is_some())
                .expect("no decal reference");
            let art = files::entry(
                &svc,
                dir.clone(),
                a.source(item).unwrap(),
                profile,
                Locale(true),
            )
            .unwrap();
            let id = if profile == 1 {
                format!("0x{:x}", item.id)
            } else {
                String::new()
            };
            eprintln!(
                "profile={profile} atlas={:08x} entries={} entry={:08x} size={:?}",
                a.key.instance,
                items.len(),
                item.id,
                art.size
            );
            assert_eq!(art.style.meta["decal"]["entryId"], id);
            assert_eq!(art.style.meta["decal"]["replaceInstance"], id);
            assert_eq!(
                art.style.meta["decal"]["atlas"]["tgi"]["instance"],
                a.key.instance
            );
            assert_eq!(art.pixels.len(), (art.size[0] * art.size[1] * 4) as usize);
            assert!(art.pixels.iter().any(|&v| v != 0));
        }
    }
}
