//! Bounded central-directory preflight before the ZIP backend allocates metadata.
use crate::{Error, Limits, Result, path::Paths};
use std::io::{Read, Seek, SeekFrom};

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes(b[i..i + 2].try_into().unwrap())
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
fn invalid(detail: &str) -> Error {
    Error::new("invalid_zip", "preflight", detail)
}

pub(crate) fn preflight<R: Read + Seek>(source: &mut R, limits: &Limits) -> Result<usize> {
    let length = source.seek(SeekFrom::End(0))?;
    if length > limits.max_archive_bytes {
        return Err(Error::new("size_limit", "preflight", "archive byte limit"));
    }
    let tail_size = length.min(65_557) as usize;
    source.seek(SeekFrom::End(-(tail_size as i64)))?;
    let mut tail = vec![0; tail_size];
    source.read_exact(&mut tail)?;
    let pos = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| {
            tail[i..i + 4] == *b"PK\x05\x06"
                && i + 22 + u16_at(&tail, i + 20) as usize == tail.len()
        })
        .ok_or_else(|| invalid("missing end of central directory"))?;
    if u16_at(&tail, pos + 4) != 0
        || u16_at(&tail, pos + 6) != 0
        || u16_at(&tail, pos + 8) != u16_at(&tail, pos + 10)
    {
        return Err(invalid("split archive"));
    }
    let eocd_start = length - tail_size as u64 + pos as u64;
    let (mut count, mut size, mut start) = (
        u16_at(&tail, pos + 10) as u64,
        u32_at(&tail, pos + 12) as u64,
        u32_at(&tail, pos + 16) as u64,
    );
    let mut central_end = eocd_start;
    if count == 65535 || size == u32::MAX as u64 || start == u32::MAX as u64 {
        source.seek(SeekFrom::Start(
            eocd_start
                .checked_sub(20)
                .ok_or_else(|| invalid("missing ZIP64 locator"))?,
        ))?;
        let mut locator = [0; 20];
        source.read_exact(&mut locator)?;
        if locator[..4] != *b"PK\x06\x07" || u32_at(&locator, 4) != 0 || u32_at(&locator, 16) != 1 {
            return Err(invalid("invalid ZIP64 locator"));
        }
        central_end = u64_at(&locator, 8);
        source.seek(SeekFrom::Start(central_end))?;
        let mut end = [0; 56];
        source.read_exact(&mut end)?;
        if end[..4] != *b"PK\x06\x06"
            || u64_at(&end, 4) != 44
            || u32_at(&end, 16) != 0
            || u32_at(&end, 20) != 0
            || u64_at(&end, 24) != u64_at(&end, 32)
            || central_end.checked_add(76) != Some(eocd_start)
        {
            return Err(invalid("invalid/extended ZIP64 end record"));
        }
        count = u64_at(&end, 32);
        size = u64_at(&end, 40);
        start = u64_at(&end, 48);
    }
    if count == 0 || count > limits.max_files as u64 || size > limits.max_zip_metadata_bytes {
        return Err(Error::new(
            "metadata_limit",
            "preflight",
            "central directory budget exceeded",
        ));
    }
    if start.checked_add(size) != Some(central_end) {
        return Err(invalid("central directory bounds"));
    }
    source.seek(SeekFrom::Start(0))?;
    let mut magic = [0; 4];
    source.read_exact(&mut magic)?;
    if magic != *b"PK\x03\x04" {
        return Err(invalid("archive has a prefix or no local header"));
    }
    source.seek(SeekFrom::Start(start))?;
    let mut paths = Paths::default();
    for _ in 0..count {
        let mut header = [0; 46];
        source.read_exact(&mut header)?;
        if header[..4] != *b"PK\x01\x02" {
            return Err(invalid("invalid central header"));
        }
        let name_len = u16_at(&header, 28) as usize;
        let extra_len = u16_at(&header, 30) as u64;
        let comment_len = u16_at(&header, 32) as u64;
        if name_len == 0 || name_len > 240 {
            return Err(invalid("invalid filename length"));
        }
        if u16_at(&header, 8) & 1 != 0 || u16_at(&header, 34) != 0 {
            return Err(invalid("encrypted or split entry"));
        }
        if !matches!(u16_at(&header, 10), 0 | 8) {
            return Err(Error::new(
                "unsupported_compression",
                "preflight",
                "only Store/Deflate supported",
            ));
        }
        let mut name = vec![0; name_len];
        source.read_exact(&mut name)?;
        let path = std::str::from_utf8(&name).map_err(|_| invalid("non-UTF-8 filename"))?;
        paths.insert(path)?;
        let mode = u32_at(&header, 38) >> 16;
        if mode & 0o170000 != 0 && mode & 0o170000 != 0o100000 {
            return Err(invalid("non-regular file"));
        }
        let end = source
            .stream_position()?
            .checked_add(extra_len + comment_len)
            .ok_or_else(|| invalid("metadata overflow"))?;
        if end > central_end {
            return Err(invalid("central header outside directory"));
        }
        source.seek(SeekFrom::Start(end))?;
    }
    if source.stream_position()? != central_end {
        return Err(invalid("central entry count/size mismatch"));
    }
    source.seek(SeekFrom::Start(0))?;
    Ok(count as usize)
}
