//! Produce a one-second deterministic PCM WEM for external decoder regression checks.
fn main() {
    let path = std::env::args().nth(1).expect("output .wem path");
    let samples = (0..48000)
        .flat_map(|n| {
            (((n as f64 * 440.0 / 48000.0 * std::f64::consts::TAU).sin() * 8000.0) as i16)
                .to_le_bytes()
        })
        .collect::<Vec<_>>();
    let bytes = sc_audio::pcm::encode(&samples, 1, 48000).unwrap();
    std::fs::write(path, bytes).unwrap();
}
