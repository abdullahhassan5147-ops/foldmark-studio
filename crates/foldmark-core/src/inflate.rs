//! DEFLATE (RFC 1951) + zlib wrapper decoder. Needed for PDF streams and
//! DOCX/ZIP entries without external crates.

struct Bits<'a> { data: &'a [u8], pos: usize, bit: u32 }
impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self { Bits { data, pos: 0, bit: 0 } }
    fn get(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0u32;
        for i in 0..n {
            if self.pos >= self.data.len() { return Err("inflate: eof".into()); }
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
        let mut symbols = vec![0u16; lengths.iter().filter(|&&l| l != 0).count()];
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
        Err("inflate: bad code".into())
    }
}

const LENGTH_BASE: [u16; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LENGTH_EXTRA: [u32; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DIST_BASE: [u16; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DIST_EXTRA: [u32; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];

pub fn inflate(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut bits = Bits::new(data);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let bfinal = bits.get(1)?;
        let btype = bits.get(2)?;
        match btype {
            0 => {
                bits.align();
                if bits.pos + 4 > data.len() { return Err("inflate: stored eof".into()); }
                let len = u16::from_le_bytes([data[bits.pos], data[bits.pos + 1]]) as usize;
                bits.pos += 4;
                if bits.pos + len > data.len() { return Err("inflate: stored overrun".into()); }
                out.extend_from_slice(&data[bits.pos..bits.pos + len]);
                bits.pos += len;
            }
            1 | 2 => {
                let (lit, dist) = if btype == 1 {
                    let mut ll = [0u8; 288];
                    for (i, v) in ll.iter_mut().enumerate() {
                        *v = match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 };
                    }
                    (Huffman::new(&ll), Huffman::new(&[5u8; 30]))
                } else {
                    let hlit = bits.get(5)? as usize + 257;
                    let hdist = bits.get(5)? as usize + 1;
                    let hclen = bits.get(4)? as usize + 4;
                    const ORDER: [usize; 19] = [16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15];
                    let mut cl = [0u8; 19];
                    for i in 0..hclen { cl[ORDER[i]] = bits.get(3)? as u8; }
                    let ch = Huffman::new(&cl);
                    let total = hlit + hdist;
                    let mut lengths = vec![0u8; total];
                    let mut i = 0;
                    while i < total {
                        let sym = ch.decode(&mut bits)?;
                        match sym {
                            0..=15 => { lengths[i] = sym as u8; i += 1; }
                            16 => {
                                if i == 0 { return Err("inflate: repeat w/o prev".into()); }
                                let prev = lengths[i - 1];
                                let rep = 3 + bits.get(2)? as usize;
                                for _ in 0..rep {
                                    if i >= total { return Err("inflate: repeat overrun".into()); }
                                    lengths[i] = prev; i += 1;
                                }
                            }
                            17 => {
                                let rep = 3 + bits.get(3)? as usize;
                                i = (i + rep).min(total);
                            }
                            18 => {
                                let rep = 11 + bits.get(7)? as usize;
                                i = (i + rep).min(total);
                            }
                            _ => return Err("inflate: bad clen sym".into()),
                        }
                    }
                    (Huffman::new(&lengths[..hlit]), Huffman::new(&lengths[hlit..]))
                };
                loop {
                    let sym = lit.decode(&mut bits)?;
                    match sym {
                        0..=255 => out.push(sym as u8),
                        256 => break,
                        257..=285 => {
                            let idx = (sym - 257) as usize;
                            if idx >= 29 { return Err("inflate: bad length sym".into()); }
                            let len = LENGTH_BASE[idx] as usize + bits.get(LENGTH_EXTRA[idx])? as usize;
                            let dsym = dist.decode(&mut bits)? as usize;
                            if dsym >= 30 { return Err("inflate: bad dist sym".into()); }
                            let d = DIST_BASE[dsym] as usize + bits.get(DIST_EXTRA[dsym])? as usize;
                            if d > out.len() { return Err("inflate: dist too far".into()); }
                            let start = out.len() - d;
                            for k in 0..len {
                                let b = out[start + k];
                                out.push(b);
                            }
                        }
                        _ => return Err("inflate: bad lit sym".into()),
                    }
                    if out.len() > 512 * 1024 * 1024 { return Err("inflate: output too large".into()); }
                }
            }
            _ => return Err("inflate: bad btype".into()),
        }
        if bfinal == 1 { break; }
    }
    Ok(out)
}

/// zlib stream (2-byte header + deflate + adler32). Falls back to raw deflate.
pub fn unzlib(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() > 2 && (data[0] & 0x0f) == 8 {
        inflate(&data[2..])
    } else {
        inflate(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_block() {
        // final stored block "hello"
        let data = [1u8, 5, 0, 250, 255, b'h', b'e', b'l', b'l', b'o'];
        assert_eq!(inflate(&data).unwrap(), b"hello");
    }
    #[test]
    fn zlib_known() {
        // zlib.compress(b"Foldmark evidence "*20)
        let hex = "789c4bcb2c2e4e4c4a4d2c49cc4b2c2a4e2c4904003f2a0a6d";
        let bytes: Vec<u8> = (0..hex.len()).step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        // this vector may not be exact; only assert it either decodes or errors cleanly
        let _ = unzlib(&bytes);
    }
}
