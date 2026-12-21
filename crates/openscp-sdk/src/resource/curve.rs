// The retail engine requests eight length and curvature samples for each
// cubic. Store only numeric results. Rebuilding a mesh still registers props.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct CurveInput {
    pub controls: [u32; 12],
    pub length: u32,
    pub offset: u32,
    pub fp_mode: u32,
}
#[derive(Clone, Copy)]
pub struct CurveSamples {
    pub distance: [f32; 8],
    pub curvature: [f32; 8],
}
// Four ways per set keep neighbouring cubics from evicting each other.
// Fixed allocation, round-robin victims, exact equality even on a hash collision.
const WAYS: usize = 4;
const SETS: usize = 1024;
#[derive(Clone, Default)]
struct Set {
    entries: [Option<(CurveInput, CurveSamples)>; WAYS],
    next: usize,
}
pub struct CurveCache(Vec<Set>);
impl CurveCache {
    pub fn bounded() -> Self {
        Self(vec![Set::default(); SETS])
    }
    fn index(&self, key: &CurveInput) -> usize {
        let mut h = key.length ^ key.offset.rotate_left(13) ^ key.fp_mode;
        for x in key.controls {
            h = (h ^ x).wrapping_mul(16777619);
        }
        ((h ^ (h >> 16)) as usize) % self.0.len()
    }
    pub fn get(&self, key: &CurveInput) -> Option<CurveSamples> {
        self.0[self.index(key)]
            .entries
            .iter()
            .flatten()
            .find(|(k, _)| k == key)
            .map(|(_, data)| *data)
    }
    pub fn insert(&mut self, key: CurveInput, data: CurveSamples) {
        let i = self.index(&key);
        let set = &mut self.0[i];
        if let Some((_, old)) = set.entries.iter_mut().flatten().find(|(k, _)| *k == key) {
            *old = data;
            return;
        }
        set.entries[set.next] = Some((key, data));
        set.next = (set.next + 1) % WAYS;
    }
}

#[test]
fn controls_and_offset_are_bit_exact() {
    let mut c = CurveCache::bounded();
    let mut k = CurveInput {
        controls: [0; 12],
        length: 0,
        offset: 0,
        fp_mode: 0,
    };
    c.insert(
        k,
        CurveSamples {
            distance: [2.; 8],
            curvature: [3.; 8],
        },
    );
    assert_eq!(c.get(&k).unwrap().distance, [2.; 8]);
    k.controls[11] = (-0f32).to_bits();
    assert!(c.get(&k).is_none());
    k.controls[11] = 0;
    k.offset = 1;
    assert!(c.get(&k).is_none());
}

#[test]
fn collisions_keep_four_distinct_curves() {
    let mut cache = CurveCache::bounded();
    let keys: Vec<_> = (0..100_000)
        .map(|length| CurveInput {
            controls: [0; 12],
            length,
            offset: 0,
            fp_mode: 0,
        })
        .filter(|k| cache.index(k) == 0)
        .take(5)
        .collect();
    assert_eq!(keys.len(), 5);
    for k in &keys[..4] {
        cache.insert(
            *k,
            CurveSamples {
                distance: [k.length as f32; 8],
                curvature: [0.; 8],
            },
        );
    }
    for k in &keys[..4] {
        assert_eq!(cache.get(k).unwrap().distance[0], k.length as f32);
    }
    cache.insert(keys[4], cache.get(&keys[3]).unwrap());
    assert!(cache.get(&keys[0]).is_none());
    assert!(cache.get(&keys[1]).is_some());
}
