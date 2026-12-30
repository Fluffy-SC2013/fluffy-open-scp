//! Lossless export only. No bank or package writer is exposed by the browser.
use super::*;
use std::io::Write;
pub(super) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), CommandError> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("wem"))
        || !path
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .is_some_and(|p| {
                !p.components()
                    .any(|v| v.as_os_str().eq_ignore_ascii_case("SimCityData"))
            })
    {
        return Err(support::invalid("media.output"));
    }
    let mut file = fs::File::create_new(path).map_err(support::invalid)?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(support::invalid(e));
    }
    Ok(())
}
impl Studio {
    pub(super) fn raw_wem(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(t) = self.shell.browser.audio_target() else {
            return;
        };
        let name = format!(
            "{:08X}-{:08X}.wem",
            t.tgi.instance,
            t.media_id.unwrap_or(t.tgi.instance)
        );
        let q = crate::ui::path_dialog::save(cx, &std::env::current_dir().unwrap_or_default(), Some(&name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = q.await {
                let _ = this.update(cx, |s, cx| {
                    if s.shell.browser.audio_target().as_ref() != Some(&t) {
                        return;
                    }
                    s.service(
                        cx,
                        move |a| {
                            let data = t.bytes(a)?;
                            write_new(&path, &data)?;
                            Ok(path.display().to_string())
                        },
                        |s, file, _| {
                            if let Some(m) = &mut s.shell.browser.media {
                                m.report =
                                    Some(format!("{}  {file}", s.language.t("已导出", "Exported")))
                            }
                        },
                    )
                });
            }
        })
        .detach()
    }
}
