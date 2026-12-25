//! Lossless v65 chunk/HIRC handling. Unknown object payloads remain opaque.
use crate::{Reader, Result, clip::MusicClip, invalid, pcm};
use serde::Serialize;
use std::collections::HashSet;

pub const BANK_TYPE: u32 = 0x0A4D8D09;
pub const BANK_GROUP: u32 = 0x40490000;
/// Native decimal filename -> SPKeyFromName: exactly eight digits are read as
/// hexadecimal; other lengths use FNV-1. A Wwise file ID is not a raw TGI.
pub fn stream_resource_key(file_id: u32, plugin: u32) -> dbpf::ResourceId {
    let name = file_id.to_string();
    let instance = if name.len() == 8 {
        u32::from_str_radix(&name, 16).unwrap()
    } else {
        name.bytes().fold(0x811C9DC5u32, |h, b| {
            h.wrapping_mul(16777619) ^ u32::from(b)
        })
    };
    let type_id = match plugin >> 16 {
        0 => BANK_TYPE,
        3 => 0x0C48D3D1,
        4 => 0x0D9E5710,
        _ => 0x0C48D406,
    };
    dbpf::ResourceId {
        type_id,
        group: BANK_GROUP,
        instance,
    }
}
const MAX_BYTES: usize = 256 * 1024 * 1024;
#[derive(Debug, Clone)]
pub struct Chunk {
    pub tag: [u8; 4],
    pub data: Vec<u8>,
}
#[derive(Debug, Clone)]
pub struct Object {
    pub kind: u8,
    pub id: u32,
    pub payload: Vec<u8>,
}
#[derive(Debug, Clone)]
pub struct Bank {
    pub id: u32,
    pub chunks: Vec<Chunk>,
    pub objects: Vec<Object>,
}
/// Read-side graph retains no DATA payload, so inspecting a building does not
/// keep the full game sound libraries resident for the duration of traversal.
pub struct BankIndex {
    pub id: u32,
    pub objects: Vec<Object>,
    pub media: Vec<Media>,
}
impl BankIndex {
    pub fn describe(&self, o: &Object) -> Result<AudioObject> {
        Bank::describe_objects(&self.objects, o)
    }
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub id: u32,
    pub offset: u32,
    pub size: u32,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub plugin: u32,
    pub stream: u32,
    pub source_id: u32,
    pub file_id: u32,
    pub offset: u32,
    pub memory_size: u32,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioObject {
    pub id: u32,
    pub kind: u8,
    pub references: Vec<u32>,
    pub sources: Vec<Source>,
    pub clips: Vec<MusicClip>,
    pub opaque: bool,
    pub parent_id: Option<u32>,
    pub output_bus: Option<u32>,
}

fn node_routing(o: &Object) -> Result<Option<(u32, u32)>> {
    if ![2, 5, 6, 7, 9].contains(&o.kind) {
        return Ok(None);
    }
    let mut r = Reader::new(&o.payload);
    if o.kind == 2 {
        source(&mut r)?;
    }
    r.u8()?;
    let effects = r.u8()? as usize;
    if effects > 0 {
        r.u8()?;
        r.bytes(effects * 7)?;
    }
    let bus = r.u32()?;
    let parent = r.u32()?;
    Ok(Some((bus, parent)))
}

fn count(r: &mut Reader<'_>) -> Result<usize> {
    let n = r.u32()? as usize;
    if n > 65536 {
        return Err(invalid("audio table exceeds limit"));
    }
    Ok(n)
}
fn source(r: &mut Reader<'_>) -> Result<Source> {
    let plugin = r.u32()?;
    let stream = r.u32()?;
    if stream > 2 {
        return Err(invalid("unknown v65 stream mode"));
    }
    let source_id = r.u32()?;
    let file_id = r.u32()?;
    let (offset, memory_size) = if stream == 1 {
        (0, 0)
    } else {
        (r.u32()?, r.u32()?)
    };
    r.u8()?;
    match plugin & 15 {
        1 => {}
        2 | 5 => {
            let n = r.u32()? as usize;
            r.bytes(n)?;
        }
        _ => return Err(invalid("unknown source plugin type")),
    }
    Ok(Source {
        plugin,
        stream,
        source_id,
        file_id,
        offset,
        memory_size,
    })
}
fn music_prefix(o: &Object) -> Result<(Vec<Source>, Vec<MusicClip>, usize)> {
    let mut r = Reader::new(&o.payload);
    let n = count(&mut r)?;
    let mut sources = Vec::with_capacity(n);
    for _ in 0..n {
        sources.push(source(&mut r)?);
    }
    let n = count(&mut r)?;
    let at = r.pos;
    let mut clips = Vec::with_capacity(n);
    for _ in 0..n {
        let c = MusicClip {
            track_id: r.u32()?,
            source_id: r.u32()?,
            play_at: r.f64()?,
            begin_trim: r.f64()?,
            end_trim: r.f64()?,
            source_duration: r.f64()?,
        };
        c.validate()?;
        clips.push(c);
    }
    Ok((sources, clips, at))
}
impl Bank {
    /// New self-contained PCM banks deliberately support the proven leaf-Sound
    /// topology only. Existing opaque banks can still be read and copied losslessly.
    pub fn validate_authored_pcm(&self) -> Result<Vec<u32>> {
        let mut buses = HashSet::new();
        let mut used_media = HashSet::new();
        let mut events = 0;
        for o in &self.objects {
            let mut r = Reader::new(&o.payload);
            match o.kind {
                2 => {
                    let s = source(&mut r)?;
                    if s.plugin != 0x00010001
                        || s.stream != 0
                        || s.source_id != s.file_id
                        || s.offset != 0
                    {
                        return Err(invalid("new bank requires embedded PCM Sound sources"));
                    }
                    let bytes = self.media_bytes(s.source_id)?;
                    pcm::parse(bytes)?;
                    if s.memory_size as usize != bytes.len() {
                        return Err(invalid("Sound media size mismatch"));
                    }
                    r.u8()?;
                    if r.u8()? != 0 {
                        return Err(invalid("new Sound cannot have unverified FX dependencies"));
                    }
                    let bus = r.u32()?;
                    if bus == 0 || r.u32()? != 0 {
                        return Err(invalid(
                            "new Sound requires standalone explicit bus routing",
                        ));
                    }
                    buses.insert(bus);
                    used_media.insert(s.source_id);
                }
                3 => {
                    if r.u8()? != 3 {
                        return Err(invalid("unsupported authored action scope"));
                    }
                    let kind = r.u8()?;
                    if ![1, 4].contains(&kind) {
                        return Err(invalid("unsupported authored action type"));
                    }
                    let target = r.u32()?;
                    if !self.objects.iter().any(|o| o.kind == 2 && o.id == target) {
                        return Err(invalid("action Sound target missing"));
                    }
                    if r.bytes(3)? != [0, 0, 4] {
                        return Err(invalid("unsupported authored action parameters"));
                    }
                    let bank = r.u32()?;
                    if (kind == 4 && bank != self.id)
                        || (kind == 1 && bank != 0)
                        || r.pos != o.payload.len()
                    {
                        return Err(invalid("action bank dependency mismatch"));
                    }
                }
                4 => {
                    events += 1;
                    let n = count(&mut r)?;
                    if n == 0 {
                        return Err(invalid("empty authored event"));
                    }
                    for _ in 0..n {
                        let id = r.u32()?;
                        if !self.objects.iter().any(|o| o.kind == 3 && o.id == id) {
                            return Err(invalid("event action missing"));
                        }
                    }
                }
                _ => {
                    return Err(invalid(
                        "new bank contains unverified container/object types",
                    ));
                }
            }
        }
        if events == 0
            || used_media.is_empty()
            || self.media()?.iter().any(|m| !used_media.contains(&m.id))
        {
            return Err(invalid(
                "authored bank has no playable closure or unused media",
            ));
        }
        Ok(buses.into_iter().collect())
    }
    /// Clone only a standalone native Sound's verified node settings. No container cloning.
    /// Source codec and IDs are rebuilt; the original output bus remains an explicit dependency.
    pub fn author_pcm(
        template: &Bank,
        template_sound: u32,
        ids: [u32; 6],
        wem: &[u8],
    ) -> Result<(Self, u32)> {
        pcm::parse(wem)?;
        let [bank_id, media_id, sound_id, play_id, stop_id, action_base] = ids;
        let stop_action = action_base
            .checked_add(1)
            .ok_or_else(|| invalid("action ID overflow"))?;
        let all = [
            bank_id,
            media_id,
            sound_id,
            play_id,
            stop_id,
            action_base,
            stop_action,
        ];
        if all.contains(&0)
            || all.contains(&0x2CA33BDB)
            || all.iter().copied().collect::<HashSet<_>>().len() != all.len()
            || bank_id == template.id
            || template.objects.iter().any(|o| all.contains(&o.id))
        {
            return Err(invalid(
                "new bank/object/media IDs must be distinct and not collide with template",
            ));
        }
        let o = template
            .objects
            .iter()
            .find(|o| o.kind == 2 && o.id == template_sound)
            .ok_or_else(|| invalid("Sound template missing"))?;
        let mut r = Reader::new(&o.payload);
        let src = source(&mut r)?;
        if ![0x00040001, 0x00010001].contains(&src.plugin) {
            return Err(invalid("unsupported template codec"));
        }
        let base = r.pos;
        let mut node = Reader::new(&o.payload[base..]);
        node.u8()?;
        if node.u8()? != 0 {
            return Err(invalid(
                "standalone authoring template must have no FX slots",
            ));
        }
        let bus = node.u32()?;
        let parent = node.u32()?;
        if parent != 0 || bus == 0 {
            return Err(invalid(
                "authoring requires standalone Sound with explicit output bus",
            ));
        }
        let mut payload = Vec::new();
        for v in [0x00010001u32, 0, media_id, media_id, 0, wem.len() as u32] {
            payload.extend_from_slice(&v.to_le_bytes());
        }
        payload.push(0);
        payload.extend_from_slice(&o.payload[base..]);
        let mut objects = vec![Object {
            kind: 2,
            id: sound_id,
            payload,
        }];
        for (event, action, kind) in [(play_id, action_base, 4u8), (stop_id, stop_action, 1u8)] {
            let mut payload = vec![3, kind];
            payload.extend_from_slice(&sound_id.to_le_bytes());
            payload.extend_from_slice(&[0, 0, 4]);
            payload.extend_from_slice(&(if kind == 4 { bank_id } else { 0 }).to_le_bytes());
            objects.push(Object {
                kind: 3,
                id: action,
                payload,
            });
            let mut payload = 1u32.to_le_bytes().to_vec();
            payload.extend_from_slice(&action.to_le_bytes());
            objects.push(Object {
                kind: 4,
                id: event,
                payload,
            });
        }
        let mut header = template
            .chunk(b"BKHD")
            .ok_or_else(|| invalid("missing template BKHD"))?
            .to_vec();
        header[4..8].copy_from_slice(&bank_id.to_le_bytes());
        let mut index = Vec::new();
        for v in [media_id, 0, wem.len() as u32] {
            index.extend_from_slice(&v.to_le_bytes());
        }
        let bank = Self {
            id: bank_id,
            chunks: vec![
                Chunk {
                    tag: *b"BKHD",
                    data: header,
                },
                Chunk {
                    tag: *b"DIDX",
                    data: index,
                },
                Chunk {
                    tag: *b"DATA",
                    data: wem.to_vec(),
                },
                Chunk {
                    tag: *b"HIRC",
                    data: Vec::new(),
                },
            ],
            objects,
        };
        let bank = Self::parse(&bank.encode()?)?;
        bank.validate_authored_pcm()?;
        Ok((bank, bus))
    }
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() > MAX_BYTES {
            return Err(invalid("bank exceeds 256 MiB"));
        }
        let mut r = Reader::new(data);
        let mut chunks = Vec::new();
        let mut seen = HashSet::new();
        let mut id = None;
        let mut objects = Vec::new();
        while r.pos < data.len() {
            let tag: [u8; 4] = r.bytes(4)?.try_into().unwrap();
            let size = r.u32()? as usize;
            let body = r.bytes(size)?;
            if !seen.insert(tag) {
                return Err(invalid("duplicate bank chunk"));
            }
            if &tag == b"BKHD" {
                let mut h = Reader::new(body);
                if h.u32()? != 65 {
                    return Err(invalid("only Wwise bank version 65 is supported"));
                }
                id = Some(h.u32()?);
            }
            if &tag == b"HIRC" {
                let mut h = Reader::new(body);
                let n = count(&mut h)?;
                let mut ids = HashSet::new();
                for _ in 0..n {
                    let kind = h.u8()?;
                    let size = h.u32()? as usize;
                    let mut o = Reader::new(h.bytes(size)?);
                    let ident = o.u32()?;
                    if !ids.insert(ident) {
                        return Err(invalid("duplicate HIRC object ID"));
                    }
                    objects.push(Object {
                        kind,
                        id: ident,
                        payload: o.bytes(size - 4)?.to_vec(),
                    });
                }
                if h.pos != body.len() {
                    return Err(invalid("unconsumed HIRC bytes"));
                }
            }
            chunks.push(Chunk {
                tag,
                data: body.to_vec(),
            });
        }
        let bank = Self {
            id: id.ok_or_else(|| invalid("missing BKHD"))?,
            chunks,
            objects,
        };
        bank.media()?;
        for o in &bank.objects {
            if matches!(o.kind, 2 | 3 | 4 | 11) {
                bank.describe(o)?;
            }
        }
        Ok(bank)
    }
    fn chunk(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        self.chunks
            .iter()
            .find(|c| &c.tag == tag)
            .map(|c| c.data.as_slice())
    }
    pub fn media(&self) -> Result<Vec<Media>> {
        let Some(index) = self.chunk(b"DIDX") else {
            return Ok(Vec::new());
        };
        if index.len() % 12 != 0 {
            return Err(invalid("invalid DIDX length"));
        }
        let data = self
            .chunk(b"DATA")
            .ok_or_else(|| invalid("DIDX without DATA"))?;
        let mut r = Reader::new(index);
        let mut out = Vec::new();
        let mut ids = HashSet::new();
        let mut spans = Vec::new();
        while r.pos < index.len() {
            let m = Media {
                id: r.u32()?,
                offset: r.u32()?,
                size: r.u32()?,
            };
            let end = u64::from(m.offset) + u64::from(m.size);
            if !ids.insert(m.id) || m.size == 0 || end > data.len() as u64 {
                return Err(invalid("invalid DIDX media range or ID"));
            }
            spans.push((u64::from(m.offset), end));
            out.push(m);
        }
        spans.sort_unstable();
        if spans.windows(2).any(|p| p[0].1 > p[1].0) {
            return Err(invalid("overlapping media ranges"));
        }
        Ok(out)
    }
    pub fn media_bytes(&self, id: u32) -> Result<&[u8]> {
        let m = self
            .media()?
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| invalid("media ID not embedded in bank"))?;
        Ok(&self.chunk(b"DATA").unwrap()
            [m.offset as usize..(u64::from(m.offset) + u64::from(m.size)) as usize])
    }
    pub fn describe(&self, o: &Object) -> Result<AudioObject> {
        Self::describe_objects(&self.objects, o)
    }
    fn describe_objects(objects: &[Object], o: &Object) -> Result<AudioObject> {
        let mut d = AudioObject {
            id: o.id,
            kind: o.kind,
            references: Vec::new(),
            sources: Vec::new(),
            clips: Vec::new(),
            opaque: false,
            parent_id: None,
            output_bus: None,
        };
        let mut r = Reader::new(&o.payload);
        match o.kind {
            2 => d.sources.push(source(&mut r)?),
            3 => {
                r.u8()?;
                r.u8()?;
                d.references.push(r.u32()?);
            }
            4 => {
                let n = count(&mut r)?;
                for _ in 0..n {
                    d.references.push(r.u32()?);
                }
                if r.pos != o.payload.len() {
                    return Err(invalid("event action table length mismatch"));
                }
            }
            11 => {
                let (s, c, _) = music_prefix(o)?;
                d.sources = s;
                d.clips = c;
            }
            _ => d.opaque = true,
        }
        if let Some((bus, parent)) = node_routing(o)? {
            d.parent_id = Some(parent);
            d.output_bus = Some(bus);
        }
        if [5, 6, 7, 9].contains(&o.kind) {
            // Reverse the native directParentID links. This recovers all possible
            // child sources, without guessing switch/RTPC/random selection state.
            for child in objects {
                if node_routing(child)?.is_some_and(|(_, parent)| parent == o.id) {
                    d.references.push(child.id);
                }
            }
        }
        Ok(d)
    }
    pub fn into_index(self) -> Result<BankIndex> {
        let media = self.media()?;
        Ok(BankIndex {
            id: self.id,
            objects: self.objects,
            media,
        })
    }
    pub fn describe_all(&self) -> Result<Vec<AudioObject>> {
        self.objects.iter().map(|o| self.describe(o)).collect()
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        for c in &self.chunks {
            let body = if &c.tag == b"HIRC" {
                let mut b = (self.objects.len() as u32).to_le_bytes().to_vec();
                for o in &self.objects {
                    b.push(o.kind);
                    b.extend_from_slice(&(o.payload.len() as u32 + 4).to_le_bytes());
                    b.extend_from_slice(&o.id.to_le_bytes());
                    b.extend_from_slice(&o.payload);
                }
                b
            } else {
                c.data.clone()
            };
            out.extend_from_slice(&c.tag);
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&body);
        }
        if out.len() > MAX_BYTES {
            return Err(invalid("bank exceeds 256 MiB"));
        }
        Self::parse(&out)?;
        Ok(out)
    }
    /// Replace an embedded Sound source, including all Sound aliases of its ID.
    /// Music/shared plugin sources are refused instead of partially changing a bank.
    pub fn replace_pcm(&mut self, id: u32, wem: &[u8]) -> Result<()> {
        pcm::parse(wem)?;
        let mut next = self.clone();
        let mut matched = 0;
        for o in &mut next.objects {
            if o.kind == 11 {
                if music_prefix(o)?
                    .0
                    .iter()
                    .any(|s| s.file_id == id || s.source_id == id)
                {
                    return Err(invalid(
                        "media is used by MusicTrack; codec replacement requires music source migration",
                    ));
                }
            }
            if o.kind != 2 {
                continue;
            }
            let mut r = Reader::new(&o.payload);
            let s = source(&mut r)?;
            if s.file_id != id && s.source_id != id {
                continue;
            }
            if ![0x00040001, 0x00010001].contains(&s.plugin) || s.stream != 0 {
                return Err(invalid(
                    "replacement requires an embedded PCM/Vorbis Sound source",
                ));
            }
            matched += 1;
            o.payload[0..4].copy_from_slice(&0x00010001u32.to_le_bytes());
            o.payload[16..20].copy_from_slice(&0u32.to_le_bytes());
            o.payload[20..24].copy_from_slice(&(wem.len() as u32).to_le_bytes());
        }
        if matched == 0 && !self.media()?.iter().any(|m| m.id == id) {
            return Err(invalid(
                "no supported Sound source or embedded media matches this ID",
            ));
        }
        let old = self.media()?;
        let mut index = Vec::new();
        let mut data = Vec::new();
        let mut found = false;
        for m in old {
            while data.len() % 16 != 0 {
                data.push(0);
            }
            let bytes = if m.id == id {
                found = true;
                wem
            } else {
                self.media_bytes(m.id)?
            };
            index.extend_from_slice(&m.id.to_le_bytes());
            index.extend_from_slice(&(data.len() as u32).to_le_bytes());
            index.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            data.extend_from_slice(bytes);
            if data.len() > MAX_BYTES {
                return Err(invalid("media replacement exceeds size limit"));
            }
        }
        if found {
            for c in &mut next.chunks {
                match &c.tag {
                    b"DIDX" => c.data = index.clone(),
                    b"DATA" => c.data = data.clone(),
                    _ => {}
                }
            }
        }
        Self::parse(&next.encode()?)?;
        *self = next;
        Ok(())
    }
    pub fn set_clip(&mut self, track_id: u32, index: usize, clip: MusicClip) -> Result<()> {
        clip.validate()?;
        let o = self
            .objects
            .iter_mut()
            .find(|o| o.kind == 11 && o.id == track_id)
            .ok_or_else(|| invalid("music track not found"))?;
        let (sources, clips, at) = music_prefix(o)?;
        if index >= clips.len() || !sources.iter().any(|s| s.source_id == clip.source_id) {
            return Err(invalid("clip index or source missing"));
        }
        let duration = clips
            .iter()
            .find(|c| c.source_id == clip.source_id)
            .map(|c| c.source_duration)
            .ok_or_else(|| invalid("new clip source has no verified duration"))?;
        if clip.source_duration != duration {
            return Err(invalid(
                "clip cannot change the verified media source duration",
            ));
        }
        let mut tail = Reader::new(&o.payload[at + clips.len() * 40..]);
        if clip.track_id >= tail.u32()? {
            return Err(invalid("clip subtrack index is out of bounds"));
        }
        let mut b = Vec::new();
        b.extend_from_slice(&clip.track_id.to_le_bytes());
        b.extend_from_slice(&clip.source_id.to_le_bytes());
        for v in [
            clip.play_at,
            clip.begin_trim,
            clip.end_trim,
            clip.source_duration,
        ] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        o.payload[at + index * 40..at + (index + 1) * 40].copy_from_slice(&b);
        Ok(())
    }
}
