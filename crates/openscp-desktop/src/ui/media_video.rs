//! EA VP60. Keep one decoder and a small bounded queue. The EA demuxer must
//! see a seekable input (feeding a partial file to stdin loses frames).
use super::*;
use std::{
    io::Read,
    process::{Command, Stdio},
    sync::{
        Mutex,
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
    time::Instant,
};

const AHEAD: usize = 6;
const LIMIT: usize = 4096 * 2160;
#[derive(Clone)]
pub(super) struct Movie {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) count: usize,
    pub(super) rate: f64,
    pub(super) keys: Vec<(usize, usize)>,
    pub(super) sound: bool,
}

impl Movie {
    pub(super) fn parse(data: &[u8]) -> Result<Self, CommandError> {
        let word = |i: usize| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
        let short = |i: usize| u16::from_le_bytes(data[i..i + 2].try_into().unwrap()) as u32;
        if data.len() < 32 || &data[..4] != b"MVhd" || !data[8..12].eq_ignore_ascii_case(b"vp60") {
            return Err(support::invalid("video.header"));
        }
        let (width, height) = (short(12), short(14));
        let rate = word(24) as f64 / word(28) as f64;
        if width == 0
            || height == 0
            || width as usize * height as usize > LIMIT
            || !(1.0..=120.0).contains(&rate)
        {
            return Err(support::invalid("video.dimensions"));
        }
        let (mut pos, mut count, mut sound) = (0usize, 0usize, false);
        let mut keys = Vec::new();
        while pos + 8 <= data.len() {
            let n = word(pos + 4) as usize;
            if n < 8 || n > data.len() - pos {
                return Err(support::invalid("video.chunk"));
            }
            match &data[pos..pos + 4] {
                b"MV0K" => {
                    keys.push((count, pos));
                    count += 1;
                }
                b"MV0F" => count += 1,
                b"SCHl" => sound = true,
                _ => {}
            }
            pos += n;
        }
        if count == 0 || keys.first().map(|p| p.0) != Some(0) {
            return Err(support::invalid("video.empty"));
        }
        Ok(Self {
            width,
            height,
            count,
            rate,
            keys,
            sound,
        })
    }
    pub(super) fn duration(&self) -> usize {
        (self.count as f64 * 1000. / self.rate).round() as usize
    }
    pub(super) fn at(&self, ms: usize) -> usize {
        ((ms as f64 * self.rate / 1000.) as usize).min(self.count - 1)
    }
    fn input(&self, frame: usize) -> (String, usize) {
        let key = self.keys.iter().rev().find(|(i, _)| *i <= frame);
        if let Some(&(index, offset)) = key
            && index != 0
        {
            let header = self.keys[0].1;
            // Use generated integer ranges over a fixed scratch file. FFmpeg
            // can seek within this virtual concatenation without a second copy.
            (
                format!(
                    "concat:subfile,,start,0,end,{header},,:source.vp6|subfile,,start,{offset},,:source.vp6"
                ),
                frame - index,
            )
        } else {
            ("source.vp6".to_owned(), frame)
        }
    }
    #[cfg(test)]
    pub(super) fn synthetic(width: u32, height: u32, count: usize, rate: f64) -> Self {
        Self {
            width,
            height,
            count,
            rate,
            keys: vec![],
            sound: false,
        }
    }
}

type Reply = Result<RgbaImage, String>;
pub(super) struct Decoder {
    frames: Receiver<Reply>,
    child: Arc<Mutex<std::process::Child>>,
}
impl Drop for Decoder {
    fn drop(&mut self) {
        // The worker may be waiting on a pipe or on a full queue. Closing
        // both ends lets it reap the process without blocking GPUI.
        if let Ok(mut child) = self.child.try_lock() {
            let _ = child.kill();
        }
    }
}
impl Decoder {
    pub(super) fn start(
        dir: Arc<Scratch>,
        movie: &Movie,
        start: usize,
    ) -> Result<(Self, RgbaImage), CommandError> {
        let ffmpeg = service::detect_media_tools()
            .ffmpeg
            .path
            .ok_or_else(|| support::invalid("tool_missing · FFmpeg"))?;
        let (input, skip) = movie.input(start);
        let (w, h) = (movie.width, movie.height);
        let mut command = Command::new(&ffmpeg);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command.current_dir(&dir.0).args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-protocol_whitelist",
            "file,concat,subfile",
        ]);
        if !movie.keys.is_empty() {
            command.args(["-f", "ea"]);
        }
        let mut child = command
            .args([
                "-i",
                &input,
                "-map",
                "0:v:0",
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &format!("trim=start_frame={skip},setpts=PTS-STARTPTS,scale={w}:{h}"),
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "bgra",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(support::invalid)?;
        let mut output = child.stdout.take().unwrap();
        let (send, frames) = sync_channel(AHEAD);
        let child = Arc::new(Mutex::new(child));
        let decoder = Self {
            frames,
            child: child.clone(),
        };
        let limit = movie.count - start;
        std::thread::Builder::new()
            .name("vp60-frames".into())
            .spawn(move || {
                let _files = dir;
                let mut completed = 0;
                for _ in 0..limit {
                    let mut bytes = vec![0; w as usize * h as usize * 4];
                    if output.read_exact(&mut bytes).is_err() {
                        break;
                    }
                    let frame = RgbaImage::from_raw(w, h, bytes).unwrap();
                    if send.send(Ok(frame)).is_err() {
                        break;
                    }
                    completed += 1;
                }
                drop(output);
                if let Ok(mut process) = child.lock() {
                    let _ = process.kill();
                    let _ = process.wait();
                }
                if completed != limit {
                    let _ = send.send(Err("video.truncated".to_owned()));
                }
            })
            .map_err(support::invalid)?;
        let first = decoder
            .frames
            .recv_timeout(Duration::from_secs(20))
            .map_err(support::invalid)?
            .map_err(support::invalid)?;
        Ok((decoder, first))
    }
    #[cfg(test)]
    pub(super) fn next_wait(&self) -> Option<RgbaImage> {
        self.frames
            .recv_timeout(Duration::from_secs(10))
            .ok()
            .map(|f| f.unwrap())
    }
}

pub(super) struct Video {
    pub(super) movie: Arc<Movie>,
    pub(super) decoder: Option<Decoder>,
    pub(super) image: Arc<RenderImage>,
    pub(super) audio: Option<Wave>,
    pub(super) muted: bool,
    pub(super) position: usize,
    pub(super) index: usize,
    pub(super) pending: bool,
    pub(super) clock: Instant,
    pub(super) base: usize,
}
impl Video {
    pub(super) fn show(&mut self, image: RgbaImage, cx: &mut Context<Studio>) {
        let old = std::mem::replace(&mut self.image, frame(image));
        crate::ui::frame_retirement::retire(cx, old);
    }
    pub(super) fn start_clock(&mut self) -> Result<(), CommandError> {
        if !self.muted
            && let Some(w) = self.audio.as_mut()
        {
            w.seek(self.position, true)?;
        }
        self.clock = Instant::now();
        self.base = self.position;
        Ok(())
    }
    pub(super) fn silence(&self) {
        if let Some(w) = &self.audio
            && w.opened
        {
            let _ = w.command("pause $id");
        }
    }
    pub(super) fn tick(&mut self, cx: &mut Context<Studio>) -> Result<bool, CommandError> {
        let duration = self.movie.duration();
        self.position = (self.base + self.clock.elapsed().as_millis() as usize).min(duration);
        let wanted = self.movie.at(self.position);
        let mut latest = None;
        if let Some(queue) = &self.decoder {
            while self.index < wanted {
                match queue.frames.try_recv() {
                    Ok(Ok(pic)) => {
                        latest = Some(pic);
                        self.index += 1;
                    }
                    Ok(Err(err)) => return Err(support::invalid(err)),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        return Err(support::invalid("video.truncated"));
                    }
                }
            }
        }
        if let Some(pic) = latest {
            self.show(pic, cx);
        }
        let ended = self.position >= duration && self.index + 1 >= self.movie.count;
        if ended {
            self.silence();
        }
        Ok(!ended)
    }
    pub(super) fn delay(&self) -> Duration {
        let next = (self.index + 1) as f64 / self.movie.rate;
        let elapsed = self.base as f64 / 1000. + self.clock.elapsed().as_secs_f64();
        Duration::from_secs_f64((next - elapsed).clamp(0.002, 0.100))
    }
}
