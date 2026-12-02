//! Complete the retail runtime RenderScript (`0x40212005`), authored RenderScript (`0x40212015`),
//! and compiled D3D9 pixel-cache (`0x40212004`) families for expanded cities.
//!
//! Two structural bugs occur on 4096 m / 8192 m maps when `0x0469A3F7` is absent or incomplete:
//! 1. `UpdatePhysicsMap` (`0x00BEC1B0`) divides `controlMap4Cpu.width / physicsFace`; retail `512`
//!    yields stride `0` on a `1024`-face collision grid and `16 m × 16 m` texels on `8192 m` maps
//!    (causing blocky `16 m` stair-step footprints and missed diagonal road centers).
//! 2. Retail `copyControlMapToHeightMap` samples `A8R8G8B8` RG-split height (`R * 1 + G / 255`) with
//!    hardware `D3DTEXF_LINEAR`, interpolating `R` and `G` independently across every `8.031 m`
//!    coarse-byte wrap boundary (`255 <-> 0`) and causing speckled terrain punch-through even on
//!    completely flattened terrain. Upgrading `controlMap*` to `2048 × 2048`, switching `s14` to
//!    `D3DTEXF_POINT`, and decoding the 4 surrounding texels in `float32` before road-weighted
//!    bilinear interpolation eliminates both artifacts while keeping valid integer strides for
//!    `256`, `512`, and `1024` physics grids.

use dbpf::{OverlayEntry, Package, ResourceId};
use sha2::{Digest, Sha256};

const WIDTHS: [(usize, u32); 17] = [
    (0xc93, 512),
    (0xcd0, 512),
    (0xd05, 1024),
    (0xd3b, 1024),
    (0xd73, 1024),
    (0xdaa, 1024),
    (0xde4, 512),
    (0xe1e, 256),
    (0xe58, 128),
    (0xe92, 64),
    (0xecc, 32),
    (0xf09, 512),
    (0xf46, 256),
    (0xf83, 128),
    (0xff0, 1024),
    (0x1027, 1024),
    (0x153d, 2048),
];

const SHADER_TABLE_SHA256: [[&str; 2]; 4] = [
    [
        "eaab68aac08119bb9855024a81970e8899b3f4dd812e6ab6bf602fdbace01657",
        "0a1cf385ec92c330403d32d839f827f77c354dc93136ea9cfb68cfcf710929bf",
    ],
    [
        "bb13caf3f9689f8aa233bab86fd5781b0bb9ca42ac3a727a1edbcc0862290f72",
        "502c766e96d6a76830dbc746c33c1cba5ca1f88bccecce872eae21cba04f6a54",
    ],
    [
        "035809139022ad4ce9b023e7179c1e6659ab12dabd6de217546b5b9442c636cb",
        "3d565acad079919876f3cd13ca94c6aac2d800fa23f6297b1595e0b6eebb3ead",
    ],
    [
        "a2ae3db91b1a52320b76458eb975aeb46c430e5b7975711204d0fc1d451aab4c",
        "d92f85f4904609e63acd4b3d190e1096a84f7ae9539c0de801b0f1a5505f2ebe",
    ],
];

/// Retail `copyControlMapToHeightMap` instruction body (120 bytes, `def c0 .. end`).
const STOCK_COPY_CONTROL_INSNS: [u8; 120] = [
    0x51, 0x00, 0x00, 0x05, 0x00, 0x00, 0x0f, 0xa0, 0x81, 0x80, 0x80, 0x3b, 0x00, 0x00, 0x80, 0x39,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x02, 0x05, 0x00, 0x00, 0x80,
    0x00, 0x00, 0x23, 0x90, 0x1f, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x90, 0x0e, 0x08, 0x0f, 0xa0,
    0x42, 0x00, 0x00, 0x03, 0x00, 0x00, 0x2f, 0x80, 0x00, 0x00, 0xe4, 0x90, 0x0e, 0x08, 0xe4, 0xa0,
    0x04, 0x00, 0x00, 0x04, 0x00, 0x00, 0x21, 0x80, 0x00, 0x00, 0x55, 0x80, 0x00, 0x00, 0x00, 0xa0,
    0x00, 0x00, 0x00, 0x80, 0x04, 0x00, 0x00, 0x04, 0x00, 0x08, 0x21, 0x80, 0x00, 0x00, 0xaa, 0x80,
    0x00, 0x00, 0x55, 0xa1, 0x00, 0x00, 0x00, 0x80, 0x01, 0x00, 0x00, 0x02, 0x00, 0x08, 0x2e, 0x80,
    0x00, 0x00, 0xaa, 0xa0, 0xff, 0xff, 0x00, 0x00,
];

/// Compiled `ps_3_0` 4-tap `float32` `dp3` RG-decode + `(1 + 7*B)` road-weighted bilinear body
/// (572 bytes). Combined with `ps_3_0` (4 B) + `0xFFFE` pad comment (16 B) + original `CTAB`
/// (148 B), total size is 740 bytes (`0x02E4`), matching the retail pixel-cache slot byte-for-byte.
const PATCHED_COPY_CONTROL_INSNS: [u8; 572] = [
    0x51, 0x00, 0x00, 0x05, 0x00, 0x00, 0x0f, 0xa0, 0x00, 0x00, 0x00, 0x45, 0x00, 0x00, 0x00, 0xbf,
    0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0x3a, 0x51, 0x00, 0x00, 0x05, 0x01, 0x00, 0x0f, 0xa0,
    0x00, 0x00, 0x80, 0x3f, 0x81, 0x80, 0x80, 0x3b, 0x00, 0x00, 0x80, 0xb9, 0x00, 0x00, 0x00, 0x00,
    0x51, 0x00, 0x00, 0x05, 0x02, 0x00, 0x0f, 0xa0, 0x00, 0x00, 0x00, 0x3a, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xe0, 0x40, 0x00, 0x00, 0x80, 0x3f, 0x1f, 0x00, 0x00, 0x02, 0x05, 0x00, 0x00, 0x80,
    0x00, 0x00, 0x03, 0x90, 0x1f, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x90, 0x0e, 0x08, 0x0f, 0xa0,
    0x04, 0x00, 0x00, 0x04, 0x00, 0x00, 0x03, 0x80, 0x00, 0x00, 0xe4, 0x90, 0x00, 0x00, 0x00, 0xa0,
    0x00, 0x00, 0x55, 0xa0, 0x13, 0x00, 0x00, 0x02, 0x00, 0x00, 0x0c, 0x80, 0x00, 0x00, 0x44, 0x80,
    0x02, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x80, 0x00, 0x00, 0xee, 0x81, 0x00, 0x00, 0xe4, 0x80,
    0x02, 0x00, 0x00, 0x03, 0x00, 0x00, 0x03, 0x80, 0x00, 0x00, 0xe4, 0x80, 0x00, 0x00, 0xaa, 0xa0,
    0x05, 0x00, 0x00, 0x03, 0x01, 0x00, 0x03, 0x80, 0x00, 0x00, 0xe4, 0x80, 0x00, 0x00, 0xff, 0xa0,
    0x42, 0x00, 0x00, 0x03, 0x01, 0x00, 0x0f, 0x80, 0x01, 0x00, 0xe4, 0x80, 0x0e, 0x08, 0xe4, 0xa0,
    0x01, 0x00, 0x00, 0x02, 0x02, 0x00, 0x01, 0x80, 0x01, 0x00, 0xaa, 0x80, 0x08, 0x00, 0x00, 0x03,
    0x01, 0x00, 0x01, 0x80, 0x01, 0x00, 0xe4, 0x80, 0x01, 0x00, 0xe4, 0xa0, 0x04, 0x00, 0x00, 0x04,
    0x03, 0x00, 0x03, 0x80, 0x00, 0x00, 0xe4, 0x80, 0x00, 0x00, 0xff, 0xa0, 0x00, 0x00, 0xff, 0xa0,
    0x04, 0x00, 0x00, 0x04, 0x04, 0x00, 0x0f, 0x80, 0x00, 0x00, 0x44, 0x80, 0x02, 0x00, 0x00, 0xa0,
    0x02, 0x00, 0x14, 0xa0, 0x42, 0x00, 0x00, 0x03, 0x03, 0x00, 0x0f, 0x80, 0x03, 0x00, 0xe4, 0x80,
    0x0e, 0x08, 0xe4, 0xa0, 0x01, 0x00, 0x00, 0x02, 0x02, 0x00, 0x08, 0x80, 0x03, 0x00, 0xaa, 0x80,
    0x08, 0x00, 0x00, 0x03, 0x01, 0x00, 0x08, 0x80, 0x03, 0x00, 0xe4, 0x80, 0x01, 0x00, 0xe4, 0xa0,
    0x42, 0x00, 0x00, 0x03, 0x03, 0x00, 0x0f, 0x80, 0x04, 0x00, 0xe4, 0x80, 0x0e, 0x08, 0xe4, 0xa0,
    0x42, 0x00, 0x00, 0x03, 0x04, 0x00, 0x0f, 0x80, 0x04, 0x00, 0xee, 0x80, 0x0e, 0x08, 0xe4, 0xa0,
    0x01, 0x00, 0x00, 0x02, 0x02, 0x00, 0x02, 0x80, 0x03, 0x00, 0xaa, 0x80, 0x08, 0x00, 0x00, 0x03,
    0x01, 0x00, 0x02, 0x80, 0x03, 0x00, 0xe4, 0x80, 0x01, 0x00, 0xe4, 0xa0, 0x01, 0x00, 0x00, 0x02,
    0x02, 0x00, 0x04, 0x80, 0x04, 0x00, 0xaa, 0x80, 0x08, 0x00, 0x00, 0x03, 0x01, 0x00, 0x04, 0x80,
    0x04, 0x00, 0xe4, 0x80, 0x01, 0x00, 0xe4, 0xa0, 0x04, 0x00, 0x00, 0x04, 0x02, 0x00, 0x0f, 0x80,
    0x02, 0x00, 0xe4, 0x80, 0x02, 0x00, 0xaa, 0xa0, 0x02, 0x00, 0xff, 0xa0, 0x05, 0x00, 0x00, 0x03,
    0x00, 0x00, 0x03, 0x80, 0x01, 0x00, 0xe8, 0x80, 0x02, 0x00, 0xe8, 0x80, 0x04, 0x00, 0x00, 0x04,
    0x01, 0x00, 0x03, 0x80, 0x01, 0x00, 0xed, 0x80, 0x02, 0x00, 0xed, 0x80, 0x00, 0x00, 0xe4, 0x81,
    0x04, 0x00, 0x00, 0x04, 0x00, 0x00, 0x03, 0x80, 0x00, 0x00, 0xaa, 0x80, 0x01, 0x00, 0xe4, 0x80,
    0x00, 0x00, 0xe4, 0x80, 0x12, 0x00, 0x00, 0x04, 0x01, 0x00, 0x01, 0x80, 0x00, 0x00, 0xff, 0x80,
    0x00, 0x00, 0x55, 0x80, 0x00, 0x00, 0x00, 0x80, 0x12, 0x00, 0x00, 0x04, 0x01, 0x00, 0x06, 0x80,
    0x00, 0x00, 0xaa, 0x80, 0x02, 0x00, 0xf4, 0x80, 0x02, 0x00, 0xe0, 0x80, 0x12, 0x00, 0x00, 0x04,
    0x02, 0x00, 0x01, 0x80, 0x00, 0x00, 0xff, 0x80, 0x01, 0x00, 0xaa, 0x80, 0x01, 0x00, 0x55, 0x80,
    0x06, 0x00, 0x00, 0x02, 0x00, 0x00, 0x01, 0x80, 0x02, 0x00, 0x00, 0x80, 0x05, 0x00, 0x00, 0x03,
    0x00, 0x08, 0x01, 0x80, 0x00, 0x00, 0x00, 0x80, 0x01, 0x00, 0x00, 0x80, 0x01, 0x00, 0x00, 0x02,
    0x00, 0x08, 0x0e, 0x80, 0x02, 0x00, 0x55, 0xa0, 0xff, 0xff, 0x00, 0x00,
];

pub fn complete(app: &Package, frozen_surface: &[u8]) -> Result<Vec<u8>, String> {
    let frozen = dbpf::memory::entries(frozen_surface).map_err(|e| e.to_string())?;
    let mut rows: Vec<OverlayEntry> = frozen
        .iter()
        .map(|r| OverlayEntry::new(r.id, r.data.clone()))
        .collect();
    for quality in 0..4 {
        let key = ResourceId {
            type_id: 0x0469a3f7,
            group: 0x40212005,
            instance: quality,
        };
        let raw = app
            .read(app.entry(key).ok_or("Missing retail runtime RT family")?)
            .map_err(|e| e.to_string())?;
        let expected = if quality == 0 {
            "5fa00d7cb68eb74f2050363960b093b384a4638ad4bf0f074965a25f9fd2d6ae"
        } else {
            "a86d923ac6e41762cd7b49924fe4a680ad6679c006b1e4ae1071a80056813c6a"
        };
        if format!("{:x}", Sha256::digest(&raw)) != expected {
            return Err("Unsupported runtime RenderScript revision".into());
        }
        let mut data = raw.clone();
        for (offset, width) in WIDTHS {
            for axis in 0..2 {
                let at = offset + axis * 4;
                data[at..at + 4].copy_from_slice(&width.to_be_bytes());
            }
        }
        validate(&data, 1024)?;
        // Only dimensions may differ. Shader programs and existing surface rows stay unchanged.
        let mut restored = data.clone();
        for (offset, _) in WIDTHS {
            restored[offset..offset + 8].copy_from_slice(&raw[offset..offset + 8]);
        }
        if restored != raw || rows.iter().any(|r| r.id == key) {
            return Err("Runtime RT patch conflict".into());
        }
        rows.push(OverlayEntry::new(key, data));
    }
    let bytes = crate::half_coast::write_overlay(&rows)?;
    let readback = dbpf::memory::entries(&bytes).map_err(|e| e.to_string())?;
    if rows.len() != readback.len()
        || rows
            .iter()
            .any(|r| !readback.iter().any(|x| x.id == r.id && x.data == r.data))
    {
        return Err("Runtime surface readback failed".into());
    }
    Ok(bytes)
}

fn find_unique_prefixed(data: &[u8], name: &[u8]) -> Result<usize, String> {
    let prefix = (name.len() as u32).to_be_bytes();
    let matches: Vec<usize> = data
        .windows(name.len())
        .enumerate()
        .filter(|(i, s)| *s == name && *i >= 4 && data[*i - 4..*i] == prefix)
        .map(|(i, _)| i)
        .collect();
    if matches.len() != 1 {
        return Err(format!(
            "Ambiguous runtime render target {:?}",
            String::from_utf8_lossy(name)
        ));
    }
    Ok(matches[0])
}

fn patch_renderscript_family(
    mut data: Vec<u8>,
    eco: u32,
    control: u32,
) -> Result<Vec<u8>, String> {
    let targets: [(&[u8], u32); 17] = [
        (b"combinedEcoMapRT", eco),
        (b"combinedContourMapRT", eco),
        (b"controlMapRT", control),
        (b"controlMapRT2", control),
        (b"controlMapDepth", control),
        (b"controlMap4Cpu", control),
        (b"controlMapRT_Mip1", control / 2),
        (b"controlMapRT_Mip2", control / 4),
        (b"controlMapRT_Mip3", control / 8),
        (b"controlMapRT_Mip4", control / 16),
        (b"controlMapRT_Mip5", control / 32),
        (b"controlMapDepth_Mip1", control / 2),
        (b"controlMapDepth_Mip2", control / 4),
        (b"controlMapDepth_Mip3", control / 8),
        (b"grassXYNormalRT", 1024),
        (b"grassXYColorRT", 1024),
        (b"regionCityRoads", 2048),
    ];
    for (name, side) in targets {
        let at = find_unique_prefixed(&data, name)? + name.len() + 16;
        if at + 8 > data.len() {
            return Err("Truncated RenderScript RT record".into());
        }
        data[at..at + 4].copy_from_slice(&side.to_be_bytes());
        data[at + 4..at + 8].copy_from_slice(&side.to_be_bytes());
    }

    // Switch sampler s14 (`controlMapSampler`) in `bindCurrentHeightMapAsTarget` from
    // D3DTEXF_LINEAR (2, 2, 2) to D3DTEXF_POINT (1, 1, 1) so hardware never interpolates
    // `A8R8G8B8` R and G channels independently across 8.031 m coarse-byte wrap boundaries.
    let pass_name_pos = find_unique_prefixed(&data, b"bindCurrentHeightMapAsTarget")?;
    let name_hdr = pass_name_pos - 4;
    if name_hdr < 40 {
        return Err("Unexpected bindCurrentHeightMapAsTarget offset".into());
    }
    let expected_s14 = [
        0x00, 0x00, 0x00, 0x0e, // s14 (big-endian 14)
        0x01, 0x00, 0x00, 0x00, // address mode
        0x02, 0x00, 0x00, 0x00, // minFilter = LINEAR
        0x02, 0x00, 0x00, 0x00, // magFilter = LINEAR
        0x02, 0x00, 0x00, 0x00, // mipFilter = LINEAR
    ];
    let s14_at = name_hdr - 38;
    if data.get(s14_at..s14_at + expected_s14.len()) != Some(expected_s14.as_slice()) {
        return Err("Unexpected controlMapSampler filter state before bindCurrentHeightMapAsTarget".into());
    }
    for f_idx in 0..3 {
        let f_at = s14_at + 8 + f_idx * 4;
        data[f_at..f_at + 4].copy_from_slice(&1u32.to_le_bytes());
    }

    for physics_side in [256, 512, 1024] {
        validate(&data, physics_side)?;
    }
    Ok(data)
}

fn patch_shader_library(mut data: Vec<u8>, city_meters: u32) -> Result<Vec<u8>, String> {
    // 1. Replace `copyControlMapToHeightMap` in-place inside its exact 740-byte (`0x02E4`) slot.
    let copy_hits: Vec<usize> = data
        .windows(STOCK_COPY_CONTROL_INSNS.len())
        .enumerate()
        .filter_map(|(i, s)| (s == STOCK_COPY_CONTROL_INSNS).then_some(i))
        .collect();
    if copy_hits.len() != 1 {
        return Err("Expected unique copyControlMapToHeightMap shader".into());
    }
    let insn_at = copy_hits[0];
    let slot_end = insn_at + STOCK_COPY_CONTROL_INSNS.len();
    if slot_end < 744 {
        return Err("Truncated copyControlMapToHeightMap shader record".into());
    }
    let slot_start = slot_end - 740;
    if u32::from_be_bytes(data[slot_start - 4..slot_start].try_into().unwrap()) != 740
        || data[slot_start..slot_start + 4] != [0x00, 0x03, 0xff, 0xff]
    {
        return Err("Unexpected copyControlMapToHeightMap container header".into());
    }
    // Locate original 148-byte CTAB comment right before `insn_at` and preserve it verbatim.
    let mut p = slot_start + 4;
    let mut ctab_range = None;
    while p < insn_at {
        let tok = u32::from_le_bytes(data[p..p + 4].try_into().unwrap());
        if (tok & 0xffff) != 0xfffe {
            return Err("Malformed comment block in copyControlMapToHeightMap".into());
        }
        let step = 4 * (1 + (tok >> 16) as usize);
        if p + 8 <= insn_at && &data[p + 4..p + 8] == b"CTAB" {
            ctab_range = Some(p..p + step);
        }
        p += step;
    }
    let ctab_range = ctab_range.ok_or("Missing CTAB in copyControlMapToHeightMap")?;
    let ctab = data[ctab_range].to_vec();
    if ctab.len() != 148 || 4 + 16 + ctab.len() + PATCHED_COPY_CONTROL_INSNS.len() != 740 {
        return Err("Unexpected copyControlMapToHeightMap CTAB size".into());
    }
    let mut replacement = Vec::with_capacity(740);
    replacement.extend_from_slice(&[0x00, 0x03, 0xff, 0xff]);
    replacement.extend_from_slice(&0x0003_fffeu32.to_le_bytes());
    replacement.extend_from_slice(b"CCM4\0\0\0\0\0\0\0\0");
    replacement.extend_from_slice(&ctab);
    replacement.extend_from_slice(&PATCHED_COPY_CONTROL_INSNS);
    debug_assert_eq!(replacement.len(), 740);
    data[slot_start..slot_end].copy_from_slice(&replacement);

    // 2. Patch `controlDecalPS` horizontal world-to-UV (`1 / city_meters`) and clip half-extent (`city_meters / 2`).
    let inv_2048 = (1.0f32 / 2048.0).to_le_bytes();
    let inv_city = (1.0f32 / city_meters as f32).to_le_bytes();
    let half_city = ((city_meters / 2) as f32).to_le_bytes();
    let mut decal_patched = 0usize;
    let mut lot_uv_patched = 0usize;

    let mut pos = 0usize;
    while pos + 12 <= data.len() {
        let Some(rel) = data[pos..].windows(6).position(|w| w == [0x00, 0x03, 0xff, 0xff, 0xfe, 0xff]) else {
            break;
        };
        let ps = pos + rel;
        pos = ps + 4;
        if ps + 12 > data.len() || &data[ps + 8..ps + 12] != b"DBUG" {
            continue;
        }
        let mut ip = ps + 4;
        let mut valid_comments = true;
        while ip + 4 <= data.len() {
            let tok = u32::from_le_bytes(data[ip..ip + 4].try_into().unwrap());
            if (tok & 0xffff) != 0xfffe {
                break;
            }
            let step = 4 * (1 + (tok >> 16) as usize);
            if step <= 4 || ip + step > data.len() {
                valid_comments = false;
                break;
            }
            ip += step;
        }
        if !valid_comments || ip + 24 > data.len() {
            continue;
        }
        let comments = &data[ps + 4..ip];
        let has_control_decal = comments.windows(13).any(|w| w == b"controlMapTex")
            && comments.windows(13).any(|w| w == b"cameraToWorld");
        if has_control_decal {
            let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
            if ip + 0x150 > data.len()
                || word(ip) != 0x0500_0051
                || word(ip + 4) != 0xa00f_0001
                || data[ip + 8..ip + 12] != inv_2048
                || word(ip + 0x0c) != 0.5f32.to_bits()
                || word(ip + 0x20) != 0.5f32.to_bits()
                || word(ip + 0x98) != 0xa000_0002
                || word(ip + 0x14c) != 0xa0aa_0003
            {
                return Err("Unexpected controlDecalPS layout".into());
            }
            data[ip + 0x98..ip + 0x9c].copy_from_slice(&0xa055_0001u32.to_le_bytes());
            data[ip + 0x20..ip + 0x24].copy_from_slice(&half_city);
            data[ip + 0x14c..ip + 0x150].copy_from_slice(&0xa000_0002u32.to_le_bytes());
            data[ip + 8..ip + 12].copy_from_slice(&inv_city);
            decal_patched += 1;
            continue;
        }

        // 3. Patch lot / overlay / selection horizontal `heightMapUV` & `topDownUV` (`1/2048 -> 1/city_meters`).
        let has_uv_symbol = comments.windows(11).any(|w| w == b"heightMapUV")
            || comments.windows(9).any(|w| w == b"topDownUV");
        if has_uv_symbol {
            let mut cur = ip;
            while cur + 24 <= data.len()
                && u32::from_le_bytes(data[cur..cur + 4].try_into().unwrap()) == 0x0500_0051
            {
                for comp in 0..4 {
                    let at = cur + 8 + comp * 4;
                    if data[at..at + 4] == inv_2048 {
                        data[at..at + 4].copy_from_slice(&inv_city);
                        lot_uv_patched += 1;
                    }
                }
                cur += 24;
            }
        }
    }

    if decal_patched != 1 || lot_uv_patched != 12 {
        return Err(format!(
            "Unexpected shader UV patch counts (decal={decal_patched}, lot_uv={lot_uv_patched})"
        ));
    }
    Ok(data)
}

/// Build self-contained `0x0469A3F7` RenderScript (`0x40212005`, `0x40212015`) and compiled
/// shader-library (`0x40212004`) entries for an expanded city (`4096 m` or `8192 m`).
/// Stock `2048 m` cities return an empty set so retail resources stay untouched.
pub fn surface_entries(app: &Package, city_meters: u32) -> Result<Vec<OverlayEntry>, String> {
    if city_meters <= 2048 {
        return Ok(Vec::new());
    }
    if !matches!(city_meters, 4096 | 8192) {
        return Err(format!("Unsupported expanded city size {city_meters}"));
    }
    let eco = city_meters / 16;
    let control = 2048u32;
    let mut entries = Vec::with_capacity(12);

    for (group, q0_sha, q123_sha) in [
        (
            0x4021_2005u32,
            "5fa00d7cb68eb74f2050363960b093b384a4638ad4bf0f074965a25f9fd2d6ae",
            "a86d923ac6e41762cd7b49924fe4a680ad6679c006b1e4ae1071a80056813c6a",
        ),
        (
            0x4021_2015u32,
            "ea6b9c63784c78d14afc3973ab2aa0c2e3a097d8954f503ee2b47132a52539cc",
            "0775f180d8b0d83e3b5861f6c68b58c4719e712e3e4fce9acd815dfa0b82d9a9",
        ),
    ] {
        for quality in 0..4u32 {
            let key = ResourceId {
                type_id: 0x0469_a3f7,
                group,
                instance: quality,
            };
            let raw = app
                .read(app.entry(key).ok_or("Missing retail RenderScript resource")?)
                .map_err(|e| e.to_string())?;
            let expected = if quality == 0 { q0_sha } else { q123_sha };
            let actual = format!("{:x}", Sha256::digest(&raw));
            if actual != expected {
                return Err(format!("Unsupported retail RenderScript {key}: {actual}"));
            }
            let patched = patch_renderscript_family(raw, eco, control)?;
            entries.push(OverlayEntry::new(key, patched));
        }
    }

    for quality in 0..4u32 {
        let key = ResourceId {
            type_id: 0x0469_a3f7,
            group: 0x4021_2004,
            instance: quality,
        };
        let raw = app
            .read(app.entry(key).ok_or("Missing retail shader library")?)
            .map_err(|e| e.to_string())?;
        let actual = format!("{:x}", Sha256::digest(&raw));
        if !SHADER_TABLE_SHA256[quality as usize].contains(&actual.as_str()) {
            return Err(format!("Unsupported retail shader library {key}: {actual}"));
        }
        let patched = patch_shader_library(raw, city_meters)?;
        entries.push(OverlayEntry::new(key, patched));
    }

    Ok(entries)
}

/// Merge [`surface_entries`] into an assembled map package when `city_meters > 2048`.
pub fn with_surface_targets(map: &[u8], app: &Package, city_meters: u32) -> Result<Vec<u8>, String> {
    let extra = surface_entries(app, city_meters)?;
    if extra.is_empty() {
        return Ok(map.to_vec());
    }
    let mut rows = dbpf::memory::entries(map).map_err(|e| e.to_string())?;
    for item in extra {
        rows.retain(|r| r.id != item.id);
        rows.push(item);
    }
    crate::half_coast::write_overlay(&rows)
}

pub fn validate(data: &[u8], physics_side: u32) -> Result<(), String> {
    let find = |name: &[u8]| -> Result<usize, String> {
        Ok(find_unique_prefixed(data, name)? + name.len() + 16)
    };
    for name in [b"controlMapRT".as_slice(), b"controlMapRT2", b"controlMap4Cpu"] {
        let at = find(name)?;
        let word = |at| {
            data.get(at..at + 4)
                .and_then(|v| v.try_into().ok())
                .map(u32::from_be_bytes)
                .ok_or("Truncated RT size".to_string())
        };
        let (w, h) = (word(at)?, word(at + 4)?);
        if physics_side == 0 || w < physics_side || w != h || w % physics_side != 0 {
            return Err("Runtime control / physics sampling stride is invalid".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_the_observed_512_control_for_1024_collision_grid() {
        let mut data = Vec::new();
        for name in [b"controlMapRT".as_slice(), b"controlMapRT2", b"controlMap4Cpu"] {
            data.extend((name.len() as u32).to_be_bytes());
            data.extend(name);
            data.extend([0u8; 16]);
            data.extend(512u32.to_be_bytes());
            data.extend(512u32.to_be_bytes());
        }
        assert!(validate(&data, 1024).is_err());
        assert!(validate(&data, 512).is_ok());
    }

    #[test]
    fn float32_four_tap_decode_eliminates_rg_coarse_wrap_spikes_and_curb_punch_through() {
        // Encode normalized height h in [0, 1] using Maxis `copyHeightMapToRG` / `roadMaskPS` math.
        let encode_rg = |z_meters: f32, road_mask_b: u8| -> [u8; 4] {
            let h = ((z_meters + 1024.0) / 2048.0).clamp(0.0, 1.0);
            let scaled = h * 255.0;
            let r = scaled.floor();
            let g = ((scaled - r) * 255.0).floor();
            [r as u8, g as u8, road_mask_b, 255]
        };
        let decode_4tap = |t: [[u8; 4]; 4], fx: f32, fy: f32| -> f32 {
            let mut h = [0.0f32; 4];
            let mut w = [0.0f32; 4];
            for i in 0..4 {
                let r = f32::from(t[i][0]) / 255.0;
                let g = f32::from(t[i][1]) / 255.0;
                let b = f32::from(t[i][2]) / 255.0;
                h[i] = (r + g / 255.0) - b * (0.5 / 2048.0);
                w[i] = 1.0 + 7.0 * b;
            }
            let hwx0 = h[0] * w[0] + fx * (h[1] * w[1] - h[0] * w[0]);
            let hwx1 = h[2] * w[2] + fx * (h[3] * w[3] - h[2] * w[2]);
            let wx0 = w[0] + fx * (w[1] - w[0]);
            let wx1 = w[2] + fx * (w[3] - w[2]);
            let num = hwx0 + fy * (hwx1 - hwx0);
            let den = wx0 + fy * (wx1 - wx0);
            (num / den) * 2048.0 - 1024.0
        };

        // Coarse-byte boundary K = 104 -> z_K = -1024 + 104 * (2048 / 255) = -188.73726 m.
        // Flat plateau at z_flat = z_K + 0.03 m (R=104, G=0), road at z_flat - 0.10 m (R=103, G=251, B=255).
        let z_k = -1024.0 + 104.0 * (2048.0 / 255.0);
        let z_flat = z_k + 0.03;
        let tex_flat = encode_rg(z_flat, 0);
        let tex_road = encode_rg(z_flat - 0.10, 255);
        assert_eq!(tex_flat[0], 104);
        assert_eq!(tex_road[0], 103);

        // Hardware 8-bit UNORM linear filter rounding R_lerp independently of G_lerp produces > 3.5 m spike,
        // whereas 4-tap float32 decode stays smoothly below z_flat with zero coarse-wrap spike.
        let z_edge = decode_4tap([tex_road, tex_road, tex_flat, tex_flat], 0.5, 0.5);
        assert!(
            z_edge < z_flat - 0.45 && z_edge > z_flat - 0.65,
            "unexpected decoded edge height {z_edge} vs flat {z_flat}"
        );

        // Cut-bank curb test: 2 road texels at z_flat (-0.60 m depressed) next to 2 +2.0 m cut-bank texels.
        // Plain unweighted average would lift the vertex to z_flat + 0.70 m (punching through the road!),
        // whereas `(1 + 7*B)` keeps the vertex safely below the road surface (`< z_flat - 0.25 m`).
        let tex_cut = encode_rg(z_flat + 2.0, 0);
        let z_curb = decode_4tap([tex_road, tex_road, tex_cut, tex_cut], 0.5, 0.5);
        assert!(
            z_curb < z_flat - 0.25,
            "curb vertex {z_curb} must stay below road surface {z_flat}"
        );
    }

    #[test]
    fn surface_entries_patch_all_twelve_retail_app_resources_for_8192_and_4096() {
        let Ok(dir) = std::env::var("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        let app_path = std::path::Path::new(&dir).join("SimCity_App.package");
        if !app_path.is_file() {
            return;
        }
        let app = Package::open(&app_path).unwrap();
        assert!(surface_entries(&app, 2048).unwrap().is_empty());
        for city_meters in [4096u32, 8192] {
            let entries = surface_entries(&app, city_meters).unwrap();
            assert_eq!(entries.len(), 12);
            for row in &entries {
                if row.id.group == 0x4021_2005 || row.id.group == 0x4021_2015 {
                    for phys in [256u32, 512, 1024] {
                        validate(&row.data, phys).unwrap();
                    }
                }
            }
        }
    }
}
