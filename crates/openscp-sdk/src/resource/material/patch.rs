// Bounded PS 3.0 insertion writer. Only fixed SDK instruction fragments and
// offline-verified register names enter this encoder. Never parse game text.
pub(super) struct Patch<'a> {
    body: &'a [u32],
    dst: &'a mut [u32],
    read: usize,
    pub len: usize,
}
fn operand(text: &str, dest: bool) -> Option<u32> {
    let neg = text.starts_with('-');
    let s = text.strip_prefix('-').unwrap_or(text);
    let (r, channels) = s.split_once('.').unwrap_or((s, "xyzw"));
    let tag = match r.as_bytes().first()? {
        b'r' => 0x80000000,
        b'c' => 0xa0000000,
        b's' => 0xa0000800,
        _ => return None,
    };
    let id = r.get(1..)?.parse::<u32>().ok()?;
    if id
        >= match tag {
            0x80000000 => 32,
            0xa0000000 => 224,
            _ => 16,
        }
        || channels.is_empty()
        || channels.len() > 4
    {
        return None;
    }
    let mut bits = tag | id;
    let mut last = 0;
    for i in 0..4 {
        if let Some(c) = channels.as_bytes().get(i) {
            last = match c {
                b'x' => 0,
                b'y' => 1,
                b'z' => 2,
                b'w' => 3,
                _ => return None,
            };
            if dest {
                bits |= 1 << (16 + last);
            }
        }
        if !dest {
            bits |= last << (16 + 2 * i);
        }
    }
    if neg {
        bits |= 1 << 24;
    }
    Some(bits)
}
impl<'a> Patch<'a> {
    pub fn new(body: &'a [u32], dst: &'a mut [u32]) -> Self {
        Self {
            body,
            dst,
            read: 0,
            len: 0,
        }
    }
    pub fn put(&mut self, v: &[u32]) -> Option<()> {
        self.dst
            .get_mut(self.len..self.len + v.len())?
            .copy_from_slice(v);
        self.len += v.len();
        Some(())
    }
    pub fn at(&mut self, end: usize) -> Option<()> {
        let v = self.body.get(self.read..end)?;
        self.put(v)?;
        self.read = end;
        Some(())
    }
    pub fn def(&mut self, n: u32, v: [f32; 4]) -> Option<()> {
        self.put(&[0x05000051, 0xa00f0000 | n])?;
        self.put(&v.map(f32::to_bits))
    }
    pub fn asm(&mut self, code: &str) -> Option<()> {
        for line in code.lines() {
            let mut words = line.split_ascii_whitespace();
            let Some(op) = words.next() else { continue };
            let (opcode, n) = match op.trim_end_matches("_sat") {
                "mov" => (1, 1),
                "add" => (2, 2),
                "mad" => (4, 3),
                "mul" => (5, 2),
                "rcp" => (6, 1),
                "rsq" => (7, 1),
                "dp3" => (8, 2),
                "min" => (10, 2),
                "max" => (11, 2),
                "exp" => (14, 1),
                "lrp" => (18, 3),
                "abs" => (35, 1),
                "texld" => (66, 2),
                "cmp" => (88, 3),
                "dsx" => (91, 1),
                "dsy" => (92, 1),
                _ => return None,
            };
            let sat = if op.ends_with("_sat") { 0x100000 } else { 0 };
            self.put(&[
                opcode | ((n + 1) << 24),
                operand(words.next()?, true)? | sat,
            ])?;
            for _ in 0..n {
                self.put(&[operand(words.next()?, false)?])?;
            }
            if words.next().is_some() {
                return None;
            }
        }
        Some(())
    }
}
#[test]
fn retail_tokens() {
    assert_eq!(operand("r0.xyw", true), Some(0x800b0000));
    assert_eq!(operand("-c27.yzww", false), Some(0xa1f9001b));
    assert_eq!(operand("s15", false), Some(0xa0e4080f));
    assert_eq!(operand("r32", false), None);
}
