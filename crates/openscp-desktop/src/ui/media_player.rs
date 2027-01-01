//! Native transport shared by source audio and VP60 video.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
#[path = "media_video.rs"]
mod stream;
use stream::{Decoder, Movie, Video};
fn frame(im: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(im)]))
}
struct Wave {
    alias: String,
    peaks: Vec<f32>,
    duration: usize,
    position: usize,
    opened: bool,
}
impl Wave {
    fn command(&self, command: &str) -> Result<String, CommandError> {
        #[cfg(windows)]
        {
            use windows::{Win32::Media::Multimedia::mciSendStringW, core::PCWSTR};
            let cmd: Vec<u16> = command
                .replace("$id", &self.alias)
                .encode_utf16()
                .chain([0])
                .collect();
            let mut response = [0u16; 96];
            // The command is NUL terminated and both buffers live until the synchronous call returns.
            let rc = unsafe { mciSendStringW(PCWSTR(cmd.as_ptr()), Some(&mut response), None) };
            if rc != 0 {
                return Err(support::invalid(format!("Windows MCI · {rc}")));
            }
            let len = response
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(response.len());
            Ok(String::from_utf16_lossy(&response[..len]))
        }
        #[cfg(not(windows))]
        {
            let _ = command;
            Err(support::invalid("audio.platform"))
        }
    }
    fn seek(&mut self, position: usize, playing: bool) -> Result<(), CommandError> {
        let next = position.min(self.duration);
        self.command(&format!("seek $id to {next}"))?;
        self.position = next;
        if playing {
            self.command("play $id")?;
        }
        Ok(())
    }
}
impl Drop for Wave {
    fn drop(&mut self) {
        if self.opened {
            let _ = self.command("close $id");
        }
    }
}
fn peaks(path: &Path) -> Result<Vec<f32>, CommandError> {
    use std::io::{Read, Seek, SeekFrom};
    let mut reader = fs::File::open(path).map_err(support::invalid)?;
    let len = reader.metadata().map_err(support::invalid)?.len();
    let mut header = [0; 12];
    reader.read_exact(&mut header).map_err(support::invalid)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return Err(support::invalid("audio.wav"));
    }
    let mut offset = 12;
    let mut block = [0u8; 8];
    while offset + 8 <= len {
        reader
            .seek(SeekFrom::Start(offset))
            .map_err(support::invalid)?;
        reader.read_exact(&mut block).map_err(support::invalid)?;
        let size = u32::from_le_bytes(block[4..].try_into().unwrap()) as u64;
        offset += 8;
        if offset + size > len {
            break;
        }
        if &block[..4] == b"data" && size > 1 {
            let mut samples = [0; 1024];
            let step = (size / 64).max(2) & !1;
            return (0..64)
                .map(|index| {
                    let start = index * step;
                    if start >= size {
                        return Ok(0.);
                    }
                    let n = step.min(size - start).min(samples.len() as u64) as usize;
                    reader
                        .seek(SeekFrom::Start(offset + start))
                        .map_err(support::invalid)?;
                    reader
                        .read_exact(&mut samples[..n])
                        .map_err(support::invalid)?;
                    Ok(samples[..n]
                        .chunks_exact(2)
                        .map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs())
                        .max()
                        .unwrap_or(0) as f32
                        / 32768.)
                })
                .collect();
        }
        offset += size + size % 2;
    }
    Err(support::invalid("audio.wav"))
}
pub(super) fn decode_audio(scratch: &Scratch) -> Result<Vec<f32>, CommandError> {
    decode_track(scratch, "source.wem")
}
fn decode_track(scratch: &Scratch, source: &str) -> Result<Vec<f32>, CommandError> {
    let tool = service::detect_media_tools()
        .vgmstream
        .path
        .ok_or_else(|| support::invalid("tool_missing · vgmstream-cli"))?;
    let output = scratch.0.join("preview.wav");
    media_tools::run(
        "vgmstream",
        Path::new(&tool),
        &[
            "-o".into(),
            output.as_os_str().to_owned(),
            scratch.0.join(source).into(),
        ],
    )
    .map_err(support::invalid)?;
    peaks(&output)
}
enum Kind {
    Wave(Wave),
    Video(Video),
}
pub(super) struct Player {
    kind: Kind,
    scratch: Arc<Scratch>,
    playing: bool,
    playing_token: u64,
    seek_id: u64,
    slider: Option<Entity<SliderState>>,
}
impl Player {
    fn new(kind: Kind, scratch: Arc<Scratch>) -> Self {
        Self {
            kind,
            scratch,
            playing: false,
            playing_token: 0,
            seek_id: 0,
            slider: None,
        }
    }
    fn times(&self) -> (usize, usize) {
        match &self.kind {
            Kind::Wave(w) => (w.position, w.duration),
            Kind::Video(v) => (v.position, v.movie.duration()),
        }
    }
    pub(super) fn attach(&mut self, cx: &mut Context<Studio>) {
        let duration = self.times().1;
        let slider = cx.new(|_| SliderState::new().min(0.).max(duration as f32).step(100.));
        cx.subscribe(
            &slider,
            |s, slider, SliderEvent::Change(ms): &SliderEvent, cx| {
                s.control_media(cx, |p, cx| {
                    if p.slider.as_ref() == Some(&slider) {
                        p.seek(ms.start().round() as usize, cx)?;
                    }
                    Ok(())
                });
            },
        )
        .detach();
        self.slider = Some(slider);
    }
    fn sync(&self, cx: &mut Context<Studio>) {
        let pos = self.times().0;
        if let Some(slider) = &self.slider {
            slider.update(cx, |s, cx| s.sync_value(pos as f32, cx));
        }
    }
    pub(super) fn release(self, cx: &mut Context<Studio>) {
        if let Kind::Video(v) = self.kind {
            cx.defer(move |cx| cx.drop_image(v.image, None));
        }
    }
    fn seek(&mut self, pos: usize, cx: &mut Context<Studio>) -> Result<(), CommandError> {
        let Kind::Video(v) = &mut self.kind else {
            if let Kind::Wave(w) = &mut self.kind {
                w.seek(pos, self.playing)?;
            }
            return Ok(());
        };
        self.seek_id = self.seek_id.wrapping_add(1);
        self.playing_token = self.playing_token.wrapping_add(1);
        let request = self.seek_id;
        v.silence();
        v.position = pos.min(v.movie.duration());
        v.pending = true;
        v.decoder = None;
        let start = v.movie.at(v.position);
        let movie = v.movie.clone();
        let weak = Arc::downgrade(&self.scratch);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(70))
                .await;
            let Ok(Some(dir)) = this.update(cx, |s, _| {
                current(s)
                    .filter(|p| p.seek_id == request && weak.as_ptr() == Arc::as_ptr(&p.scratch))
                    .map(|p| p.scratch.clone())
            }) else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { Decoder::start(dir, &movie, start) })
                .await;
            let _ = this.update(cx, |s, cx| {
                let on_page = s.shell.page == Page::Packages;
                s.control_media(cx, |p, cx| {
                    if p.seek_id != request || weak.as_ptr() != Arc::as_ptr(&p.scratch) {
                        return Ok(());
                    }
                    let Kind::Video(v) = &mut p.kind else {
                        return Ok(());
                    };
                    v.pending = false;
                    let resume = p.playing && on_page;
                    p.playing = false;
                    let (decoder, pic) = result?;
                    v.decoder = Some(decoder);
                    v.show(pic, cx);
                    v.index = start;
                    if resume && v.position < v.movie.duration() {
                        v.start_clock()?;
                        p.playing = true;
                        p.run(cx);
                    }
                    p.sync(cx);
                    Ok(())
                })
            });
        })
        .detach();
        Ok(())
    }
    fn set_playing(&mut self, state: bool, cx: &mut Context<Studio>) -> Result<(), CommandError> {
        if self.playing == state {
            return Ok(());
        }
        self.playing_token = self.playing_token.wrapping_add(1);
        match &mut self.kind {
            Kind::Wave(w) => {
                if state {
                    if w.position >= w.duration {
                        w.seek(0, false)?;
                    }
                    w.command("play $id")?;
                } else {
                    w.command("pause $id")?;
                }
            }
            Kind::Video(v) => {
                if v.pending {
                    self.playing = state;
                    return Ok(());
                }
                if state && (v.position >= v.movie.duration() || v.decoder.is_none()) {
                    self.playing = true;
                    return self.seek(0, cx);
                }
                if state {
                    v.start_clock()?;
                } else {
                    v.silence();
                }
            }
        }
        self.playing = state;
        if state {
            self.run(cx);
        }
        Ok(())
    }
    fn tick(&mut self, cx: &mut Context<Studio>) -> Result<bool, CommandError> {
        match &mut self.kind {
            Kind::Video(v) => {
                let previous = v.index;
                self.playing = v.tick(cx)?;
                // A timer can fire just before a frame boundary, or the decoder
                // may still be filling the queue. Don't invalidate the entire
                // browser (including the seek thumb) for a duplicate frame.
                if self.playing && previous == v.index {
                    return Ok(false);
                }
            }
            Kind::Wave(w) => {
                w.position = w
                    .command("status $id position")?
                    .parse()
                    .map_err(support::invalid)?;
                if w.command("status $id mode")? == "stopped" {
                    self.playing = false;
                    w.position = w.duration;
                }
            }
        }
        self.sync(cx);
        Ok(true)
    }
    fn delay(&self) -> Duration {
        match &self.kind {
            Kind::Video(v) => v.delay(),
            Kind::Wave(_) => Duration::from_millis(100),
        }
    }
    fn run(&self, cx: &mut Context<Studio>) {
        let token = self.playing_token;
        let weak = Arc::downgrade(&self.scratch);
        let mut wait = self.delay();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(wait).await;
                let Ok(Some(next)) = this.update(cx, |s, cx| {
                    let active = s.shell.page == Page::Packages;
                    let p = current(s)?;
                    if !p.playing
                        || p.playing_token != token
                        || weak.as_ptr() != Arc::as_ptr(&p.scratch)
                    {
                        return None;
                    }
                    let result = if active {
                        p.tick(cx)
                    } else {
                        p.set_playing(false, cx).map(|_| true)
                    };
                    if !matches!(result, Ok(false)) {
                        cx.notify();
                    }
                    if let Err(err) = result {
                        if let Kind::Video(v) = &p.kind {
                            v.silence();
                        }
                        p.playing = false;
                        s.failed = Some(error_text(err));
                        return None;
                    }
                    p.playing.then(|| p.delay())
                }) else {
                    break;
                };
                wait = next;
            }
        })
        .detach();
    }
    pub(super) fn video_meta(&self, l: Locale) -> Option<String> {
        let Kind::Video(v) = &self.kind else {
            return None;
        };
        let sound = if v.movie.sound && v.audio.is_none() {
            l.t(" · 音轨不可用", " · Audio unavailable")
        } else {
            ""
        };
        Some(format!(
            "EA VP60  ·  {} × {}  ·  {:.2} fps{}",
            v.movie.width, v.movie.height, v.movie.rate, sound
        ))
    }
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let (pos, duration) = self.times();
        let mut body = stack().flex_none().gap(px(8.));
        let mut volume = None;
        match &self.kind {
            Kind::Video(v) => {
                let image = v.image.clone();
                let viewport = div()
                    .id("media-video-viewport")
                    .debug_selector(|| "media-video-viewport".into())
                    .w_full()
                    .min_h(px(120.))
                    .max_h(px(420.))
                    .flex_1()
                    .min_w_0()
                    .bg(rgb(0x090b0f))
                    .rounded(px(3.))
                    .overflow_hidden()
                    .cursor_pointer().map(crate::ui::pressable)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.control_media(cx, |p, cx| p.set_playing(!p.playing, cx))
                    }))
                    .child(img(image).size_full().object_fit(ObjectFit::Contain));
                body = body.flex_1().min_h_0().max_h(px(476.)).child(viewport);
                if v.audio.is_some() {
                    volume = Some(v.muted);
                }
            }
            Kind::Wave(w) => {
                body = body.child(
                    div()
                        .h(px(62.))
                        .w_full()
                        .bg(rgb(p.bg))
                        .rounded(px(3.))
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .px_2()
                        .children(w.peaks.iter().enumerate().map(|(i, peak)| {
                            let ms = w.duration * i / w.peaks.len();
                            div()
                                .id(("wave", i))
                                .flex_1()
                                .h_full()
                                .flex()
                                .items_center()
                                .cursor_pointer().map(crate::ui::pressable)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.control_media(cx, |player, cx| player.seek(ms, cx))
                                }))
                                .child(
                                    div().w_full().h(px(2. + peak * 54.)).bg(rgb(if ms <= pos {
                                        p.brand
                                    } else {
                                        p.muted
                                    })),
                                )
                        })),
                );
            }
        }
        let mut bar = row()
            .w_full()
            .flex_none()
            .gap(px(9.))
            .px(px(10.))
            .py(px(7.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(3.))
            .child(
                media_button(
                    "media-play",
                    if self.playing { "Pause" } else { "Play" },
                    if self.playing {
                        l.t("暂停", "Pause")
                    } else {
                        l.t("播放", "Play")
                    },
                    p,
                    cx,
                    |s, _, cx| s.control_media(cx, |p, cx| p.set_playing(!p.playing, cx)),
                )
                .debug_selector(|| "media-play".into())
                .bg(rgb(p.active)),
            )
            .child(muted(p, clock(pos)).flex_none().font_family("Consolas"));
        if let Some(slider) = &self.slider {
            bar = bar.child(
                div()
                    .min_w_0()
                    .flex_1()
                    .debug_selector(|| "media-seek".into())
                    .child(Slider::new(slider)),
            );
        }
        bar = bar.child(
            muted(p, clock(duration))
                .flex_none()
                .font_family("Consolas"),
        );
        if let Some(muted) = volume {
            bar = bar.child(
                media_button(
                    "video-volume",
                    if muted { "VolumeX" } else { "Volume2" },
                    if muted {
                        l.t("取消静音", "Unmute")
                    } else {
                        l.t("静音", "Mute")
                    },
                    p,
                    cx,
                    |s, _, cx| {
                        s.control_media(cx, |p, _| {
                            if let Kind::Video(v) = &mut p.kind {
                                if v.muted {
                                    if p.playing
                                        && !v.pending
                                        && let Some(w) = &mut v.audio
                                    {
                                        w.seek(v.position, true)?;
                                    }
                                } else {
                                    v.silence();
                                }
                                v.muted = !v.muted;
                            }
                            Ok(())
                        })
                    },
                )
                .debug_selector(|| "video-volume".into()),
            );
        }
        body.child(bar)
    }
}

fn blank_wave(peaks: Vec<f32>) -> Wave {
    Wave {
        alias: format!("osc{:.16}", uuid::Uuid::new_v4().simple().to_string()),
        peaks,
        position: 0,
        duration: 0,
        opened: false,
    }
}
impl Wave {
    fn open(&mut self, scratch: &Scratch) -> Result<(), CommandError> {
        let path = scratch.0.join("preview.wav");
        self.command(&format!(
            "open \"{}\" type waveaudio alias $id",
            path.display()
        ))?;
        self.opened = true;
        self.command("set $id time format milliseconds")?;
        self.duration = self
            .command("status $id length")?
            .parse()
            .map_err(support::invalid)?;
        Ok(())
    }
}
pub(super) fn video(a: &Services, target: &Target) -> Result<Player, CommandError> {
    let scratch = Scratch::new(a)?;
    let bytes = target.bytes(a)?;
    let movie = Arc::new(Movie::parse(&bytes)?);
    fs::write(scratch.0.join("source.vp6"), &bytes).map_err(support::invalid)?;
    drop(bytes);
    let (decoder, pic) = Decoder::start(scratch.clone(), &movie, 0)?;
    let audio = if movie.sound && decode_track(&scratch, "source.vp6").is_ok() {
        Some(blank_wave(Vec::new()))
    } else {
        None
    };
    let video = Video {
        movie,
        decoder: Some(decoder),
        image: frame(pic),
        audio,
        muted: false,
        position: 0,
        index: 0,
        pending: false,
        base: 0,
        clock: std::time::Instant::now(),
    };
    Ok(Player::new(Kind::Video(video), scratch))
}
pub(super) fn audio(a: &Services, target: &Target) -> Result<Player, CommandError> {
    let scratch = Scratch::new(a)?;
    fs::write(scratch.0.join("source.wem"), target.bytes(a)?).map_err(support::invalid)?;
    let peaks = decode_audio(&scratch)?;
    Ok(Player::new(Kind::Wave(blank_wave(peaks)), scratch))
}
impl Player {
    pub(super) fn open(&mut self) -> Result<(), CommandError> {
        match &mut self.kind {
            Kind::Wave(w) => w.open(&self.scratch),
            Kind::Video(v) => {
                if let Some(w) = &mut v.audio
                    && w.open(&self.scratch).is_err()
                {
                    v.audio = None;
                }
                Ok(())
            }
        }
    }
}

fn media_button(
    id: &'static str,
    icon: &'static str,
    tip: &'static str,
    p: Palette,
    cx: &Context<Studio>,
    action: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .size(px(28.))
        .flex_none()
        .justify_center()
        .rounded(px(3.))
        .bg(rgb(p.active))
        .border_1()
        .border_color(rgb(p.line))
        .text_color(rgb(p.ink))
        .cursor_pointer().map(crate::ui::pressable)
        .child(
            Icon::default()
                .path(format!("lucide/{icon}.svg"))
                .size(px(15.)),
        )
        .hover(move |d| d.bg(rgb(p.primary)).text_color(rgb(0xffffff)))
        .tooltip(move |w, cx| Tooltip::new(tip).rounded(crate::ui::control_radius()).build(w, cx))
        .on_click(cx.listener(move |s, _, w, cx| action(s, w, cx)))
}
fn clock(ms: usize) -> String {
    format!("{}:{:02}", ms / 60000, (ms / 1000) % 60)
}
fn current(s: &mut Studio) -> Option<&mut Player> {
    s.shell.browser.media.as_mut()?.player.as_mut()
}
impl Studio {
    fn control_media(
        &mut self,
        cx: &mut Context<Self>,
        op: impl FnOnce(&mut Player, &mut Context<Studio>) -> Result<(), CommandError>,
    ) {
        if let Some(player) = current(self) {
            self.failed = op(player, cx).err().map(error_text);
            cx.notify()
        }
    }
}

#[cfg(test)]
pub(super) fn test_clip(folder: Arc<Scratch>) {
    let movie = Movie::synthetic(96, 64, 44, 20.);
    let (stream, first) = Decoder::start(folder.clone(), &movie, 0).unwrap();
    assert_eq!(first.dimensions(), (96, 64));
    assert!(first.get_pixel(30, 30)[0] > 235);
    assert_eq!(std::iter::from_fn(|| stream.next_wait()).count(), 43);
    let (stream, _) = Decoder::start(folder, &movie, 40).unwrap();
    assert_eq!(std::iter::from_fn(|| stream.next_wait()).count(), 3);
}
#[cfg(test)]
mod tests {
    #[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    use super::{
        Arc, Codecs, Kind, Panel, Player, RgbaImage, VIDEO, Video, blank_wave, current, frame, px,
    };
    use super::{Decoder, Movie, PathBuf, Scratch, decode_track, fs};
    #[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    #[test]
    fn video_controls_fit_the_preview_and_mute_without_starting_playback() {
        use crate::ui::shell::packages::headless::{fixture, select};
        use gpui::TestAppContext;
        let mut app = TestAppContext::single();
        let (view, cx) = fixture(&mut app);
        select(&view, cx, VIDEO, 64, false);
        let scratch = Scratch::in_root(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/source-readonly-20261230"),
        )
        .unwrap();
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                b.hex = None;
                b.workspace.preview_mode = true;
                b.workspace.codecs = Codecs {
                    video: true,
                    audio: true,
                };
                let v = Video {
                    movie: Arc::new(Movie::synthetic(96, 64, 44, 20.)),
                    decoder: None,
                    image: frame(RgbaImage::new(96, 64)),
                    audio: Some(blank_wave(vec![])),
                    muted: true,
                    position: 0,
                    index: 0,
                    pending: false,
                    clock: std::time::Instant::now(),
                    base: 0,
                };
                let mut player = Player::new(Kind::Video(v), scratch);
                player.attach(cx);
                b.media = Some(Panel {
                    rows: vec![],
                    notes: vec![],
                    index: None,
                    page: 0,
                    query: None,
                    bank: false,
                    filtered: vec![],
                    pending: None,
                    decode_error: None,
                    player: Some(player),
                    report: None,
                    video_bytes: 64,
                });
                cx.notify()
            })
        });
        for (width, height) in [(358., 590.), (880., 890.)] {
            cx.simulate_resize(gpui::size(px(width), px(height)));
            cx.run_until_parked();
            let screen = cx.debug_bounds("media-video-viewport").unwrap();
            let play = cx.debug_bounds("media-play").unwrap();
            let seek = cx.debug_bounds("media-seek").unwrap();
            let sound = cx.debug_bounds("video-volume").unwrap();
            assert!(screen.size.height > px(100.) && screen.size.height <= px(420.));
            assert!(play.top() >= screen.bottom() && play.bottom() < px(height));
            assert!(
                seek.size.width > px(80.)
                    && seek.left() > play.right()
                    && seek.right() < sound.left()
            );
            assert!(sound.right() <= px(width));
            cx.simulate_click(sound.center(), Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                view.update(cx, |s, _| {
                    let p = current(s).unwrap();
                    assert!(!p.playing);
                    let Kind::Video(v) = &p.kind else { panic!() };
                    assert_eq!(v.muted, width > 400.);
                })
            });
        }
    }
    #[test]
    fn vp60_rejects_invalid_frame_size_or_chunk_length() {
        for n in [0, 4, 7, 32, 64, u32::MAX] {
            let mut bytes = [0u8; 40];
            bytes[..4].copy_from_slice(b"MVhd");
            bytes[4..8].copy_from_slice(&n.to_le_bytes());
            bytes[8..12].copy_from_slice(b"vp60");
            assert!(Movie::parse(&bytes).is_err());
        }
    }
    #[test]
    #[ignore = "offline VP6 fixture, installed FFmpeg and vgmstream; no audio device or windows"]
    fn maxis_intro_stream_keeps_original_rate_and_seeks_to_exact_pixels() {
        let path = PathBuf::from(std::env::var_os("OPENSCP_TEST_VP6").unwrap());
        let data = fs::read(&path).unwrap();
        let movie = Movie::parse(&data).unwrap();
        assert!(movie.sound);
        assert_eq!((movie.width, movie.height, movie.count), (1280, 720, 1981));
        assert!((movie.rate - 29.9699).abs() < 1e-6);
        assert_eq!(movie.duration(), 66100);
        let root = path.parent().unwrap();
        let dir = Scratch::in_root(root).unwrap();
        fs::write(dir.0.join("source.vp6"), data).unwrap();
        let t = std::time::Instant::now();
        let (stream, first) = Decoder::start(dir.clone(), &movie, 0).unwrap();
        assert_eq!(first.dimensions(), (1280, 720));
        let poster = t.elapsed();
        let start = std::time::Instant::now();
        let mut target = None;
        for n in 1..=630 {
            let pic = stream.next_wait().unwrap();
            if n == 630 {
                target = Some(pic);
            }
        }
        drop(stream);
        let elapsed = start.elapsed();
        let seek = std::time::Instant::now();
        let (stream, at) = Decoder::start(dir.clone(), &movie, 630).unwrap();
        assert_eq!(
            at.as_raw().as_slice() == target.unwrap().as_raw().as_slice(),
            true
        );
        drop(stream);
        eprintln!(
            "VP60 {}x{} source {:.4} fps, poster {poster:?}, 630 frames in {:?} ({:.2} fps), frame 630 exact after {:?}, {} keys",
            movie.width,
            movie.height,
            movie.rate,
            elapsed,
            630. / elapsed.as_secs_f64(),
            seek.elapsed(),
            movie.keys.len()
        );
        let samples = decode_track(&dir, "source.vp6").unwrap();
        assert!(samples.iter().any(|x| *x > 0.));
        let len = fs::metadata(dir.0.join("preview.wav")).unwrap().len();
        assert!(len > 11000000 && len < 12000000);
        eprintln!("video soundtrack {len} bytes (not played)");
    }
}

#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
impl Player {
    pub(super) fn test_duration(&mut self, duration: usize) {
        if let Kind::Wave(w) = &mut self.kind {
            w.duration = duration
        }
    }
}
