//! LOTM v8/v9/v10 (three-gltf.ts) and building-texture-export.ts slot map.
use super::*;
use anyhow::{Context as _, Result, ensure};
use serde_json::json;

struct Slot<'a> {
    png: [&'a [u8]; 5],
    params: &'a [u8],
    cols: u32,
}
fn read<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (a, b) = data.split_at_checked(n).context("model.truncated")?;
    *data = b;
    Ok(a)
}
fn word(data: &mut &[u8]) -> Result<u32> {
    Ok(u32::from_le_bytes(read(data, 4)?.try_into()?))
}
fn blob<'a>(data: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = word(data)? as usize;
    read(data, n)
}
fn parse(mut b: &[u8]) -> Result<Vec<Slot<'_>>> {
    ensure!(read(&mut b, 4)? == b"LOTM", "model.header");
    let version = word(&mut b)?;
    ensure!((8..=10).contains(&version), "model.version");
    let meshes = word(&mut b)? as usize;
    ensure!(meshes > 0 && meshes <= b.len() / 4, "model.meshes");
    for _ in 0..meshes {
        blob(&mut b)?;
    }
    let count = word(&mut b)? as usize;
    ensure!(count <= b.len() / 40, "model.materials");
    let mut result = Vec::new();
    for _ in 0..count {
        let mut images = [&[][..]; 9];
        for field in &mut images[..if version == 9 { 8 } else { 9 }] {
            *field = blob(&mut b)?;
        }
        let params = blob(&mut b)?;
        ensure!(params.len() % 4 == 0, "model.params");
        let cols = word(&mut b)?;
        result.push(Slot {
            png: [images[4], images[1], images[6], images[5], images[7]],
            params,
            cols,
        })
    }
    ensure!(b.len() >= meshes * 5, "model.attributes");
    Ok(result)
}
fn ready(items: &[Slot<'_>]) -> bool {
    items
        .iter()
        .any(|m| !m.png[0].is_empty() && !m.png[3].is_empty())
}
fn request(target: &package::LodModelRef) -> package::LotModelMeshesRequest {
    package::LotModelMeshesRequest {
        package_id: target.package_id,
        tgi: target.tgi.clone(),
    }
}
pub(super) fn probe(a: &Services, target: &package::LodModelRef) -> bool {
    a.block_on(package::read_lot_model_meshes(&a.state, request(target)))
        .ok()
        .is_some_and(|bytes| parse(&bytes).is_ok_and(|items| ready(&items)))
}
fn save(dir: &std::path::Path, name: &str, data: &[u8]) -> Result<()> {
    use std::borrow::Cow;
    let parts = parse(data)?;
    ensure!(ready(&parts), "model.slots");
    let mut files: Vec<(String, Cow<'_, [u8]>)> = vec![];
    let mut manifest = vec![];
    for (i, m) in parts.iter().enumerate() {
        let prefix = format!("{name}-mat{:02}", i + 1);
        let params = (!m.params.is_empty()).then(|| {
            m.params
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .collect::<Vec<_>>()
        });
        let path = format!("{prefix}-slot0-params.json");
        let payload =
            json!({"slot":0,"kind":"float4-parameter-table","paramCols":m.cols,"paramsF32":params});
        manifest.push(
            json!({"material":i,"slot":0,"file":path,"format":"json","available":params.is_some()}),
        );
        files.push((path, Cow::Owned(serde_json::to_vec_pretty(&payload)?)));
        for (j, png) in m.png.iter().copied().enumerate() {
            if png.is_empty() {
                continue;
            }
            let slot = j + 1;
            let path = format!("{prefix}-slot{slot}.png");
            manifest.push(
                json!({"material":i,"slot":slot,"file":path,"format":"png","available":true}),
            );
            files.push((path, Cow::Borrowed(png)))
        }
    }
    files.push((
        format!("{name}-texture-slots.json"),
        Cow::Owned(serde_json::to_vec_pretty(
            &json!({"version":1,"slots":manifest}),
        )?),
    ));
    ensure!(
        files.iter().all(|(file, _)| !dir.join(file).exists()),
        "export.exists"
    );
    for (file, bytes) in files {
        sections::save_new(&dir.join(file), &bytes)?;
    }
    Ok(())
}
impl Studio {
    pub(in super::super) fn export_materials(&mut self, blend: bool, cx: &mut Context<Self>) {
        let b = &self.shell.browser;
        let Some((_, t)) = b.selected() else { return };
        let Some(target) = b.deck.prop.slots.clone() else {
            return;
        };
        let name = format!("0x{:08x}", t.instance);
        if blend {
            let prompt = cx.prompt_for_new_path(
                &std::env::current_dir().unwrap_or_default(),
                Some(&format!("{name}.blend")),
            );
            cx.spawn(async move |this, cx| {
                let Ok(Ok(Some(file))) = prompt.await else {
                    return;
                };
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        move |a| {
                            if file.exists() {
                                return Err(support::invalid("export.exists"));
                            }
                            a.block_on(package::export_lot_model_blend(
                                &a.state,
                                package::ExportLotModelBlendRequest {
                                    package_id: target.package_id,
                                    tgi: target.tgi,
                                    path: file.display().to_string(),
                                    asset_name: Some(name),
                                },
                            ))
                        },
                        |s, _, _| s.saved = true,
                    )
                });
            })
            .detach();
        } else {
            let prompt = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(
                    self.language
                        .t("导出建筑贴图", "Export building textures")
                        .into(),
                ),
            });
            cx.spawn(async move |this, cx| {
                let Ok(Ok(Some(mut paths))) = prompt.await else {
                    return;
                };
                let Some(path) = paths.pop() else { return };
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        move |a| {
                            let bytes = a.block_on(package::read_lot_model_meshes(
                                &a.state,
                                request(&target),
                            ))?;
                            save(&path, &name, &bytes).map_err(support::invalid)
                        },
                        |s, _, _| s.saved = true,
                    )
                });
            })
            .detach();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{parse, ready};
    #[test]
    fn all_lotm_versions_keep_raw_tint_and_interior() {
        for v in 8u32..=10 {
            let mut b = b"LOTM".to_vec();
            for n in [v, 1, 0, 1] {
                b.extend(n.to_le_bytes())
            }
            for i in 0..if v == 9 { 8 } else { 9 } {
                b.extend([1, 0, 0, 0, i])
            }
            b.extend([0; 13]);
            let parsed = parse(&b).unwrap();
            assert_eq!(parsed[0].png.map(|v| v[0]), [4, 1, 6, 5, 7]);
            assert!(ready(&parsed));
            assert!(parse(&b[..b.len() - 1]).is_err());
        }
    }
}
