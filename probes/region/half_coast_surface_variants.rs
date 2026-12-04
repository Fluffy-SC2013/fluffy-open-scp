use dbpf::{OverlayEntry, Package, ResourceId};
use sha2::{Digest, Sha256};

// Each tuple identifies a retail graphics quality library, its identical decal
// program and the ten world-to-UV DEF components in its lot/overlay programs.
const LIBRARIES: [(u32, &str, usize, [usize; 10]); 3] = [
    (
        0,
        "eaab68aac08119bb9855024a81970e8899b3f4dd812e6ab6bf602fdbace01657",
        0x51eef8,
        [
            0x5c594c, 0x5c7dff, 0x5caf16, 0x5cdeb5, 0x5d0bd8, 0x5d37a3, 0x5d63a2, 0x5da91b,
            0x5de328, 0x5e91ee,
        ],
    ),
    (
        1,
        "bb13caf3f9689f8aa233bab86fd5781b0bb9ca42ac3a727a1edbcc0862290f72",
        0x51ec5b,
        [
            0x5db5d3, 0x5ddbda, 0x5e0fa9, 0x5e4380, 0x5e74ff, 0x5ea506, 0x5ed555, 0x5f1f5a,
            0x5f5ea3, 0x601385,
        ],
    ),
    (
        3,
        "a2ae3db91b1a52320b76458eb975aeb46c430e5b7975711204d0fc1d451aab4c",
        0x520aed,
        [
            0x5feb81, 0x601420, 0x604a9f, 0x608126, 0x60b54d, 0x60e7e4, 0x611ac3, 0x616604,
            0x61a54d, 0x6280a7,
        ],
    ),
];

pub fn complete(app: &Package) -> Result<Vec<OverlayEntry>, Box<dyn std::error::Error>> {
    let mut entries = super::city_surface_resources::candidate(app, 8192, 1024)?;
    let rt = entries[0].id;
    let shader = entries[1].id;
    let retail_rt = app.read(app.entry(rt).ok_or("missing retail RT library")?)?;
    let retail_shader = app.read(app.entry(shader).ok_or("missing retail shader library")?)?;
    let decal = 0x520a6b..0x520a6b + 2576;
    for (instance, hash, start, fields) in LIBRARIES {
        let sid = ResourceId { instance, ..shader };
        let mut bytes = app.read(app.entry(sid).ok_or("missing shader quality variant")?)?;
        if format!("{:x}", Sha256::digest(&bytes)) != hash
            || bytes[start..start + decal.len()] != retail_shader[decal.clone()]
        {
            return Err("unexpected shader quality variant".into());
        }
        bytes[start..start + decal.len()].copy_from_slice(&entries[1].data[decal.clone()]);
        for pos in fields {
            if bytes[pos..pos + 4] != (1f32 / 2048.).to_le_bytes() {
                return Err("unexpected lot UV operand".into());
            }
            bytes[pos..pos + 4].copy_from_slice(&(1f32 / 8192.).to_le_bytes());
        }
        entries.push(OverlayEntry::new(sid, bytes));
        let rid = ResourceId { instance, ..rt };
        let mut bytes = app.read(app.entry(rid).ok_or("missing render targets")?)?;
        let expected = if instance == 0 {
            "ea6b9c63784c78d14afc3973ab2aa0c2e3a097d8954f503ee2b47132a52539cc"
        } else {
            "0775f180d8b0d83e3b5861f6c68b58c4719e712e3e4fce9acd815dfa0b82d9a9"
        };
        if format!("{:x}", Sha256::digest(&bytes)) != expected {
            return Err("unexpected RT quality variant".into());
        }
        // All 17 named dimensions have identical offsets. Quality zero has
        // different format flags in regionCityRoads which must be preserved.
        for pos in [
            0xc93, 0xcd0, 0xd05, 0xd3b, 0xd73, 0xdaa, 0xde4, 0xe1e, 0xe58, 0xe92, 0xecc, 0xf09,
            0xf46, 0xf83, 0xff0, 0x1027, 0x153d,
        ] {
            if bytes[pos..pos + 8] != retail_rt[pos..pos + 8] {
                return Err("unexpected RT dimensions".into());
            }
            bytes[pos..pos + 8].copy_from_slice(&entries[0].data[pos..pos + 8]);
        }
        entries.push(OverlayEntry::new(rid, bytes));
    }
    Ok(entries)
}
