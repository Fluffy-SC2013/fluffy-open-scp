use openscp_sdk::native_render::PerspectiveCamera;
use std::{ffi::OsStr, fs::File};

type Key = (u32, [f32; 3], [f32; 3], f32, f32);

pub fn load(path: &OsStr, dolly: bool) -> super::Result<Vec<[f32; 16]>> {
    let keys: Vec<Key> = serde_json::from_reader(File::open(path)?)?;
    sample(&keys, dolly)
}

fn sample(keys: &[Key], dolly: bool) -> super::Result<Vec<[f32; 16]>> {
    if keys.first().map(|k| k.0) != Some(0) || keys.windows(2).any(|w| w[1].0 <= w[0].0) {
        return Err("shot frames must start at zero and strictly increase".into());
    }
    let last = keys.last().unwrap().0;
    if last >= 1_000_000 {
        return Err("shot exceeds six-digit frame numbering".into());
    }
    let mut i = 0;
    (0..=last)
        .map(|frame| {
            while i + 1 < keys.len() && keys[i + 1].0 < frame {
                i += 1;
            }
            let a = keys[i];
            let b = *keys.get(i + 1).unwrap_or(&a);
            let t = (frame - a.0) as f32 / (b.0 - a.0).max(1) as f32;
            if dolly {
                let camera = |k: Key| PerspectiveCamera {
                    eye: k.1,
                    target: k.2,
                    vertical_fov_degrees: k.3,
                    roll_degrees: k.4,
                };
                return camera(a)
                    .dolly_to(camera(b), t)
                    .and_then(|c| c.reversed_matrix(16. / 9., 1., 50000.))
                    .ok_or_else(|| format!("invalid dolly at frame {frame}").into());
            }
            // Ease to rest at each authored pose. Angles are unwrapped.
            let t = t * t * (3. - 2. * t);
            let mix = |x: f32, y: f32| x * (1. - t) + y * t;
            let point = |x: [f32; 3], y: [f32; 3]| std::array::from_fn(|j| mix(x[j], y[j]));
            PerspectiveCamera {
                eye: point(a.1, b.1),
                target: point(a.2, b.2),
                vertical_fov_degrees: mix(a.3, b.3),
                roll_degrees: mix(a.4, b.4),
            }
            .reversed_matrix(16. / 9., 1., 50000.)
            .ok_or_else(|| format!("invalid camera at frame {frame}").into())
        })
        .collect()
}

#[test]
fn shot_frames() {
    let a = (0, [0., -100., 20.], [0.; 3], 55., 0.);
    let mut b = a;
    b.0 = 4;
    b.1[0] = 20.;
    let frames = sample(&[a, b], false).unwrap();
    let arc = sample(&[a, b], true).unwrap();
    assert_eq!(arc[0], frames[0]);
    assert_eq!(arc[4], frames[4]);
    assert_ne!(arc[2], frames[2]);
    assert_eq!(frames.len(), 5);
    assert_eq!(frames[0], sample(&[a], false).unwrap()[0]);
    assert_ne!(frames[2], frames[4]);
    assert!(sample(&[a, a], false).is_err());
    b.1 = [0., 100., 20.];
    assert!(sample(&[a, b], false).is_err());
}
