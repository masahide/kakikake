//! Preserve the historical byte corpus for comparing pack sizes. These are
//! deterministic MT19937 fixtures seeded with one 32-bit word, never keys.
struct Sequence {
    words: [u32; 624],
    index: usize,
}

impl Sequence {
    fn new(seed: u32) -> Self {
        let mut w = [0u32; 624];
        w[0] = 19650218;
        for i in 1..624 {
            w[i] = 1812433253u32
                .wrapping_mul(w[i - 1] ^ (w[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        let mut i = 1;
        for (n, multiplier) in [(624, 1664525u32), (623, 1566083941u32)] {
            for _ in 0..n {
                let prev = w[i - 1];
                let v = w[i] ^ multiplier.wrapping_mul(prev ^ (prev >> 30));
                w[i] = if n == 624 {
                    v.wrapping_add(seed)
                } else {
                    v.wrapping_sub(i as u32)
                };
                i += 1;
                if i == 624 {
                    w[0] = w[623];
                    i = 1;
                }
            }
        }
        w[0] = 0x80000000;
        Self {
            words: w,
            index: 624,
        }
    }

    fn next(&mut self) -> u32 {
        if self.index == 624 {
            for i in 0..624 {
                let y = (self.words[i] & 0x80000000) | (self.words[(i + 1) % 624] & 0x7fffffff);
                self.words[i] = self.words[(i + 397) % 624]
                    ^ (y >> 1)
                    ^ if y & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut y = self.words[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^ (y >> 18)
    }

    fn below(&mut self, n: u32) -> u32 {
        loop {
            let x = self.next() >> n.leading_zeros();
            if x < n {
                return x;
            }
        }
    }
}

pub fn note(i: usize, edited: bool) -> Vec<u8> {
    use std::fmt::Write;
    let mut seq = Sequence::new((i * 2 + usize::from(edited)) as u32);
    let mut text = format!("SYNTHETIC-{i:05}\n");
    while text.len() < 1024 {
        let (hour, minute) = (seq.below(24), seq.below(60));
        let id = u64::from(seq.next()) | (u64::from(seq.next() >> 16) << 32);
        writeln!(
            text,
            "Next review {hour:02}:{minute:02}  task {id:012x}  draft {}",
            seq.below(1000)
        )
        .unwrap();
    }
    text.truncate(1024);
    text.into_bytes()
}

pub fn binary(i: u32) -> Vec<u8> {
    let mut seq = Sequence::new(i);
    let mut data = vec![0; 524250];
    for chunk in data.chunks_mut(4) {
        let bytes = seq.next().to_le_bytes();
        chunk.copy_from_slice(&bytes[4 - chunk.len()..]);
    }
    data
}

#[test]
fn stable_samples() {
    assert_eq!(Sequence::new(0).next(), 3626764237);
    assert!(note(0, false).starts_with(b"SYNTHETIC-00000\nNext review 12:48"));
    assert_eq!(note(4, true).len(), 1024);
    assert_ne!(note(4, true), note(4, false));
    assert_eq!(64 * binary(0).len(), 33552000);
}
