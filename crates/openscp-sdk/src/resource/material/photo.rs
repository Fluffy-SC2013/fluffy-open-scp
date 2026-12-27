//! Retail 40212004 sky, effects and foliage. Match stripped SM3 bodies
//! (including END) independently of debug data, language and quality tier.
use super::{Patch, body_hash};

#[derive(Clone, Copy)]
pub(super) enum Layer {
    Sky(usize),
    Plume(usize, &'static str),
}
use Layer::*;

const PIXEL: &[(usize, u64, Layer)] = &[
    // Skirt and atmosphere table, region and city.
    (154, 0x53570c9b1ef6cb9e, Sky(146)),
    (160, 0x758037326a818166, Sky(151)),
    (191, 0xf1a66ba603c51e1c, Sky(183)),
    (191, 0xdaa7e2762b9d32f6, Sky(183)),
    // Animated tile, soft-depth, unlit and normal-lit effects. Exclude
    // adjacent globalDataView, depth output, fire and generic sprite passes.
    (37, 0x8540e627d0bd0b96, Plume(29, "r0")),
    (209, 0xec331650d7628be9, Plume(105, "r1")),
    (79, 0xa10b30168937ad10, Plume(71, "r0")),
    (190, 0x708ffff5fa2c9fe8, Plume(182, "r0")),
];

pub(super) fn candidate(words: usize) -> bool {
    PIXEL.iter().any(|p| p.0 == words)
}

pub(super) fn lookup(words: usize, hash: u64) -> Option<Layer> {
    PIXEL
        .iter()
        .find(|p| (p.0, p.1) == (words, hash))
        .map(|p| p.2)
}

pub(super) fn apply(p: &mut Patch, layer: Layer) -> Option<()> {
    match layer {
        Sky(site) => {
            // Scale blue daylight only. A red sunset, black night or neutral
            // overcast sky contributes no blue-minus-red signal.
            p.def(218, [0.66, 0.88, 1.08, 4.0])?;
            p.at(site)?;
            p.asm(
                "add r30.x r0.z -r0.x
                   mul_sat r30.x r30.x c218.w
                   mul r29.xyz r0 c218
                   lrp r28.xyz r30.x r29 r0
                   mov r0.xyz r28",
            )
        }
        Plume(site, rgb) => {
            // Ease low coverage and give the dense core more definition
            // before the engine's soft-depth fade. Gate by chroma so bright
            // coloured sparks retain their authored colour and opacity.
            p.def(218, [1.0, -4.0, -2.0, 3.0])?;
            p.def(219, [0.46, 0.14, 0.92, 0.0])?;
            p.at(site)?;
            p.asm(&format!(
                "max r30.x {rgb}.x {rgb}.y
                 max r30.x r30.x {rgb}.z
                 min r30.y {rgb}.x {rgb}.y
                 min r30.y r30.y {rgb}.z
                 add r30.x r30.x -r30.y
                 mad_sat r30.x r30.x c218.y c218.x
                 mov_sat r30.y {rgb}.w
                 mad r30.z r30.y c218.z c218.w
                 mul r30.z r30.z r30.y
                 mul r30.z r30.z r30.y
                 mul r30.w r30.x c219.x
                 lrp r28.w r30.w r30.z {rgb}.w
                 mad r29.x r30.y c219.y c219.z
                 mul r29.xyz {rgb} r29.x
                 lrp r28.xyz r30.x r29 {rgb}
                 mov {rgb} r28"
            ))
        }
    }
}

// treeParticle{Standard,Forest}TransformVS, including variants carrying
// projected Z/W to the per-pixel depth pass. Excludes simulation agents,
// tree shadows, picking and unrelated impostors sharing the same literal.
const TREE: &[(usize, u64, usize)] = &[
    (243, 0xeb157db2fa64d55c, 10),
    (257, 0x2e8e1863315aab49, 10),
    (263, 0xd51793e8117895b2, 10),
    (364, 0x518114e5871c8966, 26),
    (378, 0x269dbc3ebdcdc168, 26),
    (384, 0xdaf2598677de8515, 26),
    (405, 0xd32074a25ce87888, 22),
    (419, 0x51a6af1fb9ec6cdc, 22),
    (425, 0x0e2b72cd6a85c946, 22),
    (277, 0xc65e10a254962d64, 10),
    (439, 0x8b52b044615e6caa, 28),
];

/// Remove only the cardDepth.y * clip.w * -1e-5 displacement. Its fixed
/// NDC shift can exceed the entire building/forest depth gap at distance.
/// The original card projection, per-pixel relief and wind remain in use.
pub fn correct_tree_depth(body: &mut [u32]) -> bool {
    if !TREE.iter().any(|p| p.0 == body.len()) {
        return false;
    }
    let hash = body_hash(body);
    let Some(&(_, _, slot)) = TREE.iter().find(|p| (p.0, p.1) == (body.len(), hash)) else {
        return false;
    };
    if body[slot] != (-1e-5f32).to_bits() {
        return false;
    }
    body[slot] = 0;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_photo_to_known_programs() {
        for &(n, hash, layer) in PIXEL {
            assert!(super::super::material_candidate(n));
            assert!(lookup(n, hash).is_some() && lookup(n, hash ^ 1).is_none());
            let body = vec![0; n];
            let mut out = [0; 320];
            let mut p = Patch::new(&body, &mut out);
            apply(&mut p, layer).unwrap();
            p.at(n).unwrap();
            assert!(p.len > n && p.len <= n + 80);
            assert!(apply(&mut Patch::new(&body, &mut [0; 8]), layer).is_none());
        }
        for &(n, _, slot) in TREE {
            let mut body = vec![0; n];
            body[slot] = (-1e-5f32).to_bits();
            let before = body.clone();
            assert!(!correct_tree_depth(&mut body));
            assert_eq!(before, body);
        }
    }
}
