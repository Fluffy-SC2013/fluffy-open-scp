//! Silent video previews are decoded in bounded chunks by the project's
//! throttled FFmpeg runner. Audio never starts without a user action.
use super::*;
use gpui::RenderImage;
use gpui_component::switch::Switch;
use image::{Frame, RgbaImage};
use std::collections::VecDeque;
use std::ffi::OsString;
const WIDTH: u32 = 480;
const HEIGHT: u32 = 270;
const STRIDE: usize = WIDTH as usize * HEIGHT as usize * 4;
const RATE: usize = 20;
const FRAMES: usize = RATE * 2;
type Queue = VecDeque<RgbaImage>;
pub(super) fn decode_video(dir: &Scratch, start: usize) -> Result<Queue, CommandError> {
    let ffmpeg = service::detect_media_tools()
        .ffmpeg
        .path
        .ok_or_else(|| support::invalid("tool_missing · FFmpeg"))?;
    let path = dir.0.join("source.vp6");
    let target = dir.0.join("preview.bgra");
    let filter = format!(
        "fps={RATE},scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=decrease,pad={WIDTH}:{HEIGHT}:(ow-iw)/2:(oh-ih)/2"
    );
    let mut args: Vec<OsString> = [
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-protocol_whitelist",
        "file",
        "-ss",
        &format!("{:.3}", start as f64 / RATE as f64),
        "-i",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(path.into());
    args.extend(
        [
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &filter,
            "-frames:v",
            &FRAMES.to_string(),
            "-pix_fmt",
            "bgra",
            "-f",
            "rawvideo",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(target.as_os_str().to_owned());
    media_tools::run_with_timeout("ffmpeg", Path::new(&ffmpeg), &args, Duration::from_secs(35))
        .map_err(support::invalid)?;
    let size = fs::metadata(&target).map_err(support::invalid)?.len();
    if size > (STRIDE * FRAMES) as u64 || size % STRIDE as u64 != 0 {
        return Err(support::invalid("video.frame"));
    }
    let bytes = fs::read(&target).map_err(support::invalid)?;
    let _ = fs::remove_file(&target);
    bytes
        .chunks_exact(STRIDE)
        .map(|b| {
            RgbaImage::from_raw(WIDTH, HEIGHT, b.to_vec())
                .ok_or_else(|| support::invalid("video.frame"))
        })
        .collect()
}
struct Video {
    image: Arc<RenderImage>,
    queue: Queue,
    frame: usize,
    end: bool,
    pending: bool,
}
fn frame(im: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(im)]))
}
impl Video {
    fn show(&mut self, image: RgbaImage, cx: &mut Context<Studio>) {
        let old = std::mem::replace(&mut self.image, frame(image));
        cx.defer(move |cx| cx.drop_image(old, None))
    }
    fn refill(&mut self, mut chunk: Queue) {
        self.end = chunk.len() < FRAMES;
        self.queue.append(&mut chunk);
        self.pending = false
    }
}
struct Wave {
    alias: String,
    peaks: Vec<f32>,
    duration: usize,
    position: usize,
    muted: bool,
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
enum Kind {
    Wave(Wave),
    Video(Video),
}
pub(super) struct Player {
    // The audio device must close before the preview directory is dropped.
    kind: Kind,
    scratch: Arc<Scratch>,
    playing: bool,
    playing_token: u64,
}
pub(super) fn video(a: &Services, target: &Target) -> Result<Player, CommandError> {
    let scratch = Scratch::new(a)?;
    fs::write(scratch.0.join("source.vp6"), target.bytes(a)?).map_err(support::invalid)?;
    first_video(scratch)
}
fn first_video(scratch: Arc<Scratch>) -> Result<Player, CommandError> {
    let mut queue = decode_video(&scratch, 0)?;
    let end = queue.len() < FRAMES;
    let image = frame(
        queue
            .pop_front()
            .ok_or_else(|| support::invalid("video.empty"))?,
    );
    Ok(Player {
        scratch,
        playing: false,
        playing_token: 0,
        kind: Kind::Video(Video {
            image,
            queue,
            frame: 0,
            pending: false,
            end,
        }),
    })
}
pub(super) fn decode_audio(scratch: &Scratch) -> Result<Vec<f32>, CommandError> {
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
            scratch.0.join("source.wem").into(),
        ],
    )
    .map_err(support::invalid)?;
    peaks(&output)
}
pub(super) fn audio(a: &Services, target: &Target) -> Result<Player, CommandError> {
    let scratch = Scratch::new(a)?;
    fs::write(scratch.0.join("source.wem"), target.bytes(a)?).map_err(support::invalid)?;
    let peaks = decode_audio(&scratch)?;
    let wave = Wave {
        alias: format!("osc{:.16}", uuid::Uuid::new_v4().simple().to_string()),
        peaks,
        position: 0,
        duration: 0,
        muted: false,
        opened: false,
    };
    Ok(Player {
        kind: Kind::Wave(wave),
        scratch,
        playing: false,
        playing_token: 0,
    })
}
impl Player {
    pub(super) fn open(&mut self) -> Result<(), CommandError> {
        if let Kind::Wave(v) = &mut self.kind {
            let path = self.scratch.0.join("preview.wav");
            v.command(&format!(
                "open \"{}\" type waveaudio alias $id",
                path.display()
            ))?;
            v.opened = true;
            v.command("set $id time format milliseconds")?;
            v.duration = v
                .command("status $id length")?
                .parse()
                .map_err(support::invalid)?;
        }
        Ok(())
    }
    pub(super) fn release(self, cx: &mut Context<Studio>) {
        if let Kind::Video(v) = self.kind {
            cx.defer(move |cx| cx.drop_image(v.image, None))
        }
    }
    fn set_playing(&mut self, state: bool, cx: &mut Context<Studio>) -> Result<(), CommandError> {
        if self.playing == state {
            return Ok(());
        }
        if let Kind::Wave(v) = &mut self.kind {
            if state {
                if v.position >= v.duration {
                    v.seek(0, false)?
                }
                v.command("play $id")?;
            } else {
                v.command("pause $id")?;
            }
        }
        self.playing = state;
        self.playing_token = self.playing_token.wrapping_add(1);
        if state {
            if matches!(&self.kind,Kind::Video(v) if v.end&&v.queue.is_empty()&&!v.pending) {
                self.fetch(0, true, cx)
            }
            self.run(cx)
        }
        Ok(())
    }
    fn fetch(&mut self, start: usize, replace: bool, cx: &mut Context<Studio>) {
        let Kind::Video(v) = &mut self.kind else {
            return;
        };
        if v.pending {
            return;
        }
        v.pending = true;
        let scratch = self.scratch.clone();
        let source = scratch.clone();
        let decode = cx
            .background_executor()
            .spawn(async move { decode_video(&source, start) });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |s, cx| {
                let Some(player) = current(s).filter(|v| Arc::ptr_eq(&v.scratch, &scratch)) else {
                    return;
                };
                let Kind::Video(video) = &mut player.kind else {
                    return;
                };
                video.pending = false;
                match result {
                    Ok(mut frames) => {
                        if replace {
                            let Some(first) = frames.pop_front() else {
                                player.playing = false;
                                cx.notify();
                                return;
                            };
                            video.queue.clear();
                            video.frame = start;
                            video.show(first, cx);
                            video.end = frames.len() + 1 < FRAMES;
                            video.queue = frames
                        } else {
                            video.refill(frames)
                        }
                    }
                    Err(e) => {
                        player.playing = false;
                        s.failed = Some(error_text(e))
                    }
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn tick(&mut self, cx: &mut Context<Studio>) -> Result<(), CommandError> {
        match &mut self.kind {
            Kind::Video(v) => {
                if let Some(next) = v.queue.pop_front() {
                    v.show(next, cx);
                    v.frame += 1;
                } else if !v.pending && v.end {
                    self.playing = false
                }
                if !v.end && !v.pending && v.queue.len() < FRAMES / 2 {
                    let start = v.frame + 1 + v.queue.len();
                    self.fetch(start, false, cx)
                }
            }
            Kind::Wave(v) => {
                v.position = v
                    .command("status $id position")?
                    .parse()
                    .map_err(support::invalid)?;
                if v.command("status $id mode")? == "stopped" {
                    self.playing = false;
                    v.position = v.duration
                }
            }
        }
        Ok(())
    }
    fn run(&self, cx: &mut Context<Studio>) {
        let token = self.playing_token;
        let scratch = Arc::downgrade(&self.scratch);
        let duration = Duration::from_millis(if matches!(self.kind, Kind::Wave(_)) {
            140
        } else {
            1000 / RATE as u64
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(duration).await;
                if this
                    .update(cx, |s, cx| {
                        let active = s.shell.page == Page::Packages;
                        let Some(player) = current(s) else {
                            return false;
                        };
                        if !player.playing
                            || player.playing_token != token
                            || scratch.as_ptr() != Arc::as_ptr(&player.scratch)
                        {
                            return false;
                        }
                        let result = if active {
                            player.tick(cx)
                        } else {
                            player.set_playing(false, cx)
                        };
                        cx.notify();
                        if let Err(e) = result {
                            player.playing = false;
                            s.failed = Some(error_text(e));
                            false
                        } else {
                            player.playing
                        }
                    })
                    .unwrap_or(false)
                    == false
                {
                    break;
                }
            }
        })
        .detach()
    }
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut body = stack().gap_2();
        let (time, rate) =
            match &self.kind {
                Kind::Wave(v) => {
                    let mut bars = div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .h(px(62.))
                        .px_2()
                        .bg(rgb(p.bg));
                    for (i, peak) in v.peaks.iter().enumerate() {
                        let pos = v.duration * i / v.peaks.len();
                        bars =
                            bars.child(
                                div()
                                    .id(("wave", i))
                                    .flex_1()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.control_media(cx, |player, _| {
                                            if let Kind::Wave(w) = &mut player.kind {
                                                w.seek(pos, player.playing)?
                                            }
                                            Ok(())
                                        })
                                    }))
                                    .child(div().w_full().h(px(2. + peak * 54.)).bg(rgb(
                                        if pos <= v.position { p.brand } else { p.muted },
                                    ))),
                            )
                    }
                    body = body.child(bars);
                    (
                        format!("{} / {}", clock(v.position), clock(v.duration)),
                        5000,
                    )
                }
                Kind::Video(v) => {
                    body = body.flex_1().child(
                        div()
                            .id("media-video-viewport")
                            .flex_1()
                            .min_h_0()
                            .bg(rgb(p.bg))
                            .cursor_pointer()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.control_media(cx, |v, cx| v.set_playing(!v.playing, cx))
                            }))
                            .child(
                                img(v.image.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            ),
                    );
                    (
                        format!(
                            "{}  ·  {}",
                            clock(v.frame * 1000 / RATE),
                            l.t("无声预览", "Silent preview")
                        ),
                        RATE * 5,
                    )
                }
            };
        let mut controls = row().flex_wrap().flex_none().child(ctl(
            "media-play",
            if self.playing {
                l.t("暂停", "Pause")
            } else {
                l.t("播放", "Play")
            },
            true,
            cx,
            |s, _, cx| s.control_media(cx, |v, cx| v.set_playing(!v.playing, cx)),
        ));
        for (i, name) in ["−5 s", "+5 s"].into_iter().enumerate() {
            let step = if i == 0 {
                -(rate as isize)
            } else {
                rate as isize
            };
            controls = controls.child(ctl(("media-seek", i), name, false, cx, move |s, _, cx| {
                s.control_media(cx, |v, cx| {
                    match &mut v.kind {
                        Kind::Wave(w) => {
                            w.seek(w.position.saturating_add_signed(step), v.playing)?
                        }
                        Kind::Video(movie) => {
                            let target = movie.frame.saturating_add_signed(step);
                            v.fetch(target, true, cx);
                        }
                    }
                    Ok(())
                })
            }))
        }
        if let Kind::Wave(v) = &self.kind {
            controls = controls.child(muted(p, l.t("静音", "Mute"))).child(
                Switch::new("media-mute")
                    .checked(v.muted)
                    .on_click(cx.listener(|s, value: &bool, _, cx| {
                        s.control_media(cx, |v, _| {
                            if let Kind::Wave(w) = &mut v.kind {
                                w.command(if *value {
                                    "set $id audio all off"
                                } else {
                                    "set $id audio all on"
                                })?;
                                w.muted = *value
                            }
                            Ok(())
                        })
                    })),
            )
        }
        body.child(controls.child(muted(p, time)))
    }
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
