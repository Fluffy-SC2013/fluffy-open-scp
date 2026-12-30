//! SimCity_App type 0469A3F7. The group selects the layout, even when the
//! registry calls all four "C++". Keep the original bytes for Hex and export.
use super::Locale;
use std::{borrow::Cow, fmt::Write};

pub(super) const TYPE: u32 = 0x0469_a3f7;
const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Material,
    Fragments,
    Library,
    Script,
}

impl Family {
    pub(super) fn of(group: u32) -> Option<Self> {
        match group {
            0x40212000 | 0x40212010 => Some(Self::Material),
            0x40212002 | 0x40212012 => Some(Self::Fragments),
            0x40212004 | 0x40212014 => Some(Self::Library),
            0x40212005 | 0x40212015 => Some(Self::Script),
            _ => None,
        }
    }
    pub(super) fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Material => l.t("MaterialInfo · 材质表", "MaterialInfo · Materials"),
            Self::Fragments => l.t("HLSL · 着色器片段", "HLSL · Shader fragments"),
            Self::Library => l.t("着色器索引", "Shader index"),
            Self::Script => l.t("RenderScript · 符号索引", "RenderScript · Symbols"),
        }
    }
    pub(super) fn decode(self, bytes: &[u8]) -> Option<String> {
        let mut r = Reader(bytes);
        let mut out = String::new();
        match self {
            Self::Material => r.materials(&mut out)?,
            Self::Fragments => r.fragments(&mut out)?,
            Self::Library => r.library(&mut out)?,
            Self::Script => r.symbols(&mut out)?,
        }
        if out.is_empty() || out.len() > OUTPUT_LIMIT {
            return None;
        }
        out.truncate(out.trim_end_matches('\n').len());
        Some(out)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (value, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(value)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }
    fn word(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }
    fn count(&mut self, max: usize) -> Option<usize> {
        let n = self.word()? as usize;
        (n <= max).then_some(n)
    }
    fn text(&mut self) -> Option<Cow<'a, str>> {
        let n = self.count(1 << 20)?;
        let mut bytes = self.take(n)?;
        // Some original HLSL comments contain a Windows-1252 en dash.
        // Keep valid UTF-8 intact, including any multibyte sequences with 0x96.
        let mut s = String::new();
        loop {
            match std::str::from_utf8(bytes) {
                Ok(text) => {
                    if s.is_empty() {
                        return clean(Cow::Borrowed(text));
                    }
                    s.push_str(text);
                    return clean(Cow::Owned(s));
                }
                Err(e) => {
                    let (prefix, rest) = bytes.split_at(e.valid_up_to());
                    s.push_str(std::str::from_utf8(prefix).ok()?);
                    bytes = rest.strip_prefix(&[0x96])?;
                    s.push('–');
                }
            }
        }
    }

    // docs/re/decal-shader-fragments/parse_all_fragments.py:15-74
    fn fragments(&mut self, out: &mut String) -> Option<()> {
        (self.word()? == 4).then_some(())?;
        let vs = self.count(65536)?;
        (vs > 0).then_some(())?;
        // VS index zero is reserved. PS starts at zero.
        for i in 1..vs {
            self.fragment(out, i, false)?;
        }
        for i in 0..self.count(65536)? {
            self.fragment(out, i, true)?;
        }
        self.0.is_empty().then_some(())
    }

    fn fragment(&mut self, out: &mut String, index: usize, pixel: bool) -> Option<()> {
        self.take(if pixel { 10 } else { 11 })?;
        let flags = self.word()?;
        let body = self.text()?;
        let helpers = self.text()?;
        let mut declarations = Vec::new();
        for _ in 0..self.count(256)? {
            declarations.push(self.text()?);
            self.take(13)?;
        }
        let mut names = Vec::new();
        if pixel {
            self.take(36)?;
            for _ in 0..self.count(64)? {
                names.push(self.text()?);
            }
        }
        let name = if flags & 2 != 0 {
            self.text()?
        } else {
            Cow::Borrowed("")
        };
        if name.is_empty()
            && body.is_empty()
            && helpers.is_empty()
            && declarations.is_empty()
            && names.is_empty()
        {
            return Some(());
        }
        let stage = if pixel { "PS" } else { "VS" };
        write!(out, "// {stage} {index}").ok()?;
        if !name.is_empty() {
            write!(out, " · {name}").ok()?;
        }
        out.push('\n');
        for metadata in declarations.iter().chain(&names) {
            for line in metadata.lines() {
                writeln!(out, "// {line}").ok()?;
            }
        }
        for source in [helpers, body] {
            if !source.is_empty() {
                out.push_str(&source);
                if !source.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
        out.push('\n');
        (out.len() <= OUTPUT_LIMIT).then_some(())
    }

    // docs/re/decal-engine-reanalysis-ida.md §11.2
    fn materials(&mut self, out: &mut String) -> Option<()> {
        (self.word()? == 1).then_some(())?;
        loop {
            let id = self.word()?;
            if id == u32::MAX {
                return self.0.is_empty().then_some(());
            }
            writeln!(out, "Material 0x{id:08X}").ok()?;
            for i in 0..self.u16()? {
                let instance = self.word()?;
                let group = self.word()?;
                writeln!(
                    out,
                    "  texture[{i}]  G {group:08X}  I {instance:08X}  sampler({}, {})",
                    self.u16()?,
                    self.u16()?
                )
                .ok()?;
            }
            let map = self.take(32)?;
            let compiled = self.take(16)?;
            for (i, entry) in map.chunks_exact(2).enumerate() {
                if entry[0] != 0 || compiled[i] != 0 {
                    writeln!(
                        out,
                        "  RT[{i}]  numPasses={}  csIndex={}  hasCompiledState={}",
                        entry[0], entry[1], compiled[i]
                    )
                    .ok()?;
                }
            }
            out.push('\n');
            (out.len() <= OUTPUT_LIMIT).then_some(())?;
        }
    }

    // parse_all_fragments.py:91-117. Only index the shader descriptions.
    // The trailing compiled cache is binary and remains available via Hex.
    fn library(&mut self, out: &mut String) -> Option<()> {
        (self.word()? == 8 && self.word()? == 0).then_some(())?;
        for _ in 0..self.count(65536)? {
            let id = self.word()?;
            let vs = self.word()?;
            let ps = self.word()?;
            let flags = self.word()?;
            write!(out, "0x{id:08X}").ok()?;
            if flags & 0x10 != 0 {
                write!(out, " · {}", self.text()?).ok()?;
            }
            writeln!(out, "  VS={vs:08X}  PS={ps:08X}").ok()?;
            loop {
                let slot = self.take(1)?[0];
                if slot == 0xff {
                    break;
                }
                write!(out, "  slot[{slot}]").ok()?;
                for stage in ["VS", "PS"] {
                    write!(out, "  {stage}[").ok()?;
                    for i in 0..self.count(256)? {
                        self.take(24)?;
                        if i != 0 {
                            out.push_str(", ");
                        }
                        write!(out, "{}", self.u16()?).ok()?;
                    }
                    out.push(']');
                }
                out.push('\n');
                (out.len() <= OUTPUT_LIMIT).then_some(())?;
            }
            out.push('\n');
            (out.len() <= OUTPUT_LIMIT).then_some(())?;
        }
        (self.word()? == 1).then_some(())
    }

    // RenderScript interleaves BE length-prefixed identifiers with opcodes.
    // Show each identifier at its byte offset without interpreting opcodes.
    fn symbols(&mut self, out: &mut String) -> Option<()> {
        let len = self.0.len();
        (self.word()? == 0 && self.word()? == 1).then_some(())?;
        self.take(8)?;
        while self.0.len() >= 4 {
            let offset = len - self.0.len();
            let mut probe = Self(self.0);
            let n = probe.word()? as usize;
            if (4..=128).contains(&n)
                && let Some(name) = probe.take(n)
                && (name[0].is_ascii_alphabetic() || name[0] == b'_')
                && name
                    .iter()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
            {
                writeln!(out, "0x{offset:08X}  {}", std::str::from_utf8(name).ok()?).ok()?;
                (out.len() <= OUTPUT_LIMIT).then_some(())?;
                *self = probe;
            } else {
                self.take(1)?;
            }
        }
        Some(())
    }
}
fn clean(text: Cow<'_, str>) -> Option<Cow<'_, str>> {
    (!text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')))
    .then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{Family, Locale, Reader};
    #[test]
    fn fragment_fields_keep_long_source_and_exclude_record_headers() {
        let mut data = vec![];
        for n in [4u32, 2] {
            data.extend(n.to_be_bytes());
        }
        data.extend([0; 11]);
        data.extend(2u32.to_be_bytes());
        let line = "Current.position = mul(In.position, modelToClip);\n";
        let source = line.repeat(12);
        for value in [source.as_bytes(), b"// helper \x96 test"] {
            data.extend((value.len() as u32).to_be_bytes());
            data.extend(value);
        }
        data.extend(1u32.to_be_bytes());
        data.extend(20u32.to_be_bytes());
        data.extend(b"float4x4 modelToClip");
        data.extend([0; 13]);
        data.extend(6u32.to_be_bytes());
        data.extend(b"NullVS");
        data.extend(1u32.to_be_bytes());
        data.extend([0; 10 + 4 + 4 + 4 + 4 + 36 + 4]);
        let decoded = Family::Fragments.decode(&data).unwrap();
        assert_eq!(
            decoded,
            format!(
                "// VS 1 · NullVS\n// float4x4 modelToClip\n// helper – test\n{}",
                source.trim_end()
            )
        );
        for n in 0..data.len() {
            assert!(Family::Fragments.decode(&data[..n]).is_none(), "{n}");
        }
        data.push(0);
        assert!(Family::Fragments.decode(&data).is_none());
        data[23..27].fill(0xff);
        assert!(Family::Fragments.decode(&data).is_none());
    }
    #[test]
    fn group_and_framing_must_agree() {
        assert!(Family::of(0x40212003).is_none());
        for group in [0x40212000, 0x40212002, 0x40212004, 0x40212005] {
            let f = Family::of(group).unwrap();
            assert_eq!(Family::of(group + 16), Some(f));
            assert_ne!(f.label(Locale(false)), f.label(Locale(true)));
            assert!(f.decode(&[0; 64]).is_none());
            assert!(f.decode(&[0xff; 64]).is_none());
        }
        let mut r = Reader(b"\0\0\0\x03\xe5\x96\x9c");
        assert_eq!(r.text().unwrap(), "喜");
        assert!(Reader(b"\0\0\0\x02a\0").text().is_none());
    }
}
