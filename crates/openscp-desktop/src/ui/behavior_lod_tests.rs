use super::{Locale, compact, encode_header, generate, json};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

#[test]
fn studio_lod_header_matches_json_stringify() {
    let header = encode_header(&json!([-0.0, 1.0, 0.000001, 1e-7, 1e21, 0.1f32])).unwrap();
    assert_eq!(header.len() % 4, 0);
    assert_eq!(
        std::str::from_utf8(&header).unwrap().trim_end_matches(' '),
        "[0,1,0.000001,1e-7,1e+21,0.10000000149011612]"
    );
}

#[test]
fn studio_lod_glb_chain_matches_original_worker() {
    // Non-alphabetical keys and omitted first byteOffset exercise stringify
    // property order as well as integer-valued bounds and BIN alignment.
    let mut header = br#"{"asset":{"version":"2.0"},"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}],"accessors":[{"bufferView":0,"componentType":5126,"count":25,"type":"VEC3","min":[0,0,0],"max":[4,4,0]},{"bufferView":1,"componentType":5123,"count":96,"type":"SCALAR"}],"bufferViews":[{"buffer":0,"byteLength":300},{"buffer":0,"byteLength":192,"byteOffset":300}],"buffers":[{"byteLength":492}]}"#.to_vec();
    header.resize(header.len().next_multiple_of(4), b' ');
    let n = header.len() as u32;
    let mut glb: Vec<_> = [0x46546c67, 2, 28 + n + 492, n, 0x4e4f534a]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    glb.extend(header);
    glb.extend([492, 0x004e4942].into_iter().flat_map(u32::to_le_bytes));
    for i in 0..25 {
        let p = [(i % 5) as f32, (i / 5) as f32, 0.];
        glb.extend(p.into_iter().flat_map(f32::to_le_bytes));
    }
    for i in 0..16 {
        let a = i + i / 4;
        let quad = [a, a + 1, a + 6, a, a + 6, a + 5];
        glb.extend(quad.into_iter().flat_map(u16::to_le_bytes));
    }
    // simplifyBuildingMesh.ts + meshoptimizer@1.1.1, feeding each output
    // into the next level exactly as the workbench does.
    let hashes = [
        "7280b75ad3d475631c42745b75326e3d63cb7adb64207c50f6c1572a66dad6fd",
        "af5f0c18ff11d3f9890ac0111732ca7a3674c94da2d1ef4d413b86d1bc5d3174",
        "4fd4cb2e4f86b3ef4df1cb4399b46060da2976a8e09635c0dbbc8d8286de1d44",
    ];
    for (level, hash) in (2..=4).zip(hashes) {
        glb = compact(&glb, level).unwrap().unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&glb)), hash, "LOD{level}");
    }
}

#[test]
#[ignore = "OPENSCP_STUDIO_LOD_REFERENCE contains one directory per original LOD1..4.lotm chain"]
fn studio_lod_saved_containers_match_original_worker() {
    let root = PathBuf::from(std::env::var_os("OPENSCP_STUDIO_LOD_REFERENCE").unwrap());
    let (folder, service, project) = super::super::super::tests::isolated();
    fs::create_dir_all(folder.join("assets/models")).unwrap();
    let mut cases = 0;
    for fixture in fs::read_dir(root).unwrap() {
        let fixture = fixture.unwrap().path();
        if !fixture.is_dir() {
            continue;
        }
        let src = fs::read(fixture.join("LOD1.lotm")).unwrap();
        let primary = format!("assets/models/{:x}.lotm", Sha256::digest(&src));
        fs::write(folder.join(&primary), src).unwrap();
        let levels = generate(&service, &project, &primary, vec![], Locale(false)).unwrap();
        assert_eq!(levels.len(), 3, "{}", fixture.display());
        for (level, asset) in (2..=4).zip(&levels) {
            let expected = fs::read(fixture.join(format!("LOD{level}.lotm"))).unwrap();
            let bytes = fs::read(folder.join(asset.as_str().unwrap())).unwrap();
            let hash = format!("{:x}", Sha256::digest(&expected));
            assert_eq!(asset, &format!("assets/models/{hash}.lotm"));
            assert!(bytes == expected, "{} LOD{level}", fixture.display());
            eprintln!("{} LOD{level} {} {hash}", fixture.display(), bytes.len());
        }
        cases += 1;
    }
    assert_ne!(cases, 0);
}
