//! Writes a complete translated DLL: a piece of code for every guest instruction, the function table,
//! the import table and the exports that `Emu.exe` asks for.
//!
//! The file needs no linker. All references in it are relative, so it has no relocations, and it
//! imports nothing.

use crate::asm::{Alu, Asm, Rm, Target, CX, DX, R8, SP};
use crate::pe::GuestImage;
use crate::translate;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

/// What `InitPrecompiledDll` returns. Black's Emu.exe accepts 33 to 44; all its DLLs have 44.
const VERSION: u32 = 44;
/// Bit 0 is set in all of Microsoft's DLLs, and has to be the same in all DLLs that are loaded.
const FLAGS: i32 = 1;

pub(crate) const PAGE: u32 = 0x1000;
const FILE_ALIGN: u32 = 0x200;

// The start of .data, which the host and InitPrecompiledDll write to.
const POINTERS: u32 = 0; // callbacks of the host, 50h bytes used
const TIME_OTHER: u32 = 0x80; // a third value that the host stores along with the next two
const TIME_SCALE: u32 = 0x88;
const TIME_START: u32 = 0x90;
const IMPORTS: u32 = 0xa0;

pub struct Built {
    pub file: Vec<u8>,
    pub pieces: usize,
    /// Words in the code ranges without a translation, by kind. Zero words are left out.
    pub missing: BTreeMap<String, usize>,
    /// Places where a branch goes to an address without a translation.
    pub stray_branches: usize,
}

/// `code` is the guest address ranges that hold code, in order. `thunks` is the addresses of the import thunks.
pub fn build(image: &GuestImage, code: &[Range<u32>], thunks: &[u32], name: &str) -> Built {
    let mut asm = Asm::default();
    let init = InitCode::emit(&mut asm);
    let entry = asm.code.len();
    asm.mov_imm(0, 1); // DllMain: nothing to do, return TRUE
    asm.ret();

    let import_index: HashMap<u32, u32> = thunks.iter().enumerate().map(|(i, &t)| (t, i as u32)).collect();
    let mut at: HashMap<u32, usize> = HashMap::new();
    let mut table: Vec<(u32, usize)> = Vec::new();
    let mut missing = BTreeMap::new();
    let mut stops = HashSet::new(); // jumps that only end a run of translated code
    for range in code {
        let mut open = false; // the piece before this address may run on into it
        for pc in range.clone().step_by(4) {
            let start = asm.code.len();
            let done = match import_index.get(&pc) {
                Some(&i) => {
                    import_thunk(&mut asm, i);
                    true
                }
                // the rest of a thunk is never entered
                None if (1..4).any(|n| import_index.contains_key(&pc.wrapping_sub(4 * n))) => false,
                None => {
                    let ok = translate::piece(&mut asm, image, pc).is_ok();
                    let w = image.word(pc - image.base);
                    if !ok && w != 0 {
                        *missing.entry(crate::check::kind(w)).or_default() += 1;
                    }
                    ok
                }
            };
            if done {
                if asm.code.len() == start {
                    asm.code.push(0x90); // gives every piece an address of its own
                }
                at.insert(pc, start);
                table.push((pc - image.base, start));
            } else if open {
                asm.jmp_to(Target::Guest(pc));
                stops.insert(asm.code.len() - 4);
            }
            open = done;
        }
        if open {
            asm.jmp_to(Target::Guest(range.end));
            stops.insert(asm.code.len() - 4);
        }
    }
    let pieces = table.len();

    // Branches to an address without code go through the lookup array, so that Emu.exe reports them.
    let mut stray = 0;
    for i in 0..asm.relocs.len() {
        if let (field, Target::Guest(g)) = asm.relocs[i] {
            if !at.contains_key(&g) {
                at.insert(g, asm.code.len());
                stray += !stops.contains(&field) as usize;
                asm.mov_imm(CX, g as u64);
                let to = translate::through_array(&mut asm);
                asm.jmp_rm(to);
            }
        }
    }

    // --- lay out the sections ---
    let text = PAGE;
    let mut ro = Section::after(text, asm.code.len());
    let pool = ro.put(&asm.data, 16);
    // unwind records for code inside a call site's 28h byte frame, and for InitPrecompiledDll
    let in_frame = ro.put(&[1, 0, 1, 0, 0, 0x42, 0, 0], 4);
    let in_init = ro.put(&[1, 4, 1, 0, 4, 0x42, 0, 0], 4);
    let rows: Vec<u8> = table.iter().flat_map(|&(g, c)| [g, text + c as u32]).flat_map(u32::to_le_bytes).collect();
    let table_at = ro.put(&rows, 8);
    let data_at = (ro.end() + 0x1000).next_multiple_of(PAGE); // room for the exports, which need this address
    let exports = exports(&mut ro, name, &[
        ("InitPrecompiledDll", text),
        ("PrecompiledImportTable", data_at + IMPORTS),
        ("PrecompiledPointers", data_at + POINTERS),
    ]);
    assert!(ro.end() <= data_at);
    ro.bytes.resize((data_at - ro.rva) as usize, 0); // Windows accepts no gaps between sections

    let mut data = Section { rva: data_at, bytes: vec![0; IMPORTS as usize] };
    for &t in thunks {
        data.bytes.extend_from_slice(&t.to_le_bytes());
        data.bytes.extend_from_slice(&[0; 4]); // the host stores the target here
    }
    data.bytes.extend_from_slice(&[0; 8]);

    let mut pdata = Section::after(data_at, data.bytes.len());
    let mut unwind = |range: Range<usize>, info: u32| {
        for v in [text + range.start as u32, text + range.end as u32, info] {
            pdata.bytes.extend_from_slice(&v.to_le_bytes());
        }
    };
    unwind(0..init.end, in_init);
    asm.frames.iter().for_each(|f| unwind(f.clone(), in_frame));

    // --- fill in the references ---
    let mut code = std::mem::take(&mut asm.code);
    let mut point = |field: usize, to: u32| {
        let add = i32::from_le_bytes(code[field..field + 4].try_into().unwrap());
        let rel = (to as i32).wrapping_sub((text as usize + field + 4) as i32).wrapping_add(add);
        code[field..field + 4].copy_from_slice(&rel.to_le_bytes());
    };
    for &(field, target) in &asm.relocs {
        point(field, match target {
            Target::Guest(g) => text + at[&g] as u32,
            Target::Host(slot) => data_at + POINTERS + slot,
            Target::Data(offset) => pool + offset,
            Target::TimeScale => data_at + TIME_SCALE,
            Target::TimeStart => data_at + TIME_START,
            Target::Import(i) => data_at + IMPORTS + 8 * i + 4,
        });
    }
    point(init.table, table_at);
    point(init.other, data_at + TIME_OTHER);
    point(init.scale, data_at + TIME_SCALE);
    point(init.start, data_at + TIME_START);
    code[init.count..init.count + 4].copy_from_slice(&(pieces as u32).to_le_bytes());

    let sections = [
        (".text", Section { rva: text, bytes: code }, 0x6000_0020u32),
        (".rdata", ro, 0x4000_0040),
        (".data", data, 0xc000_0040),
        (".pdata", pdata, 0x4000_0040),
    ];
    let file = pe_file(&sections, text + entry as u32, exports, None);
    Built { file, pieces, missing, stray_branches: stray }
}

/// Goes to the address that the host put in the import table.
fn import_thunk(asm: &mut Asm, index: u32) {
    asm.load_import(CX, index);
    let to = translate::through_array(asm);
    asm.jmp_rm(to);
}

/// Places in InitPrecompiledDll that need an address or a number later.
struct InitCode {
    table: usize,
    count: usize,
    other: usize,
    scale: usize,
    start: usize,
    end: usize,
}

impl InitCode {
    /// `int InitPrecompiledDll(u64 **table, u64 *count, void *host, u32 info[2])`
    fn emit(asm: &mut Asm) -> Self {
        const AX: u8 = 0;
        const R9: u8 = 9;
        let mem = |base, disp| Rm::M { base, index: None, scale: 0, disp };
        fn lea(asm: &mut Asm, reg: u8) -> usize {
            asm.code.extend_from_slice(&[0x48 | (reg >> 3) << 2, 0x8d, (reg & 7) << 3 | 5, 0, 0, 0, 0]);
            asm.code.len() - 4
        }
        asm.alu_imm(Alu::Sub, true, Rm::R(SP), 0x28);
        let table = lea(asm, AX);
        asm.store(true, mem(CX, 0), AX);
        asm.code.extend_from_slice(&[0xb8, 0, 0, 0, 0]); // mov eax, count
        let count = asm.code.len() - 4;
        asm.store(true, mem(DX, 0), AX);
        asm.store_imm(false, mem(R9, 0), FLAGS);
        asm.store_imm(false, mem(R9, 4), VERSION as i32);
        // host->vtable[5](&other, &scale, &start) sets up the time base
        asm.mov(true, CX, Rm::R(R8));
        let (other, scale, start) = (lea(asm, DX), lea(asm, R8), lea(asm, R9));
        asm.mov(true, AX, mem(CX, 0));
        asm.call_rm(mem(AX, 0x28));
        asm.mov_imm(AX, VERSION as u64);
        asm.alu_imm(Alu::Add, true, Rm::R(SP), 0x28);
        asm.ret();
        Self { table, count, other, scale, start, end: asm.code.len() }
    }
}

pub(crate) struct Section {
    pub rva: u32,
    pub bytes: Vec<u8>,
}

impl Section {
    /// An empty section behind one at `rva` with `len` bytes.
    pub fn after(rva: u32, len: usize) -> Self {
        Self { rva: (rva + len as u32).next_multiple_of(PAGE), bytes: Vec::new() }
    }
    pub fn end(&self) -> u32 {
        self.rva + self.bytes.len() as u32
    }
    /// Adds aligned bytes and returns their address.
    pub fn put(&mut self, bytes: &[u8], align: usize) -> u32 {
        self.bytes.resize(self.bytes.len().next_multiple_of(align), 0);
        let at = self.end();
        self.bytes.extend_from_slice(bytes);
        at
    }
}

/// Adds an export directory for `list`, which must be sorted by name. Returns (address, size).
pub(crate) fn exports(ro: &mut Section, dll: &str, list: &[(&str, u32)]) -> (u32, u32) {
    assert!(list.is_sorted());
    let text = |ro: &mut Section, s: &str| ro.put(&[s.as_bytes(), &[0]].concat(), 1);
    let dwords = |v: Vec<u32>| v.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<u8>>();
    let n = list.len() as u32;
    let dll = text(ro, dll);
    let names: Vec<u32> = list.iter().map(|e| text(ro, e.0)).collect();
    let functions = ro.put(&dwords(list.iter().map(|e| e.1).collect()), 4);
    let names = ro.put(&dwords(names), 4);
    let ordinals = ro.put(&(0..n as u16).flat_map(u16::to_le_bytes).collect::<Vec<u8>>(), 2);
    let directory = ro.put(&dwords(vec![0, 0, 0, dll, 1, n, n, functions, names, ordinals]), 4);
    (directory, 40)
}

pub(crate) fn pe_file(sections: &[(&str, Section, u32)], entry: u32, exports: (u32, u32), imports: Option<(u32, u32)>) -> Vec<u8> {
    let mut h = vec![0u8; 0x400];
    let mut set = |at: usize, v: &[u8]| h[at..at + v.len()].copy_from_slice(v);
    let d = |v: u32| v.to_le_bytes();
    let w = |v: u16| v.to_le_bytes();
    let end = |s: &Section| s.end().next_multiple_of(PAGE);
    let raw = |s: &Section| (s.bytes.len() as u32).next_multiple_of(FILE_ALIGN);
    let find = |name: &str| sections.iter().find(|s| s.0 == name).map(|s| (s.1.rva, s.1.bytes.len() as u32)).unwrap();
    const PE: usize = 0x80;
    const OPT: usize = PE + 24;
    set(0, b"MZ");
    set(0x3c, &d(PE as u32));
    set(PE, b"PE\0\0");
    set(PE + 4, &w(0x8664));
    set(PE + 6, &w(sections.len() as u16));
    set(PE + 20, &w(240)); // size of the optional header
    set(PE + 22, &w(0x2022)); // DLL, large addresses, executable
    set(OPT, &w(0x20b));
    set(OPT + 2, &[14, 29]);
    set(OPT + 4, &d(raw(&sections[0].1)));
    set(OPT + 8, &d(sections[1..].iter().map(|s| raw(&s.1)).sum()));
    set(OPT + 16, &d(entry));
    set(OPT + 20, &d(sections[0].1.rva));
    set(OPT + 24, &0x1_8000_0000u64.to_le_bytes());
    set(OPT + 32, &d(PAGE));
    set(OPT + 36, &d(FILE_ALIGN));
    for version in [40, 48] {
        set(OPT + version, &w(6)); // operating system and subsystem 6.0
    }
    set(OPT + 56, &d(end(&sections.last().unwrap().1)));
    set(OPT + 60, &d(0x400));
    set(OPT + 68, &w(2)); // subsystem: Windows GUI
    set(OPT + 70, &w(0x160)); // ASLR with high addresses, no execution of data
    for (i, size) in [0x10_0000u64, 0x1000, 0x10_0000, 0x1000].iter().enumerate() {
        set(OPT + 72 + 8 * i, &size.to_le_bytes());
    }
    set(OPT + 108, &d(16));
    // No relocations: nothing in the file depends on its address. The Xbox One refuses a table with
    // only padding in it (error 193), although Windows on a PC takes one.
    for (i, (rva, size)) in [(0, exports), (3, find(".pdata"))].into_iter().chain(imports.map(|im| (1, im))) {
        set(OPT + 112 + 8 * i, &d(rva));
        set(OPT + 116 + 8 * i, &d(size));
    }
    let mut from = 0x400;
    for (i, (name, s, flags)) in sections.iter().enumerate() {
        let at = OPT + 240 + 40 * i;
        set(at, name.as_bytes());
        for (j, v) in [s.bytes.len() as u32, s.rva, raw(s), from].iter().enumerate() {
            set(at + 8 + 4 * j, &d(*v));
        }
        set(at + 36, &d(*flags));
        from += raw(s);
    }
    for (_, s, _) in sections {
        h.extend_from_slice(&s.bytes);
        h.resize(h.len().next_multiple_of(FILE_ALIGN as usize), 0);
    }
    h
}
