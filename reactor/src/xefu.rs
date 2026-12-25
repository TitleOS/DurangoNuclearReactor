//! Writes the DLL that `Emu.exe` wants for an original Xbox game, `xefu_<signature>.dll`, and compares
//! the translation with one of Microsoft's.

use crate::asm::{Asm, Target};
use crate::dll::{exports, pe_file, Section, PAGE};
use crate::x86::{self, Bad, Flow, Helpers};
use crate::xbe::Xbe;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Which emulator the DLL is for. Its version and the DLL it imports from differ; the code does not.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Emulator {
    /// The Xbox One's 2019 Emu.exe: version 44, as Black's DLL, imports from kernelx.dll.
    XboxOne,
    /// The Windows Emu.exe (2026): it takes original Xbox DLLs of version 45 to 51 only, and has no kernelx.dll.
    Pc,
}

impl Emulator {
    /// What InitPrecompiledDll returns.
    fn version(self) -> u32 {
        match self {
            Emulator::XboxOne => 0x2c,
            Emulator::Pc => 0x33,
        }
    }

    fn import_dll(self) -> &'static [u8] {
        match self {
            Emulator::XboxOne => b"kernelx.dll\0",
            Emulator::Pc => b"KERNEL32.dll\0",
        }
    }
}
/// The flags it gives the host.
const FLAGS: u32 = 0x100;

// .data: PrecompiledPointers, then our own values
const SCALE: u32 = 0x80;
const IAT: u32 = 0x90; // QueryPerformanceFrequency, QueryPerformanceCounter, 0
const DATA_SIZE: usize = 0xa8;

/// x86 ticks are 733.33 MHz, as on an Xbox.
const GUEST_HZ: u64 = 733_333_333;

pub struct Built {
    pub file: Vec<u8>,
    pub rows: usize,
    pub sweep: usize,
    pub unsupported: usize,
    pub stray: usize,
}

fn dword_at(c: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(c[o..o + 4].try_into().unwrap())
}

struct Init {
    table: usize,
    count: usize,
    qpf: usize,
    scale: usize,
}

/// `int InitPrecompiledDll(u64 **table, u64 *count, void *host, u32 info[2])`
fn emit_init(a: &mut Asm, target: Emulator) -> Init {
    let c = &mut a.code;
    c.extend_from_slice(&[0x48, 0x83, 0xec, 0x28]); // sub rsp, 28h
    c.extend_from_slice(&[0x48, 0x8d, 0x05, 0, 0, 0, 0]); // lea rax, [table]
    let table = c.len() - 4;
    c.extend_from_slice(&[0x48, 0x89, 0x01]); // mov [rcx], rax
    c.extend_from_slice(&[0xb8, 0, 0, 0, 0]); // mov eax, count
    let count = c.len() - 4;
    c.extend_from_slice(&[0x48, 0x89, 0x02]); // mov [rdx], rax
    c.extend_from_slice(&[0x41, 0xc7, 0x01]); // mov dword [r9], FLAGS
    c.extend_from_slice(&FLAGS.to_le_bytes());
    c.extend_from_slice(&[0x41, 0xc7, 0x41, 0x04, 0, 0, 0, 0]); // mov dword [r9+4], 0
    c.extend_from_slice(&[0x48, 0x8d, 0x4c, 0x24, 0x20]); // lea rcx, [rsp+20h]
    c.extend_from_slice(&[0xff, 0x15, 0, 0, 0, 0]); // call [QueryPerformanceFrequency]
    let qpf = c.len() - 4;
    // scale = ((733333333 << 24) + freq / 2) / freq: rdtsc * scale >> 24 counts at 733 MHz
    c.extend_from_slice(&[0x48, 0x8b, 0x4c, 0x24, 0x20]); // mov rcx, [rsp+20h]
    c.extend_from_slice(&[0x48, 0x8b, 0xc1, 0x48, 0xd1, 0xe8]); // mov rax, rcx / shr rax, 1
    c.extend_from_slice(&[0x48, 0xba]);
    c.extend_from_slice(&(GUEST_HZ << 24).to_le_bytes()); // mov rdx, imm64
    c.extend_from_slice(&[0x48, 0x03, 0xc2, 0x33, 0xd2, 0x48, 0xf7, 0xf1]); // add rax, rdx / xor edx, edx / div rcx
    c.extend_from_slice(&[0x48, 0x89, 0x05, 0, 0, 0, 0]); // mov [scale], rax
    let scale = c.len() - 4;
    c.push(0xb8);
    c.extend_from_slice(&target.version().to_le_bytes());
    c.extend_from_slice(&[0x48, 0x83, 0xc4, 0x28, 0xc3]);
    Init { table, count, qpf, scale }
}

/// rdtsc, scaled to the guest's clock: edx:eax. The scale comes from QueryPerformanceFrequency, so the Xbox One
/// build counts the TSC (on the Xbox One they tick at the same rate), and the PC build calls
/// QueryPerformanceCounter, as Microsoft's PC DLLs do: there the TSC runs hundreds of times faster than QPC.
fn emit_rdtsc(a: &mut Asm, target: Emulator) -> usize {
    let at = a.code.len();
    if target == Emulator::Pc {
        let c = &mut a.code;
        c.extend_from_slice(&[0x9c, 0x55, 0x48, 0x89, 0xe5]); // pushfq, push rbp, mov rbp, rsp
        c.extend_from_slice(&[0x51, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53]); // push rcx, r8-r11
        c.extend_from_slice(&[0x48, 0x83, 0xe4, 0xf0, 0x48, 0x81, 0xec, 0x90, 0, 0, 0]); // and rsp, -16; sub rsp, 90h
        let xmm = [[0x44, 0x24, 0x30].as_slice(), &[0x4c, 0x24, 0x40], &[0x54, 0x24, 0x50], &[0x5c, 0x24, 0x60], &[0x64, 0x24, 0x70], &[0xac, 0x24, 0x80, 0, 0, 0]];
        for m in xmm {
            c.extend_from_slice(&[0x66, 0x0f, 0x7f]); // movdqa [rsp+30h+16*n], xmm0-5
            c.extend_from_slice(m);
        }
        c.extend_from_slice(&[0xfc, 0x48, 0x8d, 0x4c, 0x24, 0x20, 0xff, 0x15]); // cld; lea rcx, [rsp+20h]; call [QueryPerformanceCounter]
        a.rel32(Target::Host(IAT + 8));
        a.code.extend_from_slice(&[0x48, 0x8b, 0x44, 0x24, 0x20, 0x48, 0xf7, 0x25]); // mov rax, [rsp+20h]; mul qword [scale]
        a.rel32(Target::Host(SCALE));
        let c = &mut a.code;
        c.extend_from_slice(&[0x48, 0x0f, 0xac, 0xd0, 0x18]); // shrd rax, rdx, 24
        for m in xmm {
            c.extend_from_slice(&[0x66, 0x0f, 0x6f]); // movdqa xmm0-5, [rsp+30h+16*n]
            c.extend_from_slice(m);
        }
        c.extend_from_slice(&[0x48, 0x8b, 0xd0, 0x8b, 0xc0, 0x48, 0xc1, 0xea, 0x20]); // split into edx:eax
        c.extend_from_slice(&[0x48, 0x8d, 0x65, 0xd8]); // lea rsp, [rbp-28h]
        c.extend_from_slice(&[0x41, 0x5b, 0x41, 0x5a, 0x41, 0x59, 0x41, 0x58, 0x59, 0x5d, 0x9d, 0xc3]); // pop r11-r8, rcx, rbp; popfq; ret
        return at;
    }
    a.code.extend_from_slice(&[0x9c, 0x0f, 0x31, 0x48, 0xc1, 0xe2, 0x20, 0x48, 0x0b, 0xc2]); // pushfq, rdtsc, rax = tsc
    a.code.extend_from_slice(&[0x48, 0xf7, 0x25]); // mul qword [scale]
    a.rel32(Target::Host(SCALE));
    a.code.extend_from_slice(&[0x48, 0x0f, 0xac, 0xd0, 0x18]); // shrd rax, rdx, 24
    a.code.extend_from_slice(&[0x48, 0x8b, 0xd0, 0x8b, 0xc0, 0x48, 0xc1, 0xea, 0x20, 0x9d, 0xc3]); // split, popfq, ret
    at
}

/// cpuid as a Pentium III answers it, with Microsoft's values.
fn emit_cpuid(a: &mut Asm) -> usize {
    let at = a.code.len();
    let regs = |v: [u32; 4]| -> Vec<u8> {
        let mut c = Vec::new();
        for (op, value) in [0xb8u8, 0xbb, 0xb9, 0xba].into_iter().zip(v) {
            c.push(op);
            c.extend_from_slice(&value.to_le_bytes());
        }
        c.push(0xc3);
        c
    };
    // eax, ebx, ecx, edx
    let leaf0 = regs([2, 0x756e_6547, 0x6c65_746e, 0x4965_6e69]);
    let leaf1 = regs([0x68a, 0, 0, 0x0380_a179]);
    let leaf2 = regs([0x0080_0101, 0, 0, 0x0421_0843]);
    let other = regs([0, 0, 0, 0]);
    let n = leaf0.len() as u8; // 21: all four have this size
    let c = &mut a.code;
    c.extend_from_slice(&[0x8b, 0xc8]); // mov ecx, eax
    c.extend_from_slice(&[0xe3, 2 + n]); // jrcxz leaf0, behind loop and leaf1
    c.extend_from_slice(&[0xe2, n + n]); // loop: not leaf 1, behind leaf1 and leaf0
    c.extend_from_slice(&leaf1);
    c.extend_from_slice(&leaf0);
    c.extend_from_slice(&[0xe2, n]); // loop: not leaf 2
    c.extend_from_slice(&leaf2);
    c.extend_from_slice(&other);
    at
}

/// The translation of every byte from the first section to the kernel import table.
pub fn build(xbe: &Xbe, route: &HashSet<u32>, fixed: bool, checked: &[std::ops::Range<u32>], target: Emulator) -> Built {
    let mut a = Asm::default();
    let init = emit_init(&mut a, target);
    let cleanup = a.code.len();
    a.code.extend_from_slice(&[0x33, 0xc0, 0xc3]); // CleanupPrecompiledDll: nothing to free
    let entry = a.code.len();
    a.code.extend_from_slice(&[0xb8, 1, 0, 0, 0, 0xc3]); // DllMain: TRUE
    let h = Helpers { rdtsc: emit_rdtsc(&mut a, target), cpuid: emit_cpuid(&mut a), route, fixed, checked };

    let code = xbe.code();
    let image = |va: u32| &xbe.image[(va - xbe.base) as usize..];
    let n = (code.end - code.start) as usize;
    let mut pos = vec![u32::MAX; n];
    let mut on_sweep = vec![false; n];
    let (mut sweep, mut unsupported) = (0, 0);
    let mut count = |a: &Asm, from: usize| unsupported += (a.code.len() == from + 1 && a.code[from] == 0xcc) as usize;

    // the instructions as they follow one another, each running on into the next
    let (mut va, mut open) = (code.start, false);
    while va < code.end {
        let i = (va - code.start) as usize;
        match x86::decode(image(va)) {
            Ok(x) => {
                let from = a.code.len();
                pos[i] = from as u32;
                on_sweep[i] = true;
                sweep += 1;
                open = matches!(x86::translate(&mut a, &x, va, h), Flow::Next);
                count(&a, from);
                va += x.len as u32;
            }
            Err(Bad::Undefined | Bad::Short) => {
                if open {
                    a.code.push(0xcc); // what runs on into it would fault
                }
                open = false;
                va += 1;
            }
        }
    }
    if open {
        a.jmp_to(Target::Guest(va));
    }
    // every other byte: an instruction, then a jump back to where that leads
    for i in 0..n {
        let va = code.start + i as u32;
        if on_sweep[i] {
            continue;
        }
        if let Ok(x) = x86::decode(image(va)) {
            let from = a.code.len();
            pos[i] = from as u32;
            if let Flow::Next = x86::translate(&mut a, &x, va, h) {
                a.jmp_to(Target::Guest(va + x.len as u32));
            }
            count(&a, from);
        }
    }
    let find = |g: u32| (code.contains(&g) && pos[(g - code.start) as usize] != u32::MAX).then(|| pos[(g - code.start) as usize]);

    // branches to an address without code go through the host's lookup array
    let mut strays: HashMap<u32, u32> = HashMap::new();
    for i in 0..a.relocs.len() {
        if let (_, Target::Guest(g)) = a.relocs[i] {
            if find(g).is_none() && !strays.contains_key(&g) {
                strays.insert(g, a.code.len() as u32);
                a.code.extend_from_slice(&[0x41, 0xb8]); // mov r8d, g
                a.code.extend_from_slice(&g.to_le_bytes());
                x86::lookup(&mut a);
            }
        }
    }

    // --- sections ---
    let text = PAGE;
    let mut ro = Section::after(text, a.code.len());
    let rows: Vec<u8> = (0..n)
        .filter(|&i| pos[i] != u32::MAX)
        .flat_map(|i| [code.start + i as u32 - xbe.base, text + pos[i]])
        .flat_map(u32::to_le_bytes)
        .collect();
    let row_count = rows.len() / 8;
    let table_at = ro.put(&rows, 8);
    let in_init = ro.put(&[1, 4, 1, 0, 4, 0x42, 0, 0], 4);
    let hint_name = ro.put(b"\0\0QueryPerformanceFrequency\0", 2);
    let hint_name_qpc = ro.put(b"\0\0QueryPerformanceCounter\0", 2);
    let dll_name = ro.put(target.import_dll(), 1);
    let lookup_table = ro.put(&[(hint_name as u64).to_le_bytes(), (hint_name_qpc as u64).to_le_bytes(), [0; 8]].concat(), 8);
    let data_at_guess = |ro: &Section| (ro.end() + 0x1000).next_multiple_of(PAGE);
    let data_at = data_at_guess(&ro) + PAGE; // room for what follows
    let descriptor = [lookup_table, 0, 0, dll_name, data_at + IAT, 0, 0, 0, 0, 0];
    let imports = ro.put(&descriptor.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>(), 4);
    let name = format!("{}.dll", xbe.dll_name);
    let exports = exports(&mut ro, &name, &[
        ("CleanupPrecompiledDll", text + cleanup as u32),
        ("InitPrecompiledDll", text),
        ("PrecompiledPointers", data_at),
    ]);
    assert!(ro.end() <= data_at);
    ro.bytes.resize((data_at - ro.rva) as usize, 0);

    let mut data = Section { rva: data_at, bytes: vec![0; DATA_SIZE] };
    data.bytes[IAT as usize..IAT as usize + 8].copy_from_slice(&(hint_name as u64).to_le_bytes());
    data.bytes[IAT as usize + 8..IAT as usize + 16].copy_from_slice(&(hint_name_qpc as u64).to_le_bytes());
    let mut pdata = Section::after(data_at, data.bytes.len());
    for v in [text, text + cleanup as u32, in_init] {
        pdata.bytes.extend_from_slice(&v.to_le_bytes());
    }

    // --- references ---
    let mut c = std::mem::take(&mut a.code);
    let mut point = |field: usize, to: u32| {
        let add = i32::from_le_bytes(c[field..field + 4].try_into().unwrap());
        let rel = (to as i32).wrapping_sub((text as usize + field + 4) as i32).wrapping_add(add);
        c[field..field + 4].copy_from_slice(&rel.to_le_bytes());
    };
    let mut stray_branches = 0;
    for &(field, target) in &a.relocs {
        point(field, match target {
            Target::Guest(g) => text + find(g).unwrap_or_else(|| {
                stray_branches += 1;
                strays[&g]
            }),
            Target::Host(offset) => data_at + offset,
            other => panic!("unexpected reference {other:?}"),
        });
    }
    point(init.table, table_at);
    point(init.qpf, data_at + IAT);
    point(init.scale, data_at + SCALE);
    c[init.count..init.count + 4].copy_from_slice(&(row_count as u32).to_le_bytes());

    let sections = [
        (".text", Section { rva: text, bytes: c }, 0x6000_0020u32),
        (".rdata", ro, 0x4000_0040),
        (".data", data, 0xc000_0040),
        (".pdata", pdata, 0x4000_0040),
    ];
    let file = pe_file(&sections, text + entry as u32, exports, Some((imports, 40)));
    Built { file, rows: row_count, sweep, unsupported, stray: stray_branches }
}

/// Microsoft's DLL, as far as the check needs it.
struct Theirs {
    image: Vec<u8>,
    /// guest address -> RVA
    rows: HashMap<u32, u32>,
    /// RVA of PrecompiledPointers
    pp: u32,
}

impl Theirs {
    fn load(path: &std::path::Path, base: u32) -> Result<Self, String> {
        let d = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let pe = dword_at(&d, 0x3c) as usize;
        let (count, opt) = (u16::from_le_bytes([d[pe + 6], d[pe + 7]]) as usize, u16::from_le_bytes([d[pe + 20], d[pe + 21]]) as usize);
        let size = dword_at(&d, pe + 24 + 56) as usize;
        let mut image = vec![0u8; size];
        for i in 0..count {
            let s = pe + 24 + opt + 40 * i;
            let (va, raw_size, raw) = (dword_at(&d, s + 12) as usize, dword_at(&d, s + 16) as usize, dword_at(&d, s + 20) as usize);
            let n = raw_size.min(d.len().saturating_sub(raw)).min(size - va);
            image[va..va + n].copy_from_slice(&d[raw..raw + n]);
        }
        let exports = dword_at(&d, pe + 24 + 112) as usize;
        let (n, functions, names, ordinals) =
            (dword_at(&image, exports + 24) as usize, dword_at(&image, exports + 28) as usize, dword_at(&image, exports + 32) as usize, dword_at(&image, exports + 36) as usize);
        let export = |name: &[u8]| {
            (0..n)
                .find(|&i| {
                    let at = dword_at(&image, names + 4 * i) as usize;
                    image[at..].starts_with(name)
                })
                .map(|i| dword_at(&image, functions + 4 * u16::from_le_bytes([image[ordinals + 2 * i], image[ordinals + 2 * i + 1]]) as usize) as usize)
        };
        let init = export(b"InitPrecompiledDll\0").ok_or("no InitPrecompiledDll")?;
        let pp = export(b"PrecompiledPointers\0").ok_or("no PrecompiledPointers")? as u32;
        // the first two lea reg, [rip+x]: the table and its end
        let mut lea = Vec::new();
        let mut i = init;
        while lea.len() < 2 && i < init + 0x60 {
            if image[i] & 0xf8 == 0x48 && image[i + 1] == 0x8d && image[i + 2] & 0xc7 == 5 {
                lea.push((i + 7) as i64 + dword_at(&image, i + 3) as i32 as i64);
                i += 7;
            } else {
                i += 1;
            }
        }
        let [start, end] = lea[..] else { return Err("cannot find the table".into()) };
        let rows = (start as usize..end as usize)
            .step_by(8)
            .map(|o| (dword_at(&image, o) + base, dword_at(&image, o + 4)))
            .collect();
        Ok(Self { image, rows, pp })
    }
}

/// Compares code with relocations: jumps may be short in Microsoft's, and targets are compared
/// through the tables.
fn same_flow(a: &Asm, ms: &[u8], r0: u32, theirs: &Theirs) -> bool {
    let (ours, mut i, mut j) = (&a.code, 0usize, 0usize);
    let i32_at = |b: &[u8], at: usize| b.get(at..at + 4).map(|f| i32::from_le_bytes(f.try_into().unwrap()));
    for &(p, t) in &a.relocs {
        let want = match t {
            Target::Guest(g) => match theirs.rows.get(&g) {
                Some(&r) => Some(r as i64),
                None => return false,
            },
            Target::Host(s) => Some((theirs.pp + s) as i64),
            _ => None,
        };
        let addend = i32_at(ours, p).unwrap() as i64;
        let jump = p >= i + 1 && ours[p - 1] == 0xe9;
        let jcc = p >= i + 2 && ours[p - 2] == 0x0f && ours[p - 1] & 0xf0 == 0x80;
        let opener = if jump { 1 } else if jcc { 2 } else { 0 };
        let lead = p - opener - i;
        if ours[i..i + lead] != *ms.get(j..j + lead).unwrap_or(&[]) {
            return false;
        }
        i += lead;
        j += lead;
        let got = if jump || jcc {
            let short = if jump { 0xeb } else { 0x70 | ours[p - 1] & 15 };
            match ms.get(j) {
                Some(&b) if b == short => {
                    let d = *ms.get(j + 1).unwrap_or(&0) as i8 as i64;
                    j += 2;
                    r0 as i64 + j as i64 + d
                }
                _ if ms.get(j..j + opener) == Some(&ours[i..i + opener]) => {
                    let Some(d) = i32_at(ms, j + opener) else { return false };
                    j += opener + 4;
                    r0 as i64 + j as i64 + d as i64
                }
                _ => return false,
            }
        } else {
            let Some(d) = i32_at(ms, j) else { return false };
            j += 4;
            r0 as i64 + j as i64 + d as i64 - addend
        };
        i = p + 4;
        if want.is_some_and(|w| w != got) {
            return false;
        }
    }
    ours[i..] == *ms.get(j..).unwrap_or(&[1])
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}

/// Translates each instruction on the main path of `xbe` and compares the bytes with Microsoft's
/// translation, in the DLL at `path`. Branches, calls and exits are counted, not compared: Microsoft
/// uses short jumps where it can.
pub fn check(xbe: &Xbe, path: &std::path::Path, examples: usize, only: Option<&str>, route: &HashSet<u32>) -> Result<bool, String> {
    let theirs = Theirs::load(path, xbe.base)?;
    let code = xbe.code();
    let image = |va: u32| &xbe.image[(va - xbe.base) as usize..];
    let h = Helpers { rdtsc: 0, cpuid: 0, route, fixed: false, checked: &[] };
    let mut sweep = Vec::new();
    let mut va = code.start;
    while va < code.end {
        match x86::decode(image(va)) {
            Ok(x) => {
                sweep.push((va, x));
                va += sweep.last().unwrap().1.len as u32;
            }
            Err(_) => va += 1,
        }
    }
    // kind -> (same, different, examples)
    let mut by_kind: BTreeMap<String, (usize, usize, Vec<String>)> = BTreeMap::new();
    let (mut same, mut different, mut skipped, mut no_entry, mut extra) = (0, 0, 0, 0, 0);
    for w in sweep.windows(2) {
        let ((va, x), (next, _)) = (&w[0], &w[1]);
        if !theirs.rows.contains_key(va) {
            extra += 1;
            continue;
        }
        let (Some(&r0), Some(&r1)) = (theirs.rows.get(va), theirs.rows.get(next)) else {
            no_entry += 1;
            continue;
        };
        let mut a = Asm::default();
        x86::translate(&mut a, x, *va, h);
        let kind = x.kind();
        if only.is_some_and(|k| k != kind) {
            continue;
        }
        if x.op == [0x0f, 0x31] || x.op == [0x0f, 0xa2] || matches!(x.op[..], [0x27] | [0x2f]) {
            skipped += 1; // helper calls
            continue;
        }
        let ms = if r1 > r0 && r1 - r0 < 0x200 { &theirs.image[r0 as usize..r1 as usize] } else { &[][..] };
        let e = by_kind.entry(kind).or_default();
        if a.relocs.is_empty() && a.code == ms || !a.relocs.is_empty() && same_flow(&a, ms, r0, &theirs) {
            same += 1;
            e.0 += 1;
        } else {
            different += 1;
            e.1 += 1;
            if e.2.len() < examples {
                e.2.push(format!("{va:08x}  {}\n      ours:   {}\n      theirs: {}", hex(&image(*va)[..x.len]), hex(&a.code), hex(ms)));
            }
        }
    }
    let mut kinds: Vec<_> = by_kind.into_iter().filter(|e| e.1 .1 > 0).collect();
    kinds.sort_by_key(|e| std::cmp::Reverse(e.1 .1));
    for (kind, (s, d, ex)) in &kinds {
        println!("{kind:<14} {d} different, {s} the same");
        for e in ex {
            println!("    {e}");
        }
    }
    println!("{same} the same, {different} different, {skipped} branches and exits not compared");
    println!("{extra} where Microsoft has no entry, {no_entry} followed by a byte without one");
    Ok(different == 0)
}
