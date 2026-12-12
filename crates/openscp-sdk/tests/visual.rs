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
