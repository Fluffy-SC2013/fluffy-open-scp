#![cfg(feature = "visual")]
use openscp_sdk::{
    ResourceId,
    rw4::{self, SectionType as S, writer_section as section},
    visual::*,
};
use std::io;

fn words(input: &[u32]) -> Vec<u8> {
    input.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn model(flag: u32) -> Vec<u8> {
    let mut vf = vec![0; 36];
    vf[12] = 1;
    vf[15] = 12;
    vf[28] = 2;
    let mut mat = vec![0; 68];
    for (slot, id) in [
        (45, 101),
        (0, 0),
        (1, 1),
        (flag | 2, 2),
        (3, 3),
        (4, 4),
        (5, 5),
    ] {
        mat.extend(words(&[slot, 0, id, 0, 0, 0]));
    }
    let size = mat.len() as u32;
    mat[..4].copy_from_slice(&size.to_le_bytes());
    let one = 1f32.to_bits();
    rw4::build_file(
        1,
        &[
            section(S::VERTEX_FORMAT, vf),
            section(S::BLOB, words(&[0, 0, 0, one, 0, 0, 0, one, 0])),
            section(S::VERTEX_ARRAY, words(&[0, 0, 0, 3, 8, 12, 1])),
            section(S::BLOB, vec![0, 0, 1, 0, 2, 0]),
            section(S::TRIANGLE_ARRAY, words(&[0, 0, 3, 8, 101, 4, 3])),
            section(S::MESH, words(&[40, 4, 4, 1, 1, 0, 3, 0, 3, 2])),
            section(S::MATERIAL, mat),
            section(S::MESH_MATERIAL_ASSIGNMENT, words(&[5, 1, 6])),
        ],
        &[],
    )
}

fn source(i: u32, group: u32) -> Source {
    Source {
        id: ResourceId {
            type_id: if i == 0 { RW4 } else { RASTER },
            group,
            instance: i,
        },
        origin: format!("package-{group}"),
    }
}

struct Host(Vec<u8>, u8);
impl Catalog for Host {
    fn candidates(&self, _: ResourceId, _: u32, _: u8, i: u32) -> Vec<Source> {
        match i {
            1 => vec![],
            3 => vec![source(i, 2), source(i, 1)],
            _ => vec![source(i, 1)],
        }
    }
    fn role(&self, _: ResourceId, shader: u32, slot: u8, s: &Source) -> Role {
        assert_eq!(shader, 101);
        if s.id.instance == 7 {
            Role::Ui
        } else {
            building40(slot)
        }
    }
    fn read(&self, s: &Source) -> io::Result<Vec<u8>> {
        let n = match s.id.instance {
            0 => return Ok(self.0.clone()),
            4 => return Ok(vec![1, 2]),
            6 | 7 => 2,
            _ => 1,
        };
        Ok(
            rw4::RasterImage::build_raw_bgra(n, n, &vec![self.1; (n * n * 4) as usize], false)
                .unwrap()
                .to_bytes(),
        )
    }
}

#[test]
fn stable_manifest_with_ambiguous_missing_and_flagged_slots() {
    for flag in [0, 0x400] {
        let h = Host(model(flag), 1);
        let s = scene(source(0, 0), &h).unwrap();
        assert_eq!(s.manifest, scene(source(0, 0), &h).unwrap().manifest);
        assert_eq!(s.meshes[0].triangles, [[0, 1, 2]]);
        let Material::Known { shader, slots } = &s.manifest[0].data else {
            panic!()
        };
        assert_eq!(*shader, 101);
        assert_eq!(slots.len(), 6);
        assert_eq!(slots[0].texture, Resolution::Unbound);
        assert_eq!(slots[1].texture, Resolution::Missing);
        assert_eq!(slots[2].slot_raw, flag | 2);
        assert_eq!(
            slots[3].texture,
            Resolution::Ambiguous(vec![source(3, 1), source(3, 2)])
        );
        assert!(matches!(slots[4].texture, Resolution::Invalid(..)));
        let Resolution::Ready(a) = &slots[5].texture else {
            panic!()
        };
        assert_eq!(a.role, Role::Interior);
        assert_eq!(a.source, source(5, 1));
    }
}

#[test]
fn proposals_are_pinned_to_binding_and_hash() {
    let mut h = Host(model(0), 1);
    let s = scene(source(0, 0), &h).unwrap();
    let r = s.replacement(&h, 5, 2, source(6, 1)).unwrap();
    assert_ne!(r.original.sha256, r.candidate.sha256);
    assert_eq!(r.original.role, Role::Normal);
    for slot in [0, 1, 3, 4, 6] {
        assert!(s.replacement(&h, 5, slot, source(6, 1)).is_err());
    }
    for id in [2, 7] {
        assert!(s.replacement(&h, 5, 2, source(id, 1)).is_err());
    }
    h.1 = 2;
    assert!(matches!(
        s.replacement(&h, 5, 2, source(6, 1)),
        Err(Error::Changed)
    ));
    h.1 = 1;
    h.0.clear();
    assert!(matches!(
        s.replacement(&h, 5, 2, source(6, 1)),
        Err(Error::Changed)
    ));
}

#[test]
fn unknown_layout_preserved_and_corruption_rejected() {
    let mut data = model(0);
    let f = rw4::Rw4File::parse(&data).unwrap();
    let p = f.section(6).unwrap().pos as usize;
    data[p + 68] = 44;
    let s = scene(source(0, 0), &Host(data.clone(), 0)).unwrap();
    assert_eq!(
        s.manifest[0].data,
        Material::Raw(f.payload(&data, 6).unwrap().to_vec())
    );
    for (section, offset) in [(5, 12), (7, 8), (3, 0)] {
        let mut damaged = data.clone();
        let p = f.section(section).unwrap().pos as usize + offset;
        damaged[p..p + 4].fill(255);
        assert!(scene(source(0, 0), &Host(damaged, 0)).is_err());
    }
    data[32..36].fill(255);
    assert!(scene(source(0, 0), &Host(data, 0)).is_err());
}

#[cfg(feature = "hdpack")]
mod archive {
    use super::*;
    use openscp_sdk::hdpack::{Archive, Error as PackError, Limits, write};
    use std::io::{Cursor, Read, Seek, SeekFrom};
    const LIMITS: Limits = Limits {
        entries: 4,
        texture_bytes: 512,
        archive_bytes: 4096,
    };

    fn fixture() -> (Host, Scene, Vec<Replacement>) {
        let h = Host(model(0x400), 1);
        let scene = scene(source(0, 0), &h).unwrap();
        let proposals = [5, 2].map(|slot| scene.replacement(&h, 5, slot, source(6, 1)).unwrap());
        (h, scene, proposals.into())
    }

    fn pack(h: &Host, p: &[Replacement]) -> Vec<u8> {
        let mut out = Vec::new();
        let size = write(&mut out, source(0, 0), h, p, LIMITS).unwrap();
        assert_eq!(size, out.len() as u64);
        out
    }

    #[cfg(feature = "llm-offline")]
    #[test]
    fn offline_tools_use_native_mesh_material_and_archive_readers() {
        use openscp_sdk::package;
        use openscp_sdk::{
            extension_host::{OfflineInputs, sdk_tools_for},
            extensions::ToolEffect,
        };
        use serde_json::{Value, json};
        use std::path::PathBuf;
        use std::time::{Duration, Instant};
        let (host, _, proposals) = fixture();
        let dir = std::env::var_os("TMP")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/sdk-llm-tools-20270101")
            });
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("offline-model-{}.package", std::process::id()));
        let entries = [package::OverlayEntry::new(source(0, 0).id, model(0x400))];
        std::fs::write(
            &path,
            package::write_uncompressed_overlay(&entries).unwrap(),
        )
        .unwrap();
        let tools = sdk_tools_for(
            "test",
            OfflineInputs {
                package: Some(std::sync::Arc::new(package::Package::open(&path).unwrap())),
                asset: Some(model(0x400)),
                hdpack: Some(pack(&host, &proposals)),
                ..Default::default()
            },
        )
        .unwrap();
        let mut ctx = tools.context("test", None, Instant::now() + Duration::from_secs(30));
        let mut read = |id: &str, args: Value| {
            ctx.grant(id, 1, ToolEffect::Read).unwrap();
            let call = ctx
                .bind(
                    &format!("{}_v1", id.replace('.', "_")),
                    "test",
                    args.to_string().as_bytes(),
                )
                .unwrap();
            ctx.execute(&call).outcome.unwrap().data
        };
        assert_eq!(
            read("openscp.rw4.sections", json!({"resource":"asset"}))["sections"]["total"],
            8
        );
        assert_eq!(
            read("openscp.rw4.mesh", json!({"resource":"asset","section":5})),
            json!({"vertices":3,"triangles":1})
        );
        let slots = read(
            "openscp.rw4.material",
            json!({"resource":"asset","section":6}),
        );
        assert_eq!(slots["rows"][2]["rawSlot"], 0x402);
        assert_eq!(
            read("openscp.hdpack.inspect", json!({}))["bindings"]["total"],
            2
        );
        let scene = read(
            "openscp.visual.scene",
            json!({"model":"2F4E681B:00000000:00000000"}),
        );
        assert_eq!(scene["meshes"], 1);
        assert_eq!(scene["slots"]["total"], 6);
        drop(ctx);
        drop(tools);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn deterministic_random_access_with_pinned_bindings() {
        let (h, s, mut p) = fixture();
        let bytes = pack(&h, &p);
        p.reverse();
        assert_eq!(bytes, pack(&h, &p));
        let mut a = Archive::open(Cursor::new(bytes), LIMITS).unwrap();
        assert_eq!(a.model(), (s.model.id, s.sha256));
        assert_eq!(a.entries()[0].slot, 2);
        assert_eq!(a.texture(&s, 5, 1).unwrap(), None);
        for slot in [5, 2] {
            assert_eq!(
                a.texture(&s, 5, slot).unwrap().unwrap(),
                h.read(&source(6, 1)).unwrap()
            );
        }
        let changed = scene(source(0, 0), &Host(model(0x400), 2)).unwrap();
        assert_eq!(
            a.texture(&changed, 5, 2).unwrap_err().code(),
            "visual.source_changed"
        );
    }

    #[test]
    fn rejects_forged_and_duplicate_records_and_caps_sizes() {
        let (h, _, mut p) = fixture();
        let bytes = pack(&h, &p);
        for limits in [
            Limits {
                entries: 1,
                ..LIMITS
            },
            Limits {
                texture_bytes: 2,
                ..LIMITS
            },
            Limits {
                archive_bytes: bytes.len() as u64 - 1,
                ..LIMITS
            },
        ] {
            assert!(matches!(
                Archive::open(Cursor::new(&bytes), limits),
                Err(PackError::Limit)
            ));
            assert!(matches!(
                write(io::sink(), source(0, 0), &h, &p, limits),
                Err(PackError::Limit)
            ));
        }
        p.push(p[0].clone());
        assert!(matches!(
            write(io::sink(), source(0, 0), &h, &p, LIMITS),
            Err(PackError::Duplicate)
        ));
        p.pop();
        p[0].candidate.sha256[0] ^= 1;
        assert_eq!(
            write(io::sink(), source(0, 0), &h, &p, LIMITS)
                .unwrap_err()
                .code(),
            "visual.source_changed"
        );
    }

    #[test]
    fn verifies_metadata_eagerly_and_payloads_lazily() {
        let (h, s, p) = fixture();
        let mut bytes = pack(&h, &p);
        for end in [0, 56, bytes.len() - 1] {
            assert!(Archive::open(Cursor::new(&bytes[..end]), LIMITS).is_err());
        }
        bytes[20] ^= 1;
        assert!(matches!(
            Archive::open(Cursor::new(&bytes), LIMITS),
            Err(PackError::Digest)
        ));
        bytes[20] ^= 1;
        bytes[56] ^= 1;
        let mut a = Archive::open(Cursor::new(bytes), LIMITS).unwrap();
        assert!(a.texture(&s, 5, 5).unwrap().is_some());
        assert!(matches!(a.texture(&s, 5, 2), Err(PackError::Digest)));
    }

    // Represent a 4 GiB hole after the first payload without allocating it.
    struct Sparse(Cursor<Vec<u8>>, u64);
    const GAP: u64 = 1 << 32;
    impl Read for Sparse {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            self.0.read(b)
        }
    }
    impl Seek for Sparse {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            match pos {
                SeekFrom::End(0) => Ok(self.0.seek(pos)? + GAP),
                SeekFrom::Start(n) if n >= self.1 + GAP => {
                    Ok(self.0.seek(SeekFrom::Start(n - GAP))? + GAP)
                }
                SeekFrom::Start(0) => self.0.seek(pos),
                _ => Err(io::ErrorKind::InvalidInput.into()),
            }
        }
    }

    #[test]
    fn reads_second_texture_above_four_gib() {
        use sha2::{Digest, Sha256};
        let (h, s, p) = fixture();
        let mut bytes = pack(&h, &p);
        let cut = Archive::open(Cursor::new(&bytes), LIMITS)
            .unwrap()
            .entries()[1]
            .offset;
        let end = bytes.len() - 32;
        let start = end - 2 * 106;
        bytes[start + 98..start + 106].copy_from_slice(&(cut - 56 + GAP).to_le_bytes());
        let hash = Sha256::new()
            .chain_update(&bytes[..56])
            .chain_update(&bytes[start..end])
            .finalize();
        bytes[end..].copy_from_slice(&hash);
        let limits = Limits {
            texture_bytes: GAP + 512,
            archive_bytes: GAP + 4096,
            ..LIMITS
        };
        let mut a = Archive::open(Sparse(Cursor::new(bytes), cut), limits).unwrap();
        assert_eq!(a.entries()[1].offset, GAP + cut);
        assert_eq!(
            a.texture(&s, 5, 5).unwrap().unwrap(),
            h.read(&source(6, 1)).unwrap()
        );
    }
}
