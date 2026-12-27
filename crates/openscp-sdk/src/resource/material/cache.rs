//! Process-local CPU bytecode only. No handles survive device reset.
//! A new DLL starts empty. Identity includes the exact body and water policy.
use super::material_profile;
use std::collections::VecDeque;

struct Entry {
    words: Vec<u32>,
    input: usize,
    compact: bool,
}
#[derive(Default)]
pub struct ShaderCache {
    entries: VecDeque<Entry>,
    used: usize,
}
impl ShaderCache {
    pub fn compile(
        &mut self,
        body: &[u32],
        out: &mut [u32],
        compact: bool,
        available_mb: u32,
    ) -> usize {
        self.resolve(body, out, compact, available_mb, material_profile)
    }
    fn resolve(
        &mut self,
        body: &[u32],
        out: &mut [u32],
        compact: bool,
        available_mb: u32,
        build: impl FnOnce(&[u32], &mut [u32], bool) -> usize,
    ) -> usize {
        // Conservative x86 limits in DWORDs. Unknown headroom means bypass.
        let budget = match available_mb {
            0..=127 => 0,
            128..=255 => 32768,
            _ => 262144,
        };
        if budget == 0 {
            *self = Self::default();
            return build(body, out, compact);
        }
        self.trim(budget);
        if let Some(index) = self.entries.iter().rposition(|entry| {
            entry.input == body.len()
                && entry.compact == compact
                && &entry.words[..entry.input] == body
        }) {
            // A frequent pass must survive a stream of one-off permutations.
            // Move the Vec handle only. The allocated bytecode stays in place.
            if index + 1 < self.entries.len() {
                let entry = self.entries.remove(index).unwrap();
                self.entries.push_back(entry);
            }
            let result = &self.entries.back().unwrap().words[body.len()..];
            if result.len() > out.len() {
                return 0;
            }
            out[..result.len()].copy_from_slice(result);
            return result.len();
        }
        let n = build(body, out, compact);
        if n == 0 || body.len() + n > budget || self.entries.try_reserve(1).is_err() {
            return n;
        }
        let mut words = Vec::new();
        if words.try_reserve_exact(body.len() + n).is_err() || words.capacity() > budget {
            return n;
        }
        words.extend_from_slice(body);
        words.extend_from_slice(&out[..n]);
        self.trim(budget - words.capacity());
        if self.entries.len() == 128 {
            self.used -= self.entries.pop_front().unwrap().words.capacity();
        }
        self.used += words.capacity();
        self.entries.push_back(Entry {
            words,
            input: body.len(),
            compact,
        });
        n
    }
    fn trim(&mut self, budget: usize) {
        while self.used > budget {
            self.used -= self.entries.pop_front().unwrap().words.capacity();
        }
    }
}
#[test]
fn hot_pass_survives_streaming_replacements() {
    let mut cache = ShaderCache::default();
    let mut out = [0; 16];
    let fill = |input: &[u32], out: &mut [u32], _: bool| {
        out[0] = input[0];
        1
    };
    cache.resolve(&[0], &mut out, false, 512, fill);
    for n in 1..=512 {
        cache.resolve(&[n], &mut out, false, 512, fill);
        assert_eq!(
            cache.resolve(&[0], &mut out, false, 512, |_, _, _| panic!()),
            1
        );
        assert_eq!(out[0], 0);
    }
    assert_eq!(cache.entries.len(), 128);
}
#[test]
fn cold_warm_profile_change_and_pressure() {
    let mut cache = ShaderCache::default();
    let mut out = [0; 2048];
    let build = |input: &[u32], out: &mut [u32], compact: bool| {
        out.fill(input[0] + u32::from(compact));
        2048
    };
    cache.resolve(&[7], &mut out, false, 512, build);
    out.fill(0);
    assert_eq!(
        cache.resolve(&[7], &mut out, false, 512, |_, _, _| panic!()),
        2048
    );
    assert_eq!(out[0], 7);
    cache.resolve(&[7], &mut out, true, 512, build);
    assert_eq!(out[0], 8);
    for i in 0..200 {
        cache.resolve(&[i; 1496], &mut out, false, 512, build);
        assert_eq!(out[0], i);
        assert!(cache.used <= 262144);
    }
    assert_eq!(cache.entries.len(), 73);
    cache.resolve(&[42], &mut out, false, 128, build);
    assert!(cache.used <= 32768);
    cache.resolve(&[42], &mut out, false, 0, build);
    assert_eq!((out[0], cache.used, cache.entries.len()), (42, 0, 0));
}
