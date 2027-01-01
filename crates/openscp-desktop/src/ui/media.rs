//! Wwise source selection always travels with its storage package, TGI and
//! optional DIDX id. Structure banks need not contain any media themselves.
use super::*;
use gpui_component::{Sizable, tooltip::Tooltip};
use sc_audio::bank::{BANK_TYPE, Bank};
use service::media_tools;
use std::{fs, path::Path};
#[path = "media_player.rs"]
mod player;
#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
#[path = "media_write.rs"]
mod write;
const AUDIO: u32 = 0x0D9E_5710;
const VIDEO: u32 = 0x3768_40D7;
const PAGE: usize = 200;

/// Captured while a media package is opened on a worker. Resolving the
/// application directory and PATH during layout would block every hover.
#[derive(Clone, Copy, Default)]
pub(super) struct Codecs {
    pub(super) audio: bool,
    video: bool,
}

impl Codecs {
    pub(super) fn detect() -> Self {
        let tools = service::detect_media_tools();
        Self {
            audio: tools.vgmstream.available,
            video: tools.ffmpeg.available,
        }
    }
    pub(super) fn preview(self, kind: u32) -> bool {
        // Audio banks still expose their source tables and lossless WEM data.
        kind != VIDEO || self.video
    }
    pub(super) fn export(self, format: Format) -> bool {
        match format {
            Format::Wav => self.audio,
            Format::Mp3 | Format::Ogg | Format::Flac => self.audio && self.video,
            Format::Mp4 => self.video,
            _ => true,
        }
    }
}
pub(super) fn supported(kind: u32) -> bool {
    matches!(kind, AUDIO | BANK_TYPE | VIDEO)
}
pub(super) fn show_format(kind: u32, f: Format) -> bool {
    match f {
        Format::Raw => true,
        Format::Wav | Format::Mp3 | Format::Ogg | Format::Flac => matches!(kind, AUDIO | BANK_TYPE),
        Format::Vp6 | Format::Mp4 => kind == VIDEO,
        _ => !supported(kind),
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub package_id: u64,
    pub tgi: Tgi,
    pub media_id: Option<u32>,
}
impl Target {
    fn bytes(&self, a: &Services) -> Result<Vec<u8>, CommandError> {
        let package = a.package(self.package_id)?;
        let entry = package
            .entry(self.tgi.clone().into())
            .ok_or_else(|| support::invalid("resource.notFound"))?;
        let size = if entry.compressed {
            entry.decompressed_size as u64
        } else {
            entry.stored_len()
        };
        if size > package::RESOURCE_DECOMPRESSED_MAX {
            return Err(support::invalid("input.size"));
        }
        let data = package.read(entry).map_err(support::invalid)?;
        if self.tgi.type_id == BANK_TYPE {
            let id = self.media_id.ok_or_else(|| support::invalid("media.id"))?;
            let bank = Bank::parse(&data).map_err(support::invalid)?;
            return Ok(bank.media_bytes(id).map_err(support::invalid)?.to_vec());
        }
        Ok(data)
    }
}
struct Sound {
    id: u32,
    object: u32,
    kind: u8,
    bank: Option<String>,
    references: u32,
    state: String,
    target: Option<Target>,
    file: String,
    bytes: u64,
    candidates: usize,
}
// Same precision and binary cutoffs as AudioPreview.vue/audioSources.ts.
fn source_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / 1024.;
    let (value, unit) = if kb < 1024. {
        (kb, "KB")
    } else {
        (kb / 1024., "MB")
    };
    if value < 10. {
        format!("{:.1} {unit}", (value * 10.).round() / 10.)
    } else {
        format!("{:.0} {unit}", value.round())
    }
}
impl Sound {
    fn matches(&self, needle: &str) -> bool {
        let digits = needle.strip_prefix("0x").unwrap_or(needle);
        needle.is_empty()
            || self.file.to_lowercase().contains(needle)
            || self
                .bank
                .as_ref()
                .is_some_and(|n| n.to_lowercase().contains(needle))
            || format!("0x{:08x}", self.id).contains(needle)
            || (!digits.is_empty()
                && format!("{:x} {:08x} {}", self.id, self.object, self.id).contains(digits))
    }
    fn kind(&self, l: Locale) -> &'static str {
        match self.kind {
            11 => l.t("音乐轨", "Music track"),
            0 => l.t("媒体", "Media"),
            _ => l.t("音效", "Sound"),
        }
    }
    fn location(&self) -> String {
        self.bank.as_ref().map_or_else(
            || self.file.clone(),
            |bank| format!("{bank} · {}", self.file),
        )
    }

    fn status(&self, l: Locale) -> &'static str {
        match self.state.as_str() {
            "generated" => l.t("合成音源", "Generated"),
            "unsupported" => l.t("不支持的类型", "Unsupported"),
            "missing" => l.t("未定位", "Missing"),
            _ if self.candidates > 1 => l.t("多份来源", "Multiple matches"),
            _ if self.target.as_ref().and_then(|s| s.media_id).is_some() => l.t("内嵌", "Embedded"),
            _ => l.t("流式", "Streamed"),
        }
    }
}
pub(super) struct Panel {
    rows: Vec<Sound>,
    notes: Vec<String>,
    index: Option<usize>,
    page: usize,
    query: Option<Entity<InputState>>,
    bank: bool,
    video_bytes: u64,
    filtered: Vec<usize>,
    pending: Option<Arc<()>>,
    decode_error: Option<String>,
    player: Option<player::Player>,
    report: Option<String>,
}
impl Panel {
    fn current(&self) -> Option<&Sound> {
        self.rows.get(self.index?)
    }
    fn stop(&mut self, cx: &mut Context<Studio>) {
        if let Some(p) = self.player.take() {
            p.release(cx)
        }
    }
    fn load(a: &Services, id: u64, tgi: Tgi) -> Result<Self, CommandError> {
        let mut rows = vec![];
        let mut notes = vec![];
        let mut player = None;
        let mut video_bytes = 0;
        let bank = tgi.type_id == BANK_TYPE;
        if bank {
            let report = a.block_on(package::read_wwise_bank(
                &a.state,
                package::ReadResourceDataRequest {
                    package_id: id,
                    tgi,
                },
            ))?;
            notes = report.diagnostics;
            for src in report.sources.unwrap_or_default() {
                let loc = src.location.as_ref();
                rows.push(Sound {
                    id: src.source_id,
                    object: src.object_id,
                    kind: src.object_kind,
                    bank: loc.and_then(|l| l.bank.clone()),
                    references: src.references,
                    state: serde_json::to_value(src.state)
                        .map_err(support::invalid)?
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    file: loc.map(|l| l.package.clone()).unwrap_or_default(),
                    bytes: loc.map_or(0, |l| l.size.into()),
                    candidates: loc.map_or(0, |l| l.candidates),
                    target: loc.map(|l| Target {
                        package_id: l.package_id,
                        tgi: l.tgi.clone(),
                        media_id: l.media_id,
                    }),
                })
            }
        } else {
            let package = a.package(id)?;
            let entry = package
                .entry(tgi.clone().into())
                .ok_or_else(|| support::invalid("resource.notFound"))?;
            let bytes = if entry.compressed {
                entry.decompressed_size.into()
            } else {
                entry.stored_len()
            };
            let source = tgi.instance;
            let target = Target {
                package_id: id,
                tgi,
                media_id: None,
            };
            if target.tgi.type_id == VIDEO {
                video_bytes = bytes;
                player = Some(player::video(a, &target)?);
            } else {
                rows.push(Sound {
                    id: source,
                    object: 0,
                    kind: 0,
                    bank: None,
                    references: 1,
                    state: "ready".into(),
                    file: package
                        .path()
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    bytes,
                    candidates: 1,
                    target: Some(target),
                })
            }
        }
        let index = rows.iter().position(|r| r.target.is_some());
        Ok(Self {
            bank,
            video_bytes,
            filtered: (0..rows.len()).collect(),
            rows,
            index,
            notes,
            player,
            page: 0,
            query: None,
            pending: None,
            decode_error: None,
            report: None,
        })
    }
    pub(super) fn release(mut self, cx: &mut Context<Studio>) {
        self.stop(cx)
    }
    fn filter(&mut self, query: &str) {
        let query = query.trim().to_lowercase();
        self.page = 0;
        self.filtered = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.matches(&query).then_some(i))
            .collect();
    }

    pub(super) fn display(&self, p: Palette, codecs: Codecs, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let video = !self.bank && self.rows.is_empty();
        let available = if video { codecs.video } else { codecs.audio };
        let tool = if !available {
            l.t("工具未安装", "Tool missing")
        } else if video {
            "FFmpeg"
        } else {
            "vgmstream"
        };
        let mut body = stack().flex_1().gap(px(8.)).p(px(8.)).child(
            row()
                .flex_none()
                .min_h(px(28.))
                .px(px(9.))
                .py(px(5.))
                .bg(rgb(p.surface))
                .rounded(px(3.))
                .border_1()
                .border_color(rgb(p.line))
                .child(
                    Icon::default()
                        .path(if video {
                            "lucide/Film.svg"
                        } else {
                            "lucide/Volume2.svg"
                        })
                        .size(px(15.)),
                )
                .child(div().text_size(px(12.)).flex_1().child(if video {
                    l.t("视频预览", "Video preview")
                } else {
                    l.t("音频预览", "Audio preview")
                }))
                .child(muted(p, tool).text_color(rgb(if available { p.brand } else { p.danger }))),
        );
        if self.bank {
            let count = self.filtered.len();
            let pages = count.div_ceil(PAGE).max(1);
            let at = self.page.min(pages - 1);
            let mut top = row().flex_none().gap(px(6.)).child(
                muted(
                    p,
                    format!("{} {}", self.rows.len(), l.t("个音源", "sources")),
                )
                .flex_none(),
            );
            if self.rows.len() > 8
                && let Some(query) = &self.query
            {
                top = top.child(
                    div()
                        .id("audio-search")
                        .flex_1()
                        .min_w_0()
                        .tooltip(move |w, cx| {
                            Tooltip::new(l.t(
                                "筛选音源（ID、Bank 或包名）",
                                "Filter sources (ID, bank or package)",
                            )).rounded(crate::ui::control_radius())
                            .build(w, cx)
                        })
                        .child(
                            Input::new(query)
                                .prefix(Icon::new(IconName::Search))
                                .small()
                                .cleanable(true),
                        ),
                );
            }
            if at > 0 {
                top = top.child(ctl("source-prev", "‹", false, cx, move |s, _, cx| {
                    if let Some(m) = &mut s.shell.browser.media {
                        m.page = at - 1;
                        cx.notify()
                    }
                }))
            }
            if pages > 1 {
                top = top.child(muted(p, format!("{} / {pages}", at + 1)).flex_none())
            }
            if at + 1 < pages {
                top = top.child(ctl("source-next", "›", false, cx, move |s, _, cx| {
                    if let Some(m) = &mut s.shell.browser.media {
                        m.page = at + 1;
                        cx.notify()
                    }
                }))
            }
            body = body.child(top);
            if count == 0 {
                let message = if self.rows.is_empty() {
                    l.t(
                        "此 SoundBank 中没有音源。",
                        "This SoundBank contains no sources.",
                    )
                } else {
                    l.t("没有匹配的音源", "No matching sources")
                };
                body = body.child(muted(p, message));
            } else {
                let owner = cx.weak_entity();
                let list = uniform_list(
                    ("audio-sources", at),
                    count.saturating_sub(at * PAGE).min(PAGE),
                    move |range, _, cx| {
                        let Some(entity) = owner.upgrade() else {
                            return vec![];
                        };
                        let Some(m) = entity.read(cx).shell.browser.media.as_ref() else {
                            return vec![];
                        };
                        range
                            .filter_map(|i| {
                                let index = *m.filtered.get(i + at * PAGE)?;
                                let sound = m.rows.get(index)?;
                                let active = m.index == Some(index);
                                let available = sound.target.is_some();
                                let mut line = row()
                                    .id(("wwise-source", index))
                                    .debug_selector(move || format!("audio-row-{index}"))
                                    .h(px(44.))
                                    .w_full()
                                    .px(px(7.))
                                    .gap(px(6.))
                                    .text_size(px(12.))
                                    .border_b_1()
                                    .border_color(rgb(p.line))
                                    .when(active, |d| d.bg(rgb(p.active)).text_color(rgb(p.brand)))
                                    .child(
                                        stack()
                                            .flex_1()
                                            .child(
                                                row()
                                                    .child(
                                                        div()
                                                            .font_family("Consolas")
                                                            .flex_none()
                                                            .child(format!("0x{:08x}", sound.id)),
                                                    )
                                                    .child(muted(p, sound.kind(l)).flex_none())
                                                    .child(
                                                        muted(p, sound.status(l))
                                                            .min_w_0()
                                                            .flex_1()
                                                            .truncate(),
                                                    ),
                                            )
                                            .when(available, |d| {
                                                d.child(
                                                    muted(p, sound.location())
                                                        .w_full()
                                                        .truncate()
                                                        .debug_selector(move || {
                                                            format!("audio-track-location-{index}")
                                                        }),
                                                )
                                            }),
                                    );
                                if available {
                                    let owner = owner.clone();
                                    let hint = format!(
                                        "{} · {} {} · {} {}",
                                        sound.location(),
                                        sound.references,
                                        l.t("个引用", "references"),
                                        sound.candidates,
                                        l.t("份来源", "matches")
                                    );
                                    line = line
                                        .cursor_pointer().map(crate::ui::pressable)
                                        .hover(move |d| d.bg(rgb(p.hover)))
                                        .child(muted(p, source_size(sound.bytes)).flex_none())
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(hint.clone()).rounded(crate::ui::control_radius()).build(w, cx)
                                        })
                                        .on_click(move |_, _, cx| {
                                            let _ =
                                                owner.update(cx, |s, cx| s.choose_sound(index, cx));
                                        });
                                }
                                Some(line)
                            })
                            .collect()
                    },
                )
                .w_full()
                .flex_1()
                .min_h(px(46.))
                .max_h(px(320.))
                .debug_selector(|| "audio-source-list".into())
                .rounded(px(3.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.surface));
                body = body.child(list);
            }
        }
        if let Some(v) = &self.player {
            body = body.child(v.display(p, cx));
            if let Some(meta) = v.video_meta(l) {
                body = body.child(
                    muted(
                        p,
                        format!(
                            "{meta}  ·  {} B",
                            workspace::number(self.video_bytes as usize)
                        ),
                    )
                    .w_full()
                    .flex_none(),
                )
            }
        }
        if self.pending.is_some() {
            body = body.child(muted(p, l.t("正在加载音源…", "Loading audio…")))
        }
        if let Some(error) = &self.decode_error {
            body = body.child(crate::ui::feedback::banner(p, &error))
        }
        if let Some(current) = self.current() {
            let mut actions = row().flex_wrap().flex_none();
            if let Some(target) = &current.target {
                // A percentage max-width in a wrapping flex row can give the
                // filename a zero-width text layout, collapsing the source list.
                // Give each line its own width before asking GPUI to shape text.
                let location = current.location();
                let extra = if self.bank {
                    format!("0x{:08X} × {}", current.id, current.references)
                } else {
                    source_size(current.bytes)
                };
                let name = row()
                    .id("audio-source-name")
                    .debug_selector(|| "audio-source-name".into())
                    .w_full()
                    .flex_none()
                    .h(px(18.))
                    .overflow_hidden()
                    .child(
                        muted(p, location.clone())
                            .flex_none()
                            .whitespace_nowrap()
                            .debug_selector(|| "audio-source-text".into()),
                    )
                    .tooltip(move |w, cx| Tooltip::new(location.clone()).rounded(crate::ui::control_radius()).build(w, cx));
                let identity = row()
                    .w_full()
                    .flex_none()
                    .h(px(18.))
                    .font_family("Consolas")
                    .whitespace_nowrap()
                    .child(
                        muted(p, key(&target.tgi))
                            .text_size(px(11.))
                            .flex_none()
                            .debug_selector(|| "audio-source-key".into()),
                    )
                    .child(
                        muted(p, extra)
                            .text_size(px(11.))
                            .flex_none()
                            .debug_selector(|| "audio-source-extra".into()),
                    );
                body = body.child(stack().w_full().flex_none().child(name).child(identity));
                if self.player.is_none() && self.pending.is_none() && codecs.audio {
                    actions = actions.child(ctl(
                        "audio-preview",
                        l.t("加载试听", "Load audio"),
                        true,
                        cx,
                        |s, _, cx| s.decode_sound(cx),
                    ))
                }
                actions = actions.child(
                    ctl(
                        "audio-wem",
                        l.t("导出 WEM", "Export WEM"),
                        false,
                        cx,
                        |s, _, cx| s.raw_wem(cx),
                    )
                    .debug_selector(|| "audio-wem".into()),
                );
            } else {
                actions = actions.child(muted(p, current.status(l)))
            }
            body = body.child(actions);
        } else if self.player.is_none() && codecs.audio {
            body = body.child(muted(
                p,
                l.t("没有可播放的音源。", "No playable audio source."),
            ))
        }
        if let Some(report) = &self.report {
            body = body.child(muted(p, report.clone()))
        }
        for note in self.notes.iter().take(2) {
            body = body.child(muted(p, note.clone()).w_full().flex_none())
        }
        body
    }
}
impl Browser {
    fn audio_target(&self) -> Option<Target> {
        self.media.as_ref()?.current()?.target.clone()
    }
    pub(super) fn export_target(&self, f: Format) -> Option<Target> {
        let (package_id, tgi) = self.selected()?;
        if tgi.type_id == BANK_TYPE
            && matches!(f, Format::Wav | Format::Mp3 | Format::Flac | Format::Ogg)
        {
            return self.audio_target();
        }
        Some(Target {
            package_id,
            tgi,
            media_id: None,
        })
    }
}
impl Studio {
    pub(in crate::ui::shell) fn open_media(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some((id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        if !supported(tgi.type_id) || self.shell.working {
            return;
        }
        let query = field(w, cx, "");
        cx.subscribe(
            &query,
            |s, q, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change)
                    && let Some(m) = &mut s.shell.browser.media
                    && m.query.as_ref() == Some(&q)
                {
                    m.filter(&val(&q, cx));
                    cx.notify()
                }
            },
        )
        .detach();
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let b = &mut self.shell.browser;
        let generation = b.deck.generation;
        b.deck.busy = true;
        b.deck.error = None;
        cx.notify();
        let job = cx
            .background_executor()
            .spawn(async move { Panel::load(&app, id, tgi) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                if b.deck.generation != generation {
                    return;
                }
                b.deck.busy = false;
                match result {
                    Ok(mut panel) => {
                        if let Some(player) = &mut panel.player {
                            if let Err(e) = player.open() {
                                b.deck.error = Some(error_text(e));
                                cx.notify();
                                return;
                            }
                            player.attach(cx);
                        }
                        panel.query = Some(query);
                        let load = b.workspace.codecs.audio && panel.index.is_some();
                        b.media = Some(panel);
                        if load {
                            s.decode_sound(cx)
                        }
                    }
                    Err(e) => b.deck.error = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach()
    }

    fn choose_sound(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let b = &mut self.shell.browser;
        let Some(m) = b.media.as_mut() else { return };
        if m.index == Some(index) || m.rows.get(index).is_none_or(|r| r.target.is_none()) {
            return;
        }
        m.stop(cx);
        m.index = Some(index);
        m.pending = None;
        m.decode_error = None;
        m.report = None;
        if b.workspace.codecs.audio {
            self.decode_sound(cx)
        }
        cx.notify()
    }

    fn decode_sound(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let Some(target) = self.shell.browser.audio_target() else {
            return;
        };
        let Some(m) = &mut self.shell.browser.media else {
            return;
        };
        let ticket = Arc::new(());
        let guard = Arc::downgrade(&ticket);
        m.pending = Some(ticket);
        m.decode_error = None;
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            if guard.strong_count() == 0 {
                return None;
            }
            let result = player::audio(&app, &target);
            Some((guard, result))
        });
        cx.spawn(async move |this, cx| {
            let Some((guard, result)) = job.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                if guard.strong_count() == 0 {
                    return;
                }
                let Some(m) = &mut s.shell.browser.media else {
                    return;
                };
                m.pending = None;
                match result.and_then(|mut prepared| {
                    prepared.open()?;
                    Ok(prepared)
                }) {
                    Ok(mut prepared) => {
                        prepared.attach(cx);
                        m.stop(cx);
                        m.player = Some(prepared)
                    }
                    Err(e) => m.decode_error = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
    }
}
/// A unique per-preview folder in application data. A decoder holds the last
/// lease while prefetching, even when the user navigates away mid-frame.
struct Scratch(PathBuf);
impl Scratch {
    fn new(a: &Services) -> Result<Arc<Self>, CommandError> {
        Self::in_root(&a.handle().path().local)
    }
    fn in_root(root: &Path) -> Result<Arc<Self>, CommandError> {
        let base = root.join("media-preview");
        fs::create_dir_all(&base).map_err(support::invalid)?;
        let path = base.join(uuid::Uuid::new_v4().simple().to_string());
        fs::create_dir(&path).map_err(support::invalid)?;
        Ok(Arc::new(Self(path)))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        // No recursive deletion. Only remove files created by our media operations.
        for name in ["source.wem", "source.vp6", "preview.wav"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod source_rows {
    use super::{Sound, source_size};

    #[test]
    fn audio_source_filter_matches_unpadded_ids_companion_banks_and_package_names() {
        let row = Sound {
            id: 0x77,
            object: 0x2234,
            kind: 11,
            bank: Some("Residential.bnk".into()),
            references: 3,
            state: "missing".into(),
            target: None,
            file: "SimCity_Audio_Streams.package".into(),
            bytes: 0,
            candidates: 0,
        };
        assert!(row.matches("0x77"));
        assert!(row.matches("0x00000077"));
        assert!(row.matches("residential"));
        assert!(row.matches("streams.package"));
        assert!(row.matches("0x2234"));
        assert!(!row.matches("subway"));
        assert_eq!(
            row.location(),
            "Residential.bnk · SimCity_Audio_Streams.package"
        );
        for (bytes, expected) in [
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (10752, "11 KB"),
            (1048576, "1.0 MB"),
        ] {
            assert_eq!(source_size(bytes), expected)
        }
    }
}
