//! Reads an original Xbox executable (default.xbe) and lays it out as the game sees it in memory.

use std::{fs, io, path::Path};

fn u32_at(d: &[u8], o: usize) -> io::Result<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).ok_or_else(|| bad("the file is too short"))
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

pub struct Section {
    pub name: String,
    pub va: u32,
    pub size: u32,
}

pub struct Xbe {
    pub base: u32,
    /// From `base`, as in memory. Bytes that the file does not give are zero.
    pub image: Vec<u8>,
    pub sections: Vec<Section>,
    /// The kernel import table (thunks), the first address after the code.
    pub thunk: u32,
    pub title_id: u32,
    /// What `Emu.exe` loads for it: `xefu_` and the SHA-1 of the signature, as five little-endian dwords.
    pub dll_name: String,
}

impl Xbe {
    pub fn load(path: &Path) -> io::Result<Self> {
        let d = fs::read(path)?;
        if d.get(..4) != Some(b"XBEH") {
            return Err(bad("not an XBE"));
        }
        let base = u32_at(&d, 0x104)?;
        let size = u32_at(&d, 0x10c)?;
        if size > 0x400_0000 || base < 0x10000 {
            return Err(bad("unexpected image size or base"));
        }
        let at = |va: u32| va.checked_sub(base).map(|o| o as usize).ok_or_else(|| bad("an address below the base"));
        let mut image = vec![0u8; size as usize];
        let headers = (u32_at(&d, 0x108)? as usize).min(d.len()).min(image.len());
        image[..headers].copy_from_slice(&d[..headers]);
        let mut sections = Vec::new();
        let (count, table) = (u32_at(&d, 0x11c)?, at(u32_at(&d, 0x120)?)?);
        for i in 0..count as usize {
            let o = table + 56 * i;
            let (va, vsize, raw, rsize) = (u32_at(&d, o + 4)?, u32_at(&d, o + 8)?, u32_at(&d, o + 12)? as usize, u32_at(&d, o + 16)? as usize);
            let name_at = at(u32_at(&d, o + 20)?)?;
            let name = d.get(name_at..).unwrap_or(&[]).iter().take_while(|&&c| c != 0).map(|&c| c as char).collect();
            let to = at(va)?;
            let n = rsize.min(vsize as usize);
            let (Some(src), Some(dst)) = (d.get(raw..raw + n), image.get_mut(to..to + n)) else {
                return Err(bad("a section is outside the file or the image"));
            };
            dst.copy_from_slice(src);
            sections.push(Section { name, va, size: vsize });
        }
        // the thunk address is scrambled with the retail, debug or beta key: the right one lands inside. A copy
        // that make_game.py --og made for a kernel that does not check the signature has none (0).
        let scrambled = u32_at(&d, 0x158)?;
        let thunk = [0x5b6d_40b6u32, 0xefb1_f152, 0x4643_7dcd, 0]
            .iter()
            .map(|k| scrambled ^ k)
            .find(|&t| t > base && t - base < size)
            .ok_or_else(|| bad("cannot place the kernel import table"))?;
        let cert = at(u32_at(&d, 0x118)?)?;
        let title_id = u32_at(&d, cert + 8)?;
        let digest = sha1(&d[4..0x104]);
        let words: Vec<String> = digest.chunks(4).map(|c| format!("{:08x}", u32::from_le_bytes(c.try_into().unwrap()))).collect();
        Ok(Self { base, image, sections, thunk, title_id, dll_name: format!("xefu_{}", words.join("_")) })
    }

    /// The code that gets translated: everything from the first section up to the first data section
    /// (.rdata, .data, .idata). In games that is where the import table is; the XDK dashboard keeps its
    /// import table at the start of .text instead. Without a data section, up to the import table.
    pub fn code(&self) -> std::ops::Range<u32> {
        let start = self.sections.iter().map(|s| s.va).min().unwrap_or(self.thunk);
        let data = [".rdata", ".data", ".idata"];
        let end = self.sections.iter().filter(|s| data.contains(&s.name.as_str()) && s.va > start).map(|s| s.va).min();
        start..end.unwrap_or(self.thunk.max(start))
    }
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];
    let mut m = data.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in m.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[4 * i..4 * i + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (x, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(v);
        }
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}
