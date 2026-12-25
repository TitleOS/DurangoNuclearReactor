//! Reads the two kinds of PE file involved: an unpacked 360 image and a translated x64 DLL.

use std::{fs, io, path::Path};

fn u16_at(d: &[u8], o: usize) -> u32 {
    u16::from_le_bytes(d[o..o + 2].try_into().unwrap()) as u32
}

fn u32_at(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// Offset of the PE header.
fn header(d: &[u8], machine: u32) -> io::Result<usize> {
    if d.len() < 0x200 || &d[..2] != b"MZ" {
        return Err(bad("not a PE file"));
    }
    let pe = u32_at(d, 0x3c) as usize;
    if d.get(pe..pe + 4) != Some(b"PE\0\0") || u16_at(d, pe + 4) != machine {
        return Err(bad("wrong kind of PE file"));
    }
    Ok(pe)
}

/// The guest image, as `tools/xex.py unpack` writes it: laid out as in memory.
pub struct GuestImage {
    /// Where the 360 loads it. The XEX header can overrule the PE header here.
    pub base: u32,
    pub data: Vec<u8>,
}

impl GuestImage {
    pub fn load(path: &Path) -> io::Result<Self> {
        const POWERPC_BE: u32 = 0x1f2;
        let data = fs::read(path)?;
        let pe = header(&data, POWERPC_BE)?;
        Ok(Self { base: u32_at(&data, pe + 24 + 28), data })
    }

    /// The big-endian word at an offset from the base.
    pub fn word(&self, offset: u32) -> u32 {
        let o = offset as usize;
        u32::from_be_bytes(self.data[o..o + 4].try_into().unwrap())
    }
}

/// One of Microsoft's translated DLLs.
pub struct TranslatedDll {
    /// Laid out as in memory, without relocations applied.
    pub image: Vec<u8>,
    /// (guest offset from the XEX base, offset of the code), sorted.
    pub table: Vec<(u32, u32)>,
    /// Offset of PrecompiledPointers.
    pub pointers: u32,
    /// Offset of PrecompiledImportTable.
    pub imports: u32,
    /// Offsets of the time base multiplier and start, if the code reads the time base.
    pub time: Option<(u32, u32)>,
    pub guest_base: u32,
}

impl TranslatedDll {
    pub fn load(path: &Path, guest_base: u32) -> io::Result<Self> {
        const AMD64: u32 = 0x8664;
        let d = fs::read(path)?;
        let pe = header(&d, AMD64)?;
        let opt = pe + 24;
        let mut image = vec![0; u32_at(&d, opt + 56) as usize];
        let sections = opt + u16_at(&d, pe + 20) as usize;
        for i in 0..u16_at(&d, pe + 6) as usize {
            let s = sections + 40 * i;
            let (va, len, from) = (u32_at(&d, s + 12) as usize, u32_at(&d, s + 16) as usize, u32_at(&d, s + 20) as usize);
            image[va..va + len].copy_from_slice(&d[from..from + len]);
        }
        let export = |name: &str| -> io::Result<u32> {
            let e = u32_at(&d, opt + 112) as usize;
            let (names, ordinals, functions) =
                (u32_at(&image, e + 32) as usize, u32_at(&image, e + 36) as usize, u32_at(&image, e + 28) as usize);
            for i in 0..u32_at(&image, e + 24) as usize {
                let n = u32_at(&image, names + 4 * i) as usize;
                if image[n..].starts_with(name.as_bytes()) && image[n + name.len()] == 0 {
                    return Ok(u32_at(&image, functions + 4 * u16_at(&image, ordinals + 2 * i) as usize));
                }
            }
            Err(bad("missing export"))
        };
        // InitPrecompiledDll takes three addresses: the table, its first entry less 8, and its end
        let init = export("InitPrecompiledDll")? as usize;
        let mut leas = Vec::new();
        let mut i = init;
        while leas.len() < 3 && i < init + 0x80 {
            if image[i] == 0x48 && image[i + 1] == 0x8d && image[i + 2] & 0xc7 == 5 {
                leas.push((i as u32 + 7).wrapping_add(u32_at(&image, i + 3)));
                i += 7;
            } else {
                i += 1;
            }
        }
        let [start, first, end] = leas[..] else { return Err(bad("unknown InitPrecompiledDll")) };
        let count = ((end - first) / 8 - 1) as usize;
        let table: Vec<_> = (0..count)
            .map(|i| (u32_at(&image, start as usize + 8 * i), u32_at(&image, start as usize + 8 * i + 4)))
            .collect();
        if !table.windows(2).all(|w| w[0].0 < w[1].0) {
            return Err(bad("function table not found"));
        }
        let (pointers, imports) = (export("PrecompiledPointers")?, export("PrecompiledImportTable")?);
        // sub rax, [rip+start]; imul rax, [rip+scale]; shr rax, 16
        let time = image.windows(19).position(|w| {
            w[..3] == [0x48, 0x2b, 0x05] && w[7..11] == [0x48, 0x0f, 0xaf, 0x05] && w[15..] == [0x48, 0xc1, 0xe8, 0x10]
        });
        let time = time.map(|p| {
            let target = |field: usize| (field as u32 + 4).wrapping_add(u32_at(&image, field));
            (target(p + 11), target(p + 3))
        });
        Ok(Self { time, image, table, pointers, imports, guest_base })
    }
}
