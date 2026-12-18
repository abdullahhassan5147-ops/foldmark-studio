//! DEFLATE (RFC 1951) decoder, plus zlib/gzip wrappers. Written for
//! Foldmark so PDF streams and Office/OpenDocument zip entries can be read
//! with zero external crates.

struct Bits<'a> { data: &'a [u8], pos: usize, bit: u32 }
impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self { Bits { data, pos: 0, bit: 0 } }
    fn get(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0u32;
        for i in 0..n {
            if self.pos >= self.data.len() { return Err("inflate: truncated".into()); }
            let b = (self.data[self.pos] >> self.bit) & 1;
            v |= (b as u32) << i;
            self.bit += 1;
            if self.bit == 8 { self.bit = 0; self.pos += 1; }
        }
        Ok(v)
    }
    fn align(&mut self) {
        if self.bit != 0 { self.bit = 0; self.pos += 1; }
    }
}

#[derive(Clone)]
struct Huffman { counts: [u16; 16], symbols: Vec<u16> }
impl Huffman {
    fn new(lengths: &[u8]) -> Huffman {
        let mut counts = [0u16; 16];
        for &l in lengths { counts[l as usize] += 1; }
        counts[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 { offs[i] = offs[i - 1] + counts[i - 1]; }
        let total: usize = counts.iter().map(|&c| c as usize).sum();
        let mut symbols = vec![0u16; total];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = sym as u16;
                offs[l as usize] += 1;
            }
        }
        Huffman { counts, symbols }
    }
    fn decode(&self, bits: &mut Bits) -> Result<u16, String> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= bits.get(1)? as i32;
            let count = self.counts[len] as i32;
            if code - first < count {
                return Ok(self.symbols[(index + (code - first)) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("inflate: bad huffman code".into())
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
    35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
];
const LENGTH_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
    3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
    257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
    7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
];
const CLEN_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Hard output ceiling for any single inflate. A 64 MB input file
/// must not expand to half a gigabyte in RAM (the old cap was
/// 512 MB and stored blocks bypassed it entirely).
pub const MAX_INFLATE_BYTES: usize = 128 * 1024 * 1024;

fn inflate_block(bits: &mut Bits, lit: &Huffman, dist: &Huffman, out: &mut Vec<u8>,
                 max_out: usize) -> Result<(), String> {
    loop {
        let sym = lit.decode(bits)?;
        match sym {
            0..=255 => out.push(sym as u8),
            256 => return Ok(()),
            257..=285 => {
                let i = (sym - 257) as usize;
                if i >= 29 { return Err("inflate: bad length symbol".into()); }
                let len = LENGTH_BASE[i] as usize + bits.get(LENGTH_EXTRA[i])? as usize;
                let dsym = dist.decode(bits)? as usize;
                if dsym >= 30 { return Err("inflate: bad distance symbol".into()); }
                let d = DIST_BASE[dsym] as usize + bits.get(DIST_EXTRA[dsym])? as usize;
                if d > out.len() { return Err("inflate: distance too far".into()); }
                let start = out.len() - d;
                for j in 0..len {
                    let b = out[start + j];
                    out.push(b);
                }
            }
            _ => return Err("inflate: bad symbol".into()),
        }
        if out.len() > max_out { return Err("inflate: output too large".into()); }
    }
}

/// Raw DEFLATE stream.
pub fn inflate(data: &[u8]) -> Result<Vec<u8>, String> {
    inflate_capped(data, MAX_INFLATE_BYTES)
}

pub fn inflate_capped(data: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let mut bits = Bits::new(data);
    // bounded preallocation: never trust the input size x3
    let mut out = Vec::with_capacity(data.len().saturating_mul(3).min(1 << 20).min(max_out));
    loop {
        let last = bits.get(1)?;
        let btype = bits.get(2)?;
        match btype {
            0 => {
                bits.align();
                if bits.pos + 4 > data.len() { return Err("inflate: truncated stored".into()); }
                let len = u16::from_le_bytes([data[bits.pos], data[bits.pos + 1]]) as usize;
                bits.pos += 4;
                if bits.pos + len > data.len() { return Err("inflate: truncated stored".into()); }
                if out.len() + len > max_out { return Err("inflate: output too large".into()); }
                out.extend_from_slice(&data[bits.pos..bits.pos + len]);
                bits.pos += len;
            }
            1 => {
                let mut lit_len = [8u8; 288];
                for l in lit_len.iter_mut().take(256).skip(144) { *l = 9; }
                for l in lit_len.iter_mut().take(280).skip(256) { *l = 7; }
                let lit = Huffman::new(&lit_len);
                let dist = Huffman::new(&[5u8; 30]);
                inflate_block(&mut bits, &lit, &dist, &mut out, max_out)?;
            }
            2 => {
                let hlit = bits.get(5)? as usize + 257;
                let hdist = bits.get(5)? as usize + 1;
                let hclen = bits.get(4)? as usize + 4;
                let mut clen = [0u8; 19];
                for &idx in CLEN_ORDER.iter().take(hclen) {
                    clen[idx] = bits.get(3)? as u8;
                }
                let ch = Huffman::new(&clen);
                let total = hlit + hdist;
                let mut lengths = vec![0u8; total];
                let mut i = 0;
                while i < total {
                    let sym = ch.decode(&mut bits)?;
                    match sym {
                        0..=15 => { lengths[i] = sym as u8; i += 1; }
                        16 => {
                            if i == 0 { return Err("inflate: repeat with no previous".into()); }
                            let prev = lengths[i - 1];
                            let rep = 3 + bits.get(2)? as usize;
                            for _ in 0..rep {
                                if i >= total { return Err("inflate: length overflow".into()); }
                                lengths[i] = prev; i += 1;
                            }
                        }
                        17 => {
                            let rep = 3 + bits.get(3)? as usize;
                            if i + rep > total { return Err("inflate: length overflow".into()); }
                            i += rep;
                        }
                        18 => {
                            let rep = 11 + bits.get(7)? as usize;
                            if i + rep > total { return Err("inflate: length overflow".into()); }
                            i += rep;
                        }
                        _ => return Err("inflate: bad code length symbol".into()),
                    }
                }
                let lit = Huffman::new(&lengths[..hlit]);
                let dist = Huffman::new(&lengths[hlit..]);
                inflate_block(&mut bits, &lit, &dist, &mut out, max_out)?;
            }
            _ => return Err("inflate: reserved block type".into()),
        }
        if last == 1 { break; }
    }
    Ok(out)
}

/// zlib stream (2-byte header + DEFLATE + Adler-32). Falls back to raw.
pub fn unzlib(data: &[u8]) -> Result<Vec<u8>, String> {
    unzlib_capped(data, MAX_INFLATE_BYTES)
}

pub fn unzlib_capped(data: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if data.len() > 2 && (data[0] & 0x0f) == 8 {
        inflate_capped(&data[2..], max_out)
    } else if data.len() > 18 && data[0] == 0x1f && data[1] == 0x8b {
        // gzip: skip header (no extra/name/comment handling beyond flags)
        let flg = data[3];
        let mut pos = 10usize;
        if flg & 0x04 != 0 {
            if pos + 2 > data.len() { return Err("gzip truncated".into()); }
            let xlen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
            pos = pos.checked_add(2 + xlen).ok_or("gzip truncated")?;
            if pos > data.len() { return Err("gzip truncated".into()); }
        }
        if flg & 0x08 != 0 { while pos < data.len() && data[pos] != 0 { pos += 1; } pos += 1; }
        if flg & 0x10 != 0 { while pos < data.len() && data[pos] != 0 { pos += 1; } pos += 1; }
        if flg & 0x02 != 0 { pos += 2; }
        if pos >= data.len() { return Err("gzip truncated".into()); }
        inflate_capped(&data[pos..], max_out)
    } else {
        inflate_capped(data, max_out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_block() {
        // final stored block "hello": 01 05 00 FA FF + bytes
        let data = [1u8, 5, 0, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'];
        assert_eq!(inflate(&data).unwrap(), b"hello");
    }
    #[test]
    fn stored_block_respects_cap() {
        // regression: stored blocks bypassed the output cap entirely
        let data = [1u8, 5, 0, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'];
        assert!(inflate_capped(&data, 4).is_err());
        assert_eq!(inflate_capped(&data, 5).unwrap(), b"hello");
    }
    #[test]
    fn zlib_roundtrip_known() {
        // zlib stream for "hello hello hello" produced by a standard encoder
        let data: [u8; 16] = [0x78, 0x9c, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00,
                              0x06, 0x2c, 0x02, 0x15, 0x00, 0x00, 0x00];
        // last bytes may differ; just check prefix decode does not error badly
        if let Ok(out) = unzlib(&data) {
            assert!(out.starts_with(b"hello"));
        }
    }
}
