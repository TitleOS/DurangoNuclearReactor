//! Original Xbox games: decodes one x86 instruction and writes its x64 translation, in the way of
//! Microsoft's xefu DLLs.
//!
//! The guest's eax..edi are the host's, esp is r14d, r15 is the base of guest memory, flags are the
//! host's. r8 to r11 are scratch. r12 and r13 point at the host's contexts.

use crate::asm::{Asm, Target};

const R8: u8 = 8;
const R9: u8 = 9;
const R10: u8 = 10;
const R11: u8 = 11;
const R12: u8 = 12;
const R13: u8 = 13;
/// The guest's esp.
pub const ESP: u8 = 14;
/// The base of guest memory.
pub const MEM: u8 = 15;
const RSP: u8 = 4;

/// PrecompiledPointers: the host's exit and its lookup array, 8 bytes per guest address.
pub const EXIT: u32 = 0x10;
pub const LOOKUP: u32 = 0x20;

/// Reasons for an exit to the host, in r9d.
const CHECK: u32 = 0x1d;
const CLI: u32 = 0x1e;
const STI: u32 = 0x1f;
const INT: u32 = 0x25;
const IRET: u32 = 0x26;
const POPF: u32 = 0x43;
const PORT_IN: u32 = 0x45;
const PORT_OUT: u32 = 0x47;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mem {
    pub base: Option<u8>,
    pub index: Option<u8>,
    pub scale: u8,
    pub disp: i32,
    /// The displacement has 32 bits.
    pub wide: bool,
}

#[derive(Clone, Debug)]
pub struct Insn {
    pub len: usize,
    /// 66h, F2h, F3h and F0h, in their order.
    pub legacy: Vec<u8>,
    /// 0 es, 1 cs, 2 ss, 3 ds, 4 fs, 5 gs
    pub seg: Option<u8>,
    pub opsize: bool,
    pub rep: u8,
    /// The opcode, with 0Fh if it has one.
    pub op: Vec<u8>,
    pub modrm: bool,
    pub md: u8,
    pub reg: u8,
    pub rm: u8,
    pub mem: Option<Mem>,
    pub imm: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Bad {
    /// Not an instruction: such bytes get no entry in the table.
    Undefined,
    /// Runs past the end of the image.
    Short,
}

#[derive(Clone, Copy)]
enum Imm {
    No,
    B,
    W,
    /// 16 or 32 bits, by the operand size
    Z,
    /// enter
    WB,
    /// a far pointer
    Ptr,
    /// a 32-bit address
    Moffs,
    /// F6h and F7h: only test has one
    Grp,
}

fn one(op: u8) -> (bool, Imm) {
    use Imm::*;
    match op {
        0x00..=0x3f => match op & 7 {
            0..=3 => (true, No),
            4 => (false, B),
            5 => (false, Z),
            _ => (false, No),
        },
        0x62 | 0x63 | 0x84..=0x8f | 0xc4 | 0xc5 | 0xd0..=0xd3 | 0xd8..=0xdf | 0xfe | 0xff => (true, No),
        0x68 | 0xa9 | 0xb8..=0xbf | 0xe8 | 0xe9 => (false, Z),
        0x69 | 0x81 | 0xc7 => (true, Z),
        0x6a | 0x70..=0x7f | 0xa8 | 0xb0..=0xb7 | 0xcd | 0xd4 | 0xd5 | 0xe0..=0xe7 | 0xeb => (false, B),
        0x6b | 0x80 | 0x82 | 0x83 | 0xc0 | 0xc1 | 0xc6 => (true, B),
        0x9a | 0xea => (false, Ptr),
        0xa0..=0xa3 => (false, Moffs),
        0xc2 | 0xca => (false, W),
        0xc8 => (false, WB),
        0xf6 | 0xf7 => (true, Grp),
        _ => (false, No),
    }
}

/// The 0Fh map, as a Pentium III has it. None: undefined.
fn two(op: u8) -> Option<(bool, Imm)> {
    use Imm::*;
    Some(match op {
        0x00 | 0x04 | 0x0a | 0x0c | 0x0e | 0x0f | 0x24..=0x27 | 0x36 | 0x38..=0x3f | 0x78..=0x7b | 0xb8 | 0xb9 | 0xff => return None,
        0x05..=0x09 | 0x0b | 0x30..=0x35 | 0x37 | 0x77 | 0xa0..=0xa2 | 0xa8..=0xaa | 0xc8..=0xcf => (false, No),
        0x70..=0x73 | 0xa4 | 0xac | 0xba | 0xc2 | 0xc4..=0xc6 => (true, B),
        0x80..=0x8f => (false, Z),
        _ => (true, No),
    })
}

/// Encodings that have a ModRM byte but are not instructions.
fn undefined(map: u8, op: u8, md: u8, reg: u8) -> bool {
    match (map, op) {
        (0, 0x8c | 0x8e) => true,
        (0, 0xff) => reg == 7,
        (0, 0xfe) => reg >= 2,
        (0, 0x8f | 0xc6 | 0xc7) => reg != 0,
        (0, 0xc0 | 0xc1 | 0xd0..=0xd3) => reg == 6,
        (0, 0xf6 | 0xf7) => reg == 1,
        (0, 0x8d | 0x62 | 0xc4 | 0xc5) => md == 3,
        (1, 0xc7) => reg != 1 || md == 3,
        (1, 0xba) => reg < 4,
        _ => false,
    }
}

pub fn decode(b: &[u8]) -> Result<Insn, Bad> {
    let byte = |i: usize| b.get(i).copied().ok_or(Bad::Short);
    let mut x = Insn {
        len: 0,
        legacy: Vec::new(),
        seg: None,
        opsize: false,
        rep: 0,
        op: Vec::new(),
        modrm: false,
        md: 0,
        reg: 0,
        rm: 0,
        mem: None,
        imm: Vec::new(),
    };
    let mut i = 0;
    loop {
        let p = byte(i)?;
        match p {
            0x66 => x.opsize = true,
            0xf2 | 0xf3 => x.rep = p,
            0xf0 => {}
            0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 => {
                x.seg = Some(match p {
                    0x26 => 0,
                    0x2e => 1,
                    0x36 => 2,
                    0x3e => 3,
                    0x64 => 4,
                    _ => 5,
                });
                i += 1;
                continue;
            }
            0x67 => return Err(Bad::Undefined), // 16-bit addresses: not in games
            _ => break,
        }
        x.legacy.push(p);
        i += 1;
        if i >= 14 {
            return Err(Bad::Undefined);
        }
    }
    let first = byte(i)?;
    i += 1;
    x.op.push(first);
    let (modrm, imm) = if first == 0x0f {
        let second = byte(i)?;
        i += 1;
        x.op.push(second);
        two(second).ok_or(Bad::Undefined)?
    } else if first == 0xd6 {
        return Err(Bad::Undefined);
    } else {
        one(first)
    };
    if modrm {
        let m = byte(i)?;
        i += 1;
        x.modrm = true;
        (x.md, x.reg, x.rm) = (m >> 6, m >> 3 & 7, m & 7);
        if x.md != 3 {
            let (mut base, mut index, mut scale) = (Some(x.rm), None, 0);
            if x.rm == 4 {
                let s = byte(i)?;
                i += 1;
                scale = s >> 6;
                index = (s >> 3 & 7 != 4).then_some(s >> 3 & 7);
                base = (s & 7 != 5 || x.md != 0).then_some(s & 7);
            } else if x.rm == 5 && x.md == 0 {
                base = None;
            }
            let (disp, wide) = match (x.md, base) {
                (1, _) => {
                    let v = byte(i)? as i8 as i32;
                    i += 1;
                    (v, false)
                }
                (2, _) | (0, None) => {
                    let v = i32::from_le_bytes(b.get(i..i + 4).ok_or(Bad::Short)?.try_into().unwrap());
                    i += 4;
                    (v, true)
                }
                _ => (0, false),
            };
            x.mem = Some(Mem { base, index, scale, disp, wide });
        }
        if undefined(x.op.len() as u8 - 1, *x.op.last().unwrap(), x.md, x.reg) {
            return Err(Bad::Undefined);
        }
    }
    let z = if x.opsize { 2 } else { 4 };
    let n = match imm {
        Imm::No => 0,
        Imm::B => 1,
        Imm::W => 2,
        Imm::Z => z,
        Imm::WB => 3,
        Imm::Ptr => z + 2,
        Imm::Moffs => 4,
        Imm::Grp if x.reg < 2 => if first == 0xf6 { 1 } else { z },
        Imm::Grp => 0,
    };
    x.imm = b.get(i..i + n).ok_or(Bad::Short)?.to_vec();
    x.len = i + n;
    Ok(x)
}

impl Insn {
    fn map(&self) -> u8 {
        self.op.len() as u8 - 1
    }
    pub fn code(&self) -> u8 {
        *self.op.last().unwrap()
    }
    /// The immediate, sign-extended.
    fn value(&self) -> i32 {
        match self.imm.len() {
            1 => self.imm[0] as i8 as i32,
            2 => i16::from_le_bytes([self.imm[0], self.imm[1]]) as i32,
            _ => i32::from_le_bytes(self.imm[..4].try_into().unwrap()),
        }
    }
    /// A name for the kind of instruction, to count them by.
    pub fn kind(&self) -> String {
        let group = self.modrm
            && match self.map() {
                0 => matches!(self.code(), 0x80..=0x83 | 0x8f | 0xc0 | 0xc1 | 0xc6 | 0xc7 | 0xd0..=0xd3 | 0xd8..=0xdf | 0xf6 | 0xf7 | 0xfe | 0xff),
                _ => matches!(self.code(), 0x18 | 0x71..=0x73 | 0xae | 0xba | 0xc7),
            };
        let mut k: String = self.legacy.iter().filter(|&&p| p != 0xf0).map(|p| format!("{p:02x} ")).collect();
        k += &self.op.iter().map(|b| format!("{b:02x}")).collect::<String>();
        if group {
            k += &format!("/{}", self.reg);
        }
        if self.mem.is_some() {
            k += " m";
        }
        k
    }
}

/// A host operand.
#[derive(Clone, Copy)]
enum H {
    R(u8),
    M { base: Option<u8>, index: Option<u8>, scale: u8, disp: i32 },
}

fn at(base: u8, index: Option<u8>, disp: i32) -> H {
    H::M { base: Some(base), index, scale: 0, disp }
}

/// `[r14+r15+disp]`, the guest's stack
fn stack(disp: i32) -> H {
    at(ESP, Some(MEM), disp)
}

/// `[r15+r8]`
fn at_r8() -> H {
    at(MEM, Some(R8), 0)
}

/// Prefixes, REX, opcode, ModRM (with SIB and displacement) and immediate.
fn put(a: &mut Asm, legacy: &[u8], w: bool, op: &[u8], reg: u8, rm: H, imm: &[u8]) {
    let c = &mut a.code;
    c.extend_from_slice(legacy);
    let (b, x) = match rm {
        H::R(r) => (r, 0),
        H::M { base, index, .. } => (base.unwrap_or(0), index.unwrap_or(0)),
    };
    let rex = (w as u8) << 3 | (reg >> 3 & 1) << 2 | (x >> 3) << 1 | b >> 3;
    if rex != 0 {
        c.push(0x40 | rex);
    }
    c.extend_from_slice(op);
    let r = (reg & 7) << 3;
    match rm {
        H::R(x) => c.push(0xc0 | r | x & 7),
        H::M { base: None, index, scale, disp } => {
            c.push(r | 4);
            c.push(scale << 6 | (index.unwrap_or(4) & 7) << 3 | 5);
            c.extend_from_slice(&disp.to_le_bytes());
        }
        H::M { base: Some(base), index, scale, disp } => {
            let md = if disp == 0 && base & 7 != 5 {
                0
            } else if i8::try_from(disp).is_ok() {
                0x40
            } else {
                0x80
            };
            if index.is_some() || base & 7 == 4 {
                c.push(md | r | 4);
                c.push(scale << 6 | (index.unwrap_or(4) & 7) << 3 | base & 7);
            } else {
                c.push(md | r | base & 7);
            }
            match md {
                0x40 => c.push(disp as u8),
                0x80 => c.extend_from_slice(&disp.to_le_bytes()),
                _ => {}
            }
        }
    }
    c.extend_from_slice(imm);
}

fn mov_imm(a: &mut Asm, reg: u8, v: u32) {
    if reg >= 8 {
        a.code.push(0x41);
    }
    a.code.push(0xb8 | reg & 7);
    a.code.extend_from_slice(&v.to_le_bytes());
}

/// `lea r14d, [r14+n]`
fn move_stack(a: &mut Asm, n: i32) {
    put(a, &[], false, &[0x8d], ESP, at(ESP, None, n), &[]);
}

/// `movbe r8d, [r13+54h]`: the base of fs.
fn fs_base(a: &mut Asm) {
    put(a, &[], false, &[0x0f, 0x38, 0xf0], R8, at(R13, None, 0x54), &[]);
}

/// Exit to the host, which comes back unless the title ends.
fn exit(a: &mut Asm, next: u32, reason: u32) {
    mov_imm(a, R8, next);
    mov_imm(a, R9, reason);
    a.call_host(EXIT);
}

/// Goes to the translation of the guest address in r8d, through the host's lookup array.
pub fn lookup(a: &mut Asm) {
    a.code.extend_from_slice(&[0x4c, 0x8b, 0x0d]); // mov r9, [rip+...]
    a.rel32(Target::Host(LOOKUP));
    a.code.extend_from_slice(&[0x43, 0xff, 0x24, 0xc1]); // jmp [r9+r8*8]
}

/// A guest register as the host has it.
fn gpr(r: u8) -> u8 {
    if r == 4 {
        ESP
    } else {
        r
    }
}

/// Writes what a memory operand needs first and returns it. `avoid`: a register that changes before the
/// access, so the address must not use it. None if it cannot be done.
fn operand(a: &mut Asm, m: Mem, seg: Option<u8>, avoid: Option<u8>) -> Option<H> {
    let address = H::M { base: m.base.map(gpr), index: m.index, scale: m.scale, disp: m.disp };
    match seg {
        Some(4) if m.base.is_none() && m.index.is_none() => {
            fs_base(a);
            return Some(at(R8, Some(MEM), m.disp));
        }
        Some(4) => {
            put(a, &[], false, &[0x8d], R9, address, &[]);
            fs_base(a);
            put(a, &[], false, &[0x8d], R8, at(R8, Some(R9), 0), &[]);
            return Some(at_r8());
        }
        _ => {}
    }
    let uses = |r: Option<u8>| r.is_some() && (m.base == r || m.index == r);
    Some(match (m.base, m.index) {
        (None, None) if (m.disp as u32) < 0x8000_0000 => at(MEM, None, m.disp),
        (None, None) => {
            mov_imm(a, R8, m.disp as u32);
            at_r8()
        }
        // Microsoft keeps small displacements, which cannot go far past the 4 GB of guest memory
        (Some(b), None) if (-0x1000..0x1000).contains(&m.disp) && !uses(avoid) => at(gpr(b), Some(MEM), m.disp),
        _ => {
            put(a, &[], false, &[0x8d], R8, address, &[]);
            at_r8()
        }
    })
}

#[derive(Clone, Copy, PartialEq)]
enum K {
    /// a byte register: al..bl, ah..bh
    G8,
    /// a 16 or 32-bit register: esp is r14
    G,
    /// something else, or a /digit
    X,
}

/// What the reg and rm fields of a ModRM instruction hold.
fn kinds(x: &Insn) -> (K, K) {
    use K::*;
    let op = x.code();
    if x.map() == 0 {
        match op {
            0x00..=0x3f => if op & 1 == 0 { (G8, G8) } else { (G, G) },
            0x69 | 0x6b | 0x85 | 0x87 | 0x89 | 0x8b => (G, G),
            0x84 | 0x86 | 0x88 | 0x8a => (G8, G8),
            0x80 | 0x82 | 0xc0 | 0xc6 | 0xd0 | 0xd2 | 0xf6 | 0xfe => (X, G8),
            0x81 | 0x83 | 0xc1 | 0xc7 | 0xd1 | 0xd3 | 0xf7 | 0xff => (X, G),
            _ => (X, X),
        }
    } else {
        let scalar = x.rep != 0;
        match op {
            0x40..=0x4f | 0xa3 | 0xa4 | 0xa5 | 0xab | 0xac | 0xad | 0xaf | 0xb1 | 0xb3 | 0xb7 | 0xbb..=0xbd | 0xbf | 0xc1 => (G, G),
            0xb0 | 0xc0 => (G8, G8),
            0xb6 | 0xbe => (G, G8),
            0x90..=0x9f => (X, G8),
            0xba => (X, G),
            0x2a if scalar => (X, G),
            0x2c | 0x2d if scalar => (G, X),
            0x50 | 0xc5 | 0xd7 | 0xc3 => (G, X),
            0x6e | 0xc4 => (X, G),
            0x7e if x.rep != 0xf3 => (X, G),
            _ => (X, X),
        }
    }
}

/// The instruction itself, with its operands moved to the host's registers and memory.
fn generic(a: &mut Asm, x: &Insn) -> Option<()> {
    if !x.modrm {
        a.code.extend_from_slice(&x.legacy);
        a.code.extend_from_slice(&x.op);
        a.code.extend_from_slice(&x.imm);
        return Some(());
    }
    let (mut legacy, mut op) = (x.legacy.clone(), x.op.clone());
    if op == [0x82] {
        op[0] = 0x80; // the same instruction, but 82h is not one in 64-bit mode
    }
    if x.map() == 1 && x.mem.is_some() {
        // Microsoft's DLLs do not ask for aligned memory
        match (x.opsize, x.rep, x.code()) {
            (_, 0, 0x28) => op[1] = 0x10,
            (_, 0, 0x29) => op[1] = 0x11,
            (true, 0, 0x6f | 0x7f | 0xe7) => {
                legacy.iter_mut().filter(|p| **p == 0x66).for_each(|p| *p = 0xf3);
                if op[1] == 0xe7 {
                    op[1] = 0x7f;
                }
            }
            _ => {}
        }
    }
    let (rk, mk) = kinds(x);
    let field = |k: K, r: u8| if k == K::G { gpr(r) } else { r };
    let high = |k: K, r: u8| k == K::G8 && (4..8).contains(&r);
    let reg = field(rk, x.reg);
    match x.mem {
        None => {
            let rm = field(mk, x.rm);
            if (reg >= 8 || rm >= 8) && (high(rk, x.reg) || high(mk, x.rm)) {
                return None; // ah..bh cannot be used along with a REX prefix
            }
            put(a, &legacy, false, &op, reg, H::R(rm), &x.imm);
        }
        Some(m) => {
            if high(rk, x.reg) {
                // memory needs REX, which takes ah..bh away: swap the high byte into the low one
                let low = x.reg - 4;
                let o = operand(a, m, x.seg, Some(low))?;
                let swap = [0x86, 0xc0 | low << 3 | x.reg];
                a.code.extend_from_slice(&swap);
                put(a, &legacy, false, &op, low, o, &x.imm);
                a.code.extend_from_slice(&swap);
            } else {
                let o = operand(a, m, x.seg, None)?;
                put(a, &legacy, false, &op, reg, o, &x.imm);
            }
        }
    }
    Some(())
}

/// Lets the host take over before a backward branch, if it asked to.
fn check(a: &mut Asm, va: u32, next: u32) {
    a.code.extend_from_slice(&[0x41, 0x89, 0xca]); // mov r10d, ecx
    put(a, &[], false, &[0x0f, 0xb6], 1, at(R12, None, -0x3c), &[]); // movzx ecx, byte [r12-3Ch]
    a.code.extend_from_slice(&[0x67, 0xe3, 0x20]); // jecxz skip
    a.code.extend_from_slice(&[0x44, 0x89, 0xd1]); // mov ecx, r10d
    put(a, &[], false, &[0xc7], 0, at(RSP, None, 0x20), &va.to_le_bytes());
    exit(a, next, CHECK);
    a.code.extend_from_slice(&[0x41, 0x89, 0xca]);
    a.code.extend_from_slice(&[0x44, 0x89, 0xd1]); // skip: mov ecx, r10d
}

fn push_reg(a: &mut Asm, r: u8, o16: bool) {
    let n = if o16 { 2 } else { 4 };
    let p: &[u8] = if o16 { &[0x66] } else { &[] };
    if r == 4 {
        put(a, p, false, &[0x89], ESP, stack(-n), &[]);
        move_stack(a, -n);
    } else {
        move_stack(a, -n);
        put(a, p, false, &[0x89], r, stack(0), &[]);
    }
}

fn pop_reg(a: &mut Asm, r: u8, o16: bool) {
    let n = if o16 { 2 } else { 4 };
    let p: &[u8] = if o16 { &[0x66] } else { &[] };
    put(a, p, false, &[0x8b], gpr(r), stack(0), &[]);
    if r != 4 {
        move_stack(a, n);
    }
}

/// Pushes a return address and goes to the code at r8d, or at a known address.
fn call(a: &mut Asm, next: u32, to: Option<u32>) {
    put(a, &[], false, &[0xc7], 0, stack(-4), &next.to_le_bytes());
    move_stack(a, -4);
    match to {
        Some(t) => a.jmp_to(Target::Guest(t)),
        None => {
            a.code.extend_from_slice(&[0x45, 0x89, 0xd0]); // mov r8d, r10d
            lookup(a);
        }
    }
}

/// Where helpers are in the code, and the instructions that reach hardware registers.
#[derive(Clone, Copy)]
pub struct Helpers<'a> {
    pub rdtsc: usize,
    pub cpuid: usize,
    pub route: &'a std::collections::HashSet<u32>,
    /// Also routes every access to a fixed address in the hardware's range.
    pub fixed: bool,
    /// Code where each mov and test of memory looks at its address as it runs (the XDK's
    /// libraries that drive the hardware).
    pub checked: &'a [std::ops::Range<u32>],
}

/// Is this an access to a fixed address of the hardware (NV2A at FD000000h, the APU and the rest
/// up to FF000000h)?
fn fixed_hardware(x: &Insn) -> bool {
    let address = match (x.map(), x.code()) {
        (0, 0xa0..=0xa3) => x.value() as u32,
        _ => match x.mem {
            Some(Mem { base: None, index: None, disp, .. }) => disp as u32,
            _ => return false,
        },
    };
    (0xfd00_0000..0xff00_0000).contains(&address)
}

const READ: u32 = 0x30;
const WRITE: u32 = 0x38;

/// An access to hardware registers, done by the host's callbacks as in Microsoft's DLLs: r9d the
/// address, r8d the instruction's address, r10d the size, r11 the value to write; a read leaves
/// the value in r9. With `checked`, the address is looked at as the code runs: below FD000000h,
/// where the hardware starts, the access stays a plain one. The flags are kept around the check.
fn routed(a: &mut Asm, x: &Insn, va: u32, checked: bool) -> Option<()> {
    let op = x.code();
    if x.map() != 0 || x.seg == Some(4) || x.rep != 0 {
        return None;
    }
    let m = match op {
        0xa0..=0xa3 => Mem { base: None, index: None, scale: 0, disp: x.value(), wide: true },
        _ => x.mem?,
    };
    let byte = op & 1 == 0;
    let size: u32 = if byte { 1 } else if x.opsize { 2 } else { 4 };
    let p: &[u8] = if x.opsize && !byte { &[0x66] } else { &[] };
    let reg = if op >= 0xa0 { 0 } else { x.reg };
    let high = byte && reg >= 4 && matches!(op, 0x88 | 0x8a | 0xa0 | 0xa2 | 0x84);
    let kind = match op {
        0x88 | 0x89 | 0xa2 | 0xa3 => 0,
        0xc6 | 0xc7 if x.reg == 0 => 1,
        0x8a | 0x8b | 0xa0 | 0xa1 => 2,
        0xf6 | 0xf7 if x.reg == 0 => 3,
        0x84 | 0x85 => 4,
        _ => return None,
    };
    if checked {
        // Only writes are checked. Routing D3D's reads too stopped Black on a black screen,
        // so reads stay plain and Emu.exe's fault handler does the ones that fault.
        if kind >= 2 {
            return None;
        }
        if high || m.base == Some(4) {
            return None; // ah..bh, and the stack, which is never hardware
        }
        if m.base.is_none() && m.index.is_none() && (m.disp as u32) < 0xfd00_0000 {
            return None;
        }
    } else if high && kind != 0 {
        return None;
    }
    let address = H::M { base: m.base.map(gpr), index: m.index, scale: m.scale, disp: m.disp };
    let at_r9 = at(R9, Some(MEM), 0);
    let mut done = None;
    if kind == 1 && !checked {
        if byte {
            a.code.extend_from_slice(&[0x41, 0xb3, x.imm[0]]); // mov r11b, imm
        } else {
            mov_imm(a, R11, x.value() as u32 & if size == 2 { 0xffff } else { !0 });
        }
    }
    put(a, &[], false, &[0x8d], R9, address, &[]);
    if checked {
        a.code.push(0x9c); // pushfq
        // the hardware is FD000000h-FEFFFFFFh, as for Emu.exe's own fault handler
        put(a, &[], false, &[0x8d], R10, at(R9, None, 0xfd00_0000u32.wrapping_neg() as i32), &[]); // lea r10d, [r9-FD000000h]
        put(a, &[], false, &[0x81], 7, H::R(R10), &0x0200_0000u32.to_le_bytes()); // cmp r10d, 2000000h
        a.code.extend_from_slice(&[0x0f, 0x82, 0, 0, 0, 0]); // jb hardware
        let to_hw = a.code.len();
        a.code.push(0x9d); // popfq
        let o = if byte { 0x88 } else { 0x89 };
        match kind {
            0 => put(a, p, false, &[o], gpr(reg), at_r9, &[]),
            1 => put(a, p, false, &[op], 0, at_r9, &x.imm),
            2 => put(a, p, false, &[o | 2], gpr(reg), at_r9, &[]),
            3 => put(a, p, false, &[op], 0, at_r9, &x.imm),
            _ => put(a, p, false, &[op], gpr(reg), at_r9, &[]),
        }
        a.code.extend_from_slice(&[0xe9, 0, 0, 0, 0]); // jmp done
        done = Some(a.code.len());
        let here = a.code.len() as i32;
        a.code[to_hw - 4..to_hw].copy_from_slice(&(here - to_hw as i32).to_le_bytes());
        a.code.push(0x9d); // popfq
        if kind == 1 {
            if byte {
                a.code.extend_from_slice(&[0x41, 0xb3, x.imm[0]]);
            } else {
                mov_imm(a, R11, x.value() as u32 & if size == 2 { 0xffff } else { !0 });
            }
        }
    }
    mov_imm(a, R8, va);
    mov_imm(a, R10, size);
    match kind {
        0 => {
            if high {
                put(a, &[], false, &[0x89], reg & 3, H::R(R11), &[]); // mov r11d, eax..ebx
                put(a, &[], false, &[0xc1], 5, H::R(R11), &[8]); // shr r11d, 8
            } else {
                put(a, p, false, &[if byte { 0x88 } else { 0x89 }], gpr(reg), H::R(R11), &[]);
            }
            a.call_host(WRITE);
        }
        1 => a.call_host(WRITE),
        2 => {
            a.call_host(READ);
            put(a, p, false, &[if byte { 0x88 } else { 0x89 }], R9, H::R(gpr(reg)), &[]);
        }
        3 => {
            a.call_host(READ);
            put(a, p, false, &[op], 0, H::R(R9), &x.imm);
        }
        _ => {
            a.call_host(READ);
            put(a, p, false, &[op], R9, H::R(gpr(reg)), &[]);
        }
    }
    if let Some(d) = done {
        let here = a.code.len() as i32;
        a.code[d - 4..d].copy_from_slice(&(here - d as i32).to_le_bytes());
    }
    Some(())
}

fn call_helper(a: &mut Asm, at: usize) {
    let rel = at as i64 - (a.code.len() + 5) as i64;
    a.code.push(0xe8);
    a.code.extend_from_slice(&(rel as i32).to_le_bytes());
}

pub enum Flow {
    /// The code goes on to the next instruction.
    Next,
    Stop,
}

/// Writes the translation of `x`, which is at `va`. Instructions that cannot run become int3, as in
/// Microsoft's DLLs.
pub fn translate(a: &mut Asm, x: &Insn, va: u32, h: Helpers) -> Flow {
    let start = (a.code.len(), a.relocs.len());
    let listed = h.route.contains(&va) || h.fixed && fixed_hardware(x);
    let checked = !listed && h.checked.iter().any(|r| r.contains(&va));
    if listed || checked {
        if routed(a, x, va, checked).is_some() {
            return Flow::Next;
        }
        a.code.truncate(start.0);
        a.relocs.truncate(start.1);
    }
    match special(a, x, va, h) {
        Some(flow) => flow,
        None => {
            a.code.truncate(start.0);
            a.relocs.truncate(start.1);
            a.code.push(0xcc);
            Flow::Stop
        }
    }
}

fn special(a: &mut Asm, x: &Insn, va: u32, h: Helpers) -> Option<Flow> {
    use Flow::*;
    let next = va.wrapping_add(x.len as u32);
    let target = || next.wrapping_add(x.value() as u32);
    let op = x.code();
    let o16 = x.opsize;
    if x.map() == 1 {
        match op {
            0x31 => call_helper(a, h.rdtsc),
            0xa2 => call_helper(a, h.cpuid),
            0x80..=0x8f if !o16 => {
                let t = target();
                if t < va {
                    check(a, va, next);
                }
                a.jcc_to(op & 15, Target::Guest(t));
            }
            0x01 if x.reg == 0 && x.mem.is_some() => {
                // sgdt: the limit and base of the guest's GDT are in the host's context
                put(a, &[0x66], false, &[0x0f, 0x38, 0xf0], R10, at(R13, None, 0x8c), &[]);
                put(a, &[], false, &[0x0f, 0x38, 0xf0], R11, at(R13, None, 0x88), &[]);
                let o = operand(a, x.mem?, x.seg, None)?;
                let H::M { base, index, scale, disp } = o else { return None };
                put(a, &[0x66], false, &[0x89], R10, o, &[]);
                put(a, &[], false, &[0x89], R11, H::M { base, index, scale, disp: disp + 2 }, &[]);
            }
            0x08 | 0x09 => {} // invd, wbinvd: the host has no caches to empty
            0x0b | 0x37 => a.code.extend_from_slice(&x.op), // they fault on the host too
            0xc8..=0xcf => {
                let r = gpr(op & 7);
                a.code.extend_from_slice(&x.legacy);
                if r >= 8 {
                    a.code.push(0x41);
                }
                a.code.extend_from_slice(&[0x0f, 0xc8 | r & 7]);
            }
            0x00..=0x0b | 0x20..=0x23 | 0x30 | 0x32..=0x37 | 0x80..=0x8f | 0xa0 | 0xa1 | 0xa8..=0xaa | 0xb2 | 0xb4 | 0xb5 => return None,
            _ => generic(a, x)?,
        }
        return Some(Next);
    }
    match op {
        0x06 | 0x0e | 0x16 | 0x1e if !o16 => {
            // push es, cs, ss, ds: the selector is in the host's context
            let field = [0x20, 0x2c, 0x38, 0x44][op as usize >> 3];
            put(a, &[0x66], false, &[0x0f, 0x38, 0xf0], R10, at(R13, None, field), &[]); // movbe r10w
            a.code.extend_from_slice(&[0x45, 0x0f, 0xb7, 0xd2]); // movzx r10d, r10w
            put(a, &[], false, &[0x89], R10, stack(-4), &[]);
            move_stack(a, -4);
        }
        0x07 | 0x17 | 0x1f if !o16 => {
            // pop es, ss, ds: the host loads the selector
            put(a, &[], false, &[0x0f, 0xb7], R10, stack(0), &[]);
            put(a, &[], false, &[0x89], R10, at(RSP, None, 0), &[]);
            exit(a, next, 0x1b);
            exit(a, next, 0x1c);
            exit(a, next, match op { 0x07 => 0x12, 0x1f => 0x13, _ => 0x16 });
            move_stack(a, 4);
        }
        0x06 | 0x07 | 0x0e | 0x16 | 0x17 | 0x1e | 0x1f | 0x27 | 0x2f | 0x37 | 0x3f | 0x62 | 0x63 | 0x6c..=0x6f | 0x9a | 0xc4
        | 0xc5 | 0xca..=0xcc | 0xce | 0xd4 | 0xf1 | 0xf4 => return None,
        0x40..=0x4f => put(a, &x.legacy, false, &[0xff], op >> 3 & 1, H::R(gpr(op & 7)), &[]),
        0x50..=0x57 => push_reg(a, op & 7, o16),
        0x58..=0x5f => pop_reg(a, op & 7, o16),
        0x60 if !o16 => {
            for (i, r) in [0, 1, 2, 3, ESP, 5, 6, 7].into_iter().enumerate() {
                put(a, &[], false, &[0x89], r, stack(-4 * (i as i32 + 1)), &[]);
            }
            move_stack(a, -0x20);
        }
        0x61 if !o16 => {
            for (r, n) in [(7, 0), (6, 4), (5, 8), (3, 0x10), (2, 0x14), (1, 0x18), (0, 0x1c)] {
                put(a, &[], false, &[0x8b], r, stack(n), &[]);
            }
            move_stack(a, 0x20);
        }
        0x68 | 0x6a => {
            let (n, p, imm): (i32, &[u8], Vec<u8>) =
                if o16 { (2, &[0x66], (x.value() as u16).to_le_bytes().to_vec()) } else { (4, &[], x.value().to_le_bytes().to_vec()) };
            move_stack(a, -n);
            put(a, p, false, &[0xc7], 0, stack(0), &imm);
        }
        0x70..=0x7f => {
            let t = target();
            if t < va {
                check(a, va, next);
            }
            a.jcc_to(op & 15, Target::Guest(t));
        }
        0x8d => {
            let m = x.mem?;
            let address = H::M { base: m.base.map(gpr), index: m.index, scale: m.scale, disp: m.disp };
            put(a, &x.legacy, false, &[0x8d], gpr(x.reg), address, &[]);
        }
        0x8f => {
            let (n, p): (i32, &[u8]) = if o16 { (2, &[0x66]) } else { (4, &[]) };
            put(a, p, false, &[0x8b], R10, stack(0), &[]);
            move_stack(a, n);
            let to = match x.mem {
                Some(m) => operand(a, m, x.seg, None)?,
                None => H::R(gpr(x.rm)),
            };
            put(a, p, false, &[0x89], R10, to, &[]);
        }
        0x90 if !o16 => a.code.extend_from_slice(&[&x.legacy[..], &[0x90]].concat()),
        0x90..=0x97 => {
            let r = gpr(op & 7);
            a.code.extend_from_slice(&x.legacy);
            if r >= 8 {
                a.code.push(0x41);
            }
            a.code.push(0x90 | r & 7);
        }
        0x9c if !o16 => {
            a.code.extend_from_slice(&[0x9c, 0x41, 0x5a]); // pushfq, pop r10
            put(a, &[], false, &[0x0f, 0x38, 0xf0], R11, at(R13, None, 0xa4), &[]); // the guest's IF
            put(a, &[], false, &[0x31], R10, H::R(R11), &[]); // xor r11d, r10d
            put(a, &[], false, &[0x81], 4, H::R(R11), &0x200u32.to_le_bytes());
            put(a, &[], false, &[0x31], R11, H::R(R10), &[]); // xor r10d, r11d
            put(a, &[], false, &[0x89], R10, stack(-4), &[]);
            move_stack(a, -4);
        }
        0x9d if !o16 => {
            put(a, &[], false, &[0x8b], R10, stack(0), &[]);
            move_stack(a, 4);
            a.code.extend_from_slice(&[0x41, 0x52, 0x9d]); // push r10, popfq
            put(a, &[], false, &[0x89], R10, at(RSP, None, 0x18), &[]);
            exit(a, next, POPF);
        }
        0x9c | 0x9d => return None,
        0xa0..=0xa3 => {
            let m = Mem { base: None, index: None, scale: 0, disp: x.value(), wide: true };
            let o = operand(a, m, x.seg, None)?;
            put(a, &x.legacy, false, &[[0x8a, 0x8b, 0x88, 0x89][op as usize - 0xa0]], 0, o, &[]);
        }
        0xa4..=0xa7 | 0xaa..=0xaf => {
            if x.seg == Some(4) {
                return None;
            }
            let si = matches!(op, 0xa4..=0xa7 | 0xac | 0xad);
            let di = !matches!(op, 0xac | 0xad);
            if di {
                put(a, &[], true, &[0x8d], 7, at(7, Some(MEM), 0), &[]);
            }
            if si {
                put(a, &[], true, &[0x8d], 6, at(6, Some(MEM), 0), &[]);
            }
            a.code.extend_from_slice(&x.legacy);
            a.code.push(op);
            if di {
                a.code.extend_from_slice(&[0x89, 0xff]); // mov edi, edi
            }
            if si {
                a.code.extend_from_slice(&[0x89, 0xf6]); // mov esi, esi
            }
        }
        0xb8..=0xbf => {
            let r = gpr(op & 7);
            a.code.extend_from_slice(&x.legacy);
            if r >= 8 {
                a.code.push(0x41);
            }
            a.code.push(0xb8 | r & 7);
            a.code.extend_from_slice(&x.imm);
        }
        0xc2 | 0xc3 if !o16 => {
            let n = if op == 0xc2 { u16::from_le_bytes([x.imm[0], x.imm[1]]) as i32 } else { 0 };
            put(a, &[], false, &[0x8b], R8, stack(0), &[]);
            move_stack(a, 4 + n);
            lookup(a);
            return Some(Stop);
        }
        0xc2 | 0xc3 => return None,
        0xc8 if !o16 && x.imm[2] == 0 => {
            push_reg(a, 5, false);
            put(a, &[], false, &[0x89], ESP, H::R(5), &[]);
            put(a, &[], false, &[0x81], 5, H::R(ESP), &(u16::from_le_bytes([x.imm[0], x.imm[1]]) as u32).to_le_bytes());
        }
        0xc8 => return None,
        0xc9 if !o16 => {
            put(a, &[], false, &[0x89], 5, H::R(ESP), &[]); // mov r14d, ebp
            put(a, &[], false, &[0x8b], 5, stack(0), &[]);
            move_stack(a, 4);
        }
        0xcd => {
            put(a, &[], false, &[0xc7], 0, at(RSP, None, 0), &(x.imm[0] as u32).to_le_bytes());
            exit(a, next, INT);
        }
        0xcf if !o16 => {
            exit(a, next, IRET);
            return Some(Stop);
        }
        0xe4..=0xe7 | 0xec..=0xef => {
            // in and out: the host has the ports. [rsp] port, [rsp+8] size, [rsp+10h] value
            let size: u32 = if op & 1 == 0 { 1 } else if o16 { 2 } else { 4 };
            let p: &[u8] = if o16 { &[0x66] } else { &[] };
            if op < 0xe8 {
                put(a, &[], false, &[0xc7], 0, at(RSP, None, 0), &(x.imm[0] as u32).to_le_bytes());
            } else {
                a.code.extend_from_slice(&[0x44, 0x0f, 0xb7, 0xd2]); // movzx r10d, dx
                put(a, &[], false, &[0x89], R10, at(RSP, None, 0), &[]);
            }
            put(a, &[], false, &[0xc7], 0, at(RSP, None, 8), &size.to_le_bytes());
            if op & 2 == 0 {
                exit(a, next, PORT_IN);
                put(a, p, false, &[if size == 1 { 0x8a } else { 0x8b }], 0, at(RSP, None, 0), &[]);
            } else {
                match size {
                    1 => a.code.extend_from_slice(&[0x44, 0x0f, 0xb6, 0xd0]), // movzx r10d, al
                    2 => a.code.extend_from_slice(&[0x44, 0x0f, 0xb7, 0xd0]), // movzx r10d, ax
                    _ => a.code.extend_from_slice(&[0x41, 0x89, 0xc2]),       // mov r10d, eax
                }
                put(a, &[], false, &[0x89], R10, at(RSP, None, 0x10), &[]);
                exit(a, next, PORT_OUT);
            }
        }
        0xd5 => {
            // aad: al = ah * n + al, ah = 0
            a.code.extend_from_slice(&[0x41, 0x88, 0xc2, 0x88, 0xe0, 0x66, 0x6b, 0xc0, x.imm[0], 0x44, 0x00, 0xd0, 0xb4, 0x00]);
        }
        0xea if !o16 => {
            // a far jump: only its offset counts, as the code has one flat segment
            a.jmp_to(Target::Guest(u32::from_le_bytes(x.imm[..4].try_into().unwrap())));
            return Some(Stop);
        }
        0xd7 => {
            if x.seg == Some(4) {
                return None;
            }
            a.code.extend_from_slice(&[0x44, 0x0f, 0xb6, 0xd0]); // movzx r10d, al
            put(a, &[], false, &[0x8d], R8, at(3, Some(R10), 0), &[]);
            put(a, &[], false, &[0x8a], 0, at_r8(), &[]);
        }
        0xe0..=0xe3 => {
            if op == 0xe3 {
                a.code.push(0x67); // jecxz, not jrcxz
            }
            a.code.extend_from_slice(&[op, 2, 0xeb, 5]);
            a.jmp_to(Target::Guest(target()));
        }
        0xe8 if !o16 => {
            call(a, next, Some(target()));
            return Some(Stop);
        }
        0xe9 | 0xeb if !o16 => {
            let t = target();
            if t < va {
                check(a, va, next);
            }
            a.jmp_to(Target::Guest(t));
            return Some(Stop);
        }
        0xe8 | 0xe9 => return None,
        0xfa => {
            put(a, &[], false, &[0xc7], 0, at(RSP, None, 0x20), &va.to_le_bytes());
            exit(a, next, CHECK);
            exit(a, next, CLI);
        }
        0xfb => exit(a, next, STI),
        0xff if matches!(x.reg, 2 | 4 | 6) && !o16 => {
            // load the operand into r10d (call, push) or r8d (jmp)
            let into = if x.reg == 4 { R8 } else { R10 };
            match x.mem {
                Some(m) => {
                    let o = operand(a, m, x.seg, None)?;
                    put(a, &[], false, &[0x8b], into, o, &[]);
                }
                None => put(a, &[], false, &[0x89], gpr(x.rm), H::R(into), &[]),
            }
            match x.reg {
                2 => call(a, next, None),
                4 => lookup(a),
                _ => {
                    move_stack(a, -4);
                    put(a, &[], false, &[0x89], R10, stack(0), &[]);
                    return Some(Next);
                }
            }
            return Some(Stop);
        }
        0xff if matches!(x.reg, 2..=6) => return None,
        _ => generic(a, x)?,
    }
    Some(Next)
}

