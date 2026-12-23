use openscp_sdk::resource::instance_lod::Policy;
pub(super) fn classify(policy: &Policy, points: &[[f32; 4]], out: &mut [u8]) -> bool {
    if policy.splits > 4 || !(1..=4).contains(&policy.levels) || points.len() != out.len() {
        return false;
    }
    #[cfg(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    ))]
    let done = packed(policy, points, out);
    #[cfg(not(all(
        any(target_arch = "x86", target_arch = "x86_64"),
        target_feature = "sse2"
    )))]
    let done = 0;
    policy.classify(&points[done..], &mut out[done..])
}
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    target_feature = "sse2"
))]
fn packed(policy: &Policy, points: &[[f32; 4]], out: &mut [u8]) -> usize {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;
    // Each row holds four initialized floats. A partial last group
    // goes to select(), so the loads cannot cross a shard boundary.
    unsafe {
        let eye = policy.eye.map(|v| _mm_set1_ps(v));
        let far = _mm_set1_ps(policy.cull_sq);
        let scale = _mm_set1_ps(policy.lod_sq);
        let cuts = policy.cuts_sq.map(|v| _mm_set1_ps(v));
        for (rows, dst) in points.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
            let mut x = _mm_loadu_ps(rows[0].as_ptr());
            let mut y = _mm_loadu_ps(rows[1].as_ptr());
            let mut z = _mm_loadu_ps(rows[2].as_ptr());
            let mut unused = _mm_loadu_ps(rows[3].as_ptr());
            _MM_TRANSPOSE4_PS(&mut x, &mut y, &mut z, &mut unused);
            let square = |a, b| {
                let diff = _mm_sub_ps(a, b);
                _mm_mul_ps(diff, diff)
            };
            let x = square(eye[0], x);
            let y = square(eye[1], y);
            let z = square(eye[2], z);
            let d = if policy.splits == 0 {
                _mm_add_ps(_mm_add_ps(x, z), y)
            } else {
                _mm_add_ps(_mm_add_ps(y, z), x)
            };
            let scaled = _mm_mul_ps(d, scale);
            let mut level = _mm_setzero_si128();
            for (i, cut) in cuts[..policy.splits as usize].iter().enumerate() {
                let hit = _mm_castps_si128(_mm_cmpge_ps(scaled, *cut));
                let next = _mm_set1_epi32(i as i32 + 1);
                level = _mm_or_si128(_mm_and_si128(next, hit), _mm_andnot_si128(hit, level));
            }
            let visible = _mm_and_si128(
                _mm_castps_si128(_mm_cmplt_ps(d, far)),
                _mm_cmplt_epi32(level, _mm_set1_epi32(policy.levels as i32)),
            );
            let ids = _mm_or_si128(level, _mm_andnot_si128(visible, _mm_set1_epi32(-1)));
            let words = _mm_packs_epi32(ids, ids);
            let bytes = _mm_cvtsi128_si32(_mm_packs_epi16(words, words));
            dst.copy_from_slice(&bytes.to_le_bytes());
        }
    }
    points.len() / 4 * 4
}

#[test]
fn instance_boundaries_and_order() {
    let mut policy = Policy {
        eye: [0.; 3],
        cull_sq: 100.,
        lod_sq: 1.,
        cuts_sq: [4., 16., 36., 64.],
        splits: 4,
        levels: 4,
    };
    let mut points: Vec<_> = (0..8193)
        .map(|i| {
            [
                (i % 97) as f32 / 10.,
                (i % 79) as f32 / 10.,
                (i % 41) as f32 / 10.,
                0.,
            ]
        })
        .collect();
    for (p, v) in points
        .iter_mut()
        .zip([0., 2., 4., 6., 8., 10., f32::NAN, f32::INFINITY])
    {
        *p = [v, 0., 0., 0.];
    }
    let mut out = vec![0; points.len()];
    assert!(classify(&policy, &points, &mut out));
    assert_eq!(out[..8], [0, 1, 2, 3, 255, 255, 255, 255]);
    for splits in 0..=4 {
        policy.splits = splits;
        for levels in 1..=4 {
            policy.levels = levels;
            for n in 8190..=8193 {
                assert!(classify(&policy, &points[..n], &mut out[..n]));
                assert!(points[..n].iter().zip(&out).all(|(p, id)| {
                    let mut scalar = [0];
                    policy.classify(std::slice::from_ref(p), &mut scalar) && scalar[0] == *id
                }));
            }
        }
    }
    policy.splits = 5;
    assert!(!classify(&policy, &points, &mut out));
}
