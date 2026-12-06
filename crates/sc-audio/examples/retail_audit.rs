//! Read-only regression probe. Arguments: native package paths (no game launch).
use sc_audio::bank::{BANK_TYPE, Bank};
fn main() {
    let mut banks = 0;
    let mut tracks = 0;
    let mut clips = 0;
    for path in std::env::args().skip(1) {
        let package = dbpf::Package::open(&path).unwrap();
        for e in package
            .entries()
            .iter()
            .filter(|e| e.id.type_id == BANK_TYPE)
        {
            let data = package.read(e).unwrap();
            let bank = Bank::parse(&data).unwrap_or_else(|e| panic!("{path}: {e}"));
            assert_eq!(
                bank.encode().unwrap(),
                data,
                "no-op bank write must be byte-identical"
            );
            for o in &bank.objects {
                let d = bank.describe(o).unwrap();
                if o.kind == 11 {
                    tracks += 1;
                    clips += d.clips.len();
                    if let Some(c) = d.clips.first() {
                        let mut edited = bank.clone();
                        edited.set_clip(o.id, 0, c.clone()).unwrap();
                        assert_eq!(
                            edited.encode().unwrap(),
                            data,
                            "no-op clip write changed bank"
                        );
                    }
                }
            }
            banks += 1;
        }
    }
    assert!(banks > 0, "provide at least one native bank package");
    println!(
        "PASS {banks} native banks: byte-identical read/write; {tracks} tracks, {clips} clips"
    );
}
