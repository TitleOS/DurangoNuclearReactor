//! A small x64 assembler: just the forms the translator uses.

pub const AX: u8 = 0;
pub const CX: u8 = 1;
pub const DX: u8 = 2;
pub const BX: u8 = 3;
pub const SP: u8 = 4;
pub const R8: u8 = 8;
pub const R15: u8 = 15;

/// Condition codes as used by jcc and setcc.
pub mod cc {
    pub const B: u8 = 2;
    pub const AE: u8 = 3;
    pub const E: u8 = 4;
    pub const NE: u8 = 5;
    pub const BE: u8 = 6;
    pub const A: u8 = 7;
    pub const P: u8 = 10;
    pub const L: u8 = 12;
    pub const G: u8 = 15;
}

#[derive(Clone, Copy, Debug)]
pub enum Rm {
    R(u8),
    M { base: u8, index: Option<u8>, scale: u8, disp: i32 },
    /// An offset in the constant pool.
    Data(u32),
}

/// A field of the guest context, `[rbx+disp]`.
pub const fn ctx(disp: i32) -> Rm {
    Rm::M { base: BX, index: None, scale: 0, disp }
}

/// Guest memory, `[r15+index+disp]`.
pub const fn guest(index: u8, disp: i32) -> Rm {
    Rm::M { base: R15, index: Some(index), scale: 0, disp }
}

/// What a 32-bit relative field in the code refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The translation of a guest address.
    Guest(u32),
    /// A callback slot in PrecompiledPointers, by byte offset.
    Host(u32),
    /// An offset in the constant pool.
    Data(u32),
    /// Multiplier for the host's time stamp counter; InitPrecompiledDll gets it from the host.
    TimeScale,
    /// Time stamp to subtract first.
    TimeStart,
    /// The address that the host resolved for an import, by its number in PrecompiledImportTable.
    Import(u32),
}

/// Arithmetic operations, by their /digit in the 81h group.
#[derive(Clone, Copy)]
pub enum Alu {
    Add = 0,
    Or = 1,
    Adc = 2,
    And = 4,
    Sub = 5,
    Xor = 6,
    Cmp = 7,
}

/// A vector instruction: prefix (0 none, 1 66h, 2 F3h, 3 F2h), opcode map (1 0F, 2 0F38, 3 0F3A)
/// and opcode byte.
#[derive(Clone, Copy, Debug)]
pub struct Sse(pub u8, pub u8, pub u8);

#[allow(dead_code)]
pub mod sse {
    use super::Sse;
    pub const MOVUPS: Sse = Sse(0, 1, 0x10);
    pub const MOVUPS_STORE: Sse = Sse(0, 1, 0x11);
    pub const MOVAPS: Sse = Sse(0, 1, 0x28);
    pub const MOVAPS_STORE: Sse = Sse(0, 1, 0x29);
    pub const MOVSD: Sse = Sse(3, 1, 0x10);
    pub const MOVSD_STORE: Sse = Sse(3, 1, 0x11);
    pub const MOVD: Sse = Sse(1, 1, 0x6e);
    pub const MOVD_TO_GPR: Sse = Sse(1, 1, 0x7e);

    pub const SS2SD: Sse = Sse(2, 1, 0x5a);
    pub const SD2SS: Sse = Sse(3, 1, 0x5a);
    pub const SI2SD: Sse = Sse(3, 1, 0x2a);
    pub const SD2SI: Sse = Sse(3, 1, 0x2d);
    pub const SD2SI_TRUNC: Sse = Sse(3, 1, 0x2c);
    pub const UCOMISD: Sse = Sse(1, 1, 0x2e);
    pub const CMPSD: Sse = Sse(3, 1, 0xc2);
    /// Scalar arithmetic as double; single precision has prefix 2, packed single 0.
    pub const ADD: u8 = 0x58;
    pub const MUL: u8 = 0x59;
    pub const SUB: u8 = 0x5c;
    pub const MIN: u8 = 0x5d;
    pub const DIV: u8 = 0x5e;
    pub const MAX: u8 = 0x5f;
    pub const SQRT: u8 = 0x51;

    pub const ADDPS: Sse = Sse(0, 1, ADD);
    pub const MULPS: Sse = Sse(0, 1, MUL);
    pub const SUBPS: Sse = Sse(0, 1, SUB);
    pub const DIVPS: Sse = Sse(0, 1, DIV);
    pub const MINPS: Sse = Sse(0, 1, MIN);
    pub const MAXPS: Sse = Sse(0, 1, MAX);
    pub const ADDPD: Sse = Sse(1, 1, ADD);
    pub const MULPD: Sse = Sse(1, 1, MUL);
    pub const SUBPD: Sse = Sse(1, 1, SUB);
    pub const RCPPS: Sse = Sse(0, 1, 0x53);
    pub const RSQRTPS: Sse = Sse(0, 1, 0x52);
    pub const CMPPS: Sse = Sse(0, 1, 0xc2);
    pub const DPPS: Sse = Sse(1, 3, 0x40);
    pub const ROUNDPS: Sse = Sse(1, 3, 0x08);
    pub const DQ2PS: Sse = Sse(0, 1, 0x5b);
    pub const PS2DQ: Sse = Sse(1, 1, 0x5b);
    pub const PS2DQ_TRUNC: Sse = Sse(2, 1, 0x5b);
    pub const PS2PD: Sse = Sse(0, 1, 0x5a);
    pub const PD2PS: Sse = Sse(1, 1, 0x5a);
    pub const MOVMSKPS: Sse = Sse(0, 1, 0x50);

    pub const PAND: Sse = Sse(1, 1, 0xdb);
    /// `!a & b`
    pub const PANDN: Sse = Sse(1, 1, 0xdf);
    pub const POR: Sse = Sse(1, 1, 0xeb);
    pub const PXOR: Sse = Sse(1, 1, 0xef);
    pub const PADDB: Sse = Sse(1, 1, 0xfc);
    pub const PADDW: Sse = Sse(1, 1, 0xfd);
    pub const PADDD: Sse = Sse(1, 1, 0xfe);
    pub const PADDSB: Sse = Sse(1, 1, 0xec);
    pub const PADDSW: Sse = Sse(1, 1, 0xed);
    pub const PADDUSB: Sse = Sse(1, 1, 0xdc);
    pub const PADDUSW: Sse = Sse(1, 1, 0xdd);
    pub const PSUBB: Sse = Sse(1, 1, 0xf8);
    pub const PSUBW: Sse = Sse(1, 1, 0xf9);
    pub const PSUBD: Sse = Sse(1, 1, 0xfa);
    pub const PSUBSB: Sse = Sse(1, 1, 0xe8);
    pub const PSUBSW: Sse = Sse(1, 1, 0xe9);
    pub const PSUBUSB: Sse = Sse(1, 1, 0xd8);
    pub const PSUBUSW: Sse = Sse(1, 1, 0xd9);
    pub const PAVGB: Sse = Sse(1, 1, 0xe0);
    pub const PAVGW: Sse = Sse(1, 1, 0xe3);
    pub const PMAXUB: Sse = Sse(1, 1, 0xde);
    pub const PMAXUW: Sse = Sse(1, 2, 0x3e);
    pub const PMAXUD: Sse = Sse(1, 2, 0x3f);
    pub const PMAXSB: Sse = Sse(1, 2, 0x3c);
    pub const PMAXSW: Sse = Sse(1, 1, 0xee);
    pub const PMAXSD: Sse = Sse(1, 2, 0x3d);
    pub const PMINUB: Sse = Sse(1, 1, 0xda);
    pub const PMINUW: Sse = Sse(1, 2, 0x3a);
    pub const PMINUD: Sse = Sse(1, 2, 0x3b);
    pub const PMINSB: Sse = Sse(1, 2, 0x38);
    pub const PMINSW: Sse = Sse(1, 1, 0xea);
    pub const PMINSD: Sse = Sse(1, 2, 0x39);
    pub const PCMPEQB: Sse = Sse(1, 1, 0x74);
    pub const PCMPEQW: Sse = Sse(1, 1, 0x75);
    pub const PCMPEQD: Sse = Sse(1, 1, 0x76);
    pub const PCMPGTB: Sse = Sse(1, 1, 0x64);
    pub const PCMPGTW: Sse = Sse(1, 1, 0x65);
    pub const PCMPGTD: Sse = Sse(1, 1, 0x66);
    pub const PMOVMSKB: Sse = Sse(1, 1, 0xd7);
    pub const PUNPCKLBW: Sse = Sse(1, 1, 0x60);
    pub const PUNPCKLWD: Sse = Sse(1, 1, 0x61);
    pub const PUNPCKLDQ: Sse = Sse(1, 1, 0x62);
    pub const PUNPCKHBW: Sse = Sse(1, 1, 0x68);
    pub const PUNPCKHWD: Sse = Sse(1, 1, 0x69);
    pub const PUNPCKHDQ: Sse = Sse(1, 1, 0x6a);
    pub const PACKSSWB: Sse = Sse(1, 1, 0x63);
    pub const PACKSSDW: Sse = Sse(1, 1, 0x6b);
    pub const PACKUSWB: Sse = Sse(1, 1, 0x67);
    pub const PACKUSDW: Sse = Sse(1, 2, 0x2b);
    pub const PMOVSXBW: Sse = Sse(1, 2, 0x20);
    pub const PMOVSXWD: Sse = Sse(1, 2, 0x23);
    pub const PMOVZXWD: Sse = Sse(1, 2, 0x33);
    pub const PSHUFB: Sse = Sse(1, 2, 0x00);
    pub const PSHUFD: Sse = Sse(1, 1, 0x70);
    pub const SHUFPS: Sse = Sse(0, 1, 0xc6);
    pub const PALIGNR: Sse = Sse(1, 3, 0x0f);
    pub const BLENDPS: Sse = Sse(1, 3, 0x0c);
    pub const INSERTPS: Sse = Sse(1, 3, 0x21);
    /// Shifts by the low 64 bits of a register.
    pub const PSRLQ: Sse = Sse(1, 1, 0xd3);
    pub const PSLLQ: Sse = Sse(1, 1, 0xf3);

    /// Shifts by an immediate: (opcode, /digit).
    pub type Shift = (u8, u8);
    pub const SRLD: Shift = (0x72, 2);
    pub const SRAD: Shift = (0x72, 4);
    pub const SLLD: Shift = (0x72, 6);
    pub const SRLQ: Shift = (0x73, 2);
    pub const SRLDQ: Shift = (0x73, 3);
    pub const SLLQ: Shift = (0x73, 6);
    pub const SLLDQ: Shift = (0x73, 7);

    /// Comparison predicates of cmpps and cmpsd.
    pub const EQ: u8 = 0;
    pub const LT: u8 = 1;
    pub const LE: u8 = 2;
    pub const UNORD: u8 = 3;
    pub const ORD: u8 = 7;
}

#[derive(Default)]
pub struct Asm {
    pub code: Vec<u8>,
    /// Constant pool. It has to be placed at a multiple of 16: MOVAPS reads it too.
    pub data: Vec<u8>,
    /// (position of a rel32 field, what it points to). The field holds a number to add to the
    /// distance from its end.
    pub relocs: Vec<(usize, Target)>,
    /// Where the stack pointer is 28h lower, for a call.
    pub frames: Vec<std::ops::Range<usize>>,
}

#[must_use]
pub struct Label(usize);

impl Asm {
    fn emit(&mut self, prefix: &[u8], w: bool, op: &[u8], reg: u8, rm: Rm, byte_regs: bool, imm: &[u8]) {
        self.code.extend_from_slice(prefix);
        let (b, x) = match rm {
            Rm::R(r) => (r, 0),
            Rm::M { base, index, .. } => (base, index.unwrap_or(0)),
            Rm::Data(_) => (0, 0),
        };
        let rex = (w as u8) << 3 | (reg >> 3) << 2 | (x >> 3) << 1 | b >> 3;
        let low = |r: u8| (4..8).contains(&r);
        if rex != 0 || byte_regs && (low(reg) || matches!(rm, Rm::R(r) if low(r))) {
            self.code.push(0x40 | rex);
        }
        self.code.extend_from_slice(op);
        self.modrm(reg, rm, imm.len());
        self.code.extend_from_slice(imm);
    }

    fn modrm(&mut self, reg: u8, rm: Rm, imm_len: usize) {
        let reg = (reg & 7) << 3;
        match rm {
            Rm::Data(offset) => {
                self.code.push(reg | 5);
                self.relocs.push((self.code.len(), Target::Data(offset)));
                self.code.extend_from_slice(&(-(imm_len as i32)).to_le_bytes());
            }
            Rm::R(r) => self.code.push(0xc0 | reg | r & 7),
            Rm::M { base, index, scale, disp } => {
                let md = if disp == 0 && base & 7 != 5 {
                    0
                } else if i8::try_from(disp).is_ok() {
                    0x40
                } else {
                    0x80
                };
                if index.is_some() || base & 7 == 4 {
                    self.code.push(md | reg | 4);
                    self.code.push(scale << 6 | (index.unwrap_or(4) & 7) << 3 | base & 7);
                } else {
                    self.code.push(md | reg | base & 7);
                }
                match md {
                    0x40 => self.code.push(disp as u8),
                    0x80 => self.code.extend_from_slice(&disp.to_le_bytes()),
                    _ => {}
                }
            }
        }
    }

    pub fn mov(&mut self, w: bool, reg: u8, rm: Rm) {
        self.emit(&[], w, &[0x8b], reg, rm, false, &[]);
    }
    pub fn store(&mut self, w: bool, rm: Rm, reg: u8) {
        self.emit(&[], w, &[0x89], reg, rm, false, &[]);
    }
    pub fn store8(&mut self, rm: Rm, reg: u8) {
        self.emit(&[], false, &[0x88], reg, rm, true, &[]);
    }
    pub fn store16(&mut self, rm: Rm, reg: u8) {
        self.emit(&[0x66], false, &[0x89], reg, rm, false, &[]);
    }
    pub fn store_imm(&mut self, w: bool, rm: Rm, imm: i32) {
        self.emit(&[], w, &[0xc7], 0, rm, false, &imm.to_le_bytes());
    }
    pub fn store_imm8(&mut self, rm: Rm, imm: u8) {
        self.emit(&[], false, &[0xc6], 0, rm, false, &[imm]);
    }
    pub fn movzx8(&mut self, reg: u8, rm: Rm) {
        self.emit(&[], false, &[0x0f, 0xb6], reg, rm, true, &[]);
    }
    pub fn movzx16(&mut self, reg: u8, rm: Rm) {
        self.emit(&[], false, &[0x0f, 0xb7], reg, rm, false, &[]);
    }
    pub fn movsx8(&mut self, reg: u8, rm: Rm) {
        self.emit(&[], true, &[0x0f, 0xbe], reg, rm, true, &[]);
    }
    pub fn movsx16(&mut self, reg: u8, rm: Rm) {
        self.emit(&[], true, &[0x0f, 0xbf], reg, rm, false, &[]);
    }
    pub fn movsxd(&mut self, reg: u8, rm: Rm) {
        self.emit(&[], true, &[0x63], reg, rm, false, &[]);
    }
    /// Loads a constant with the shortest encoding; the upper half follows `v`.
    pub fn mov_imm(&mut self, reg: u8, v: u64) {
        if v == 0 {
            self.emit(&[], false, &[0x33], reg, Rm::R(reg), false, &[]);
        } else if let Ok(v) = u32::try_from(v) {
            if reg > 7 {
                self.code.push(0x41);
            }
            self.code.push(0xb8 | reg & 7);
            self.code.extend_from_slice(&v.to_le_bytes());
        } else if let Ok(v) = i32::try_from(v as i64) {
            self.store_imm(true, Rm::R(reg), v);
        } else {
            self.code.extend_from_slice(&[0x48 | reg >> 3, 0xb8 | reg & 7]);
            self.code.extend_from_slice(&v.to_le_bytes());
        }
    }
    /// Byte-swapping load. `size` is 2, 4 or 8; 16-bit loads leave bits 16 and up unchanged.
    pub fn load_be(&mut self, size: u8, reg: u8, rm: Rm) {
        let p: &[u8] = if size == 2 { &[0x66] } else { &[] };
        self.emit(p, size == 8, &[0x0f, 0x38, 0xf0], reg, rm, false, &[]);
    }
    pub fn store_be(&mut self, size: u8, rm: Rm, reg: u8) {
        let p: &[u8] = if size == 2 { &[0x66] } else { &[] };
        self.emit(p, size == 8, &[0x0f, 0x38, 0xf1], reg, rm, false, &[]);
    }
    pub fn bswap(&mut self, w: bool, reg: u8) {
        self.code.extend_from_slice(&[0x40 | (w as u8) << 3 | reg >> 3, 0x0f, 0xc8 | reg & 7]);
    }
    /// `reg = reg op rm`
    pub fn alu(&mut self, op: Alu, w: bool, reg: u8, rm: Rm) {
        self.emit(&[], w, &[(op as u8) << 3 | 3], reg, rm, false, &[]);
    }
    pub fn alu_imm(&mut self, op: Alu, w: bool, rm: Rm, imm: i32) {
        if let Ok(i) = i8::try_from(imm) {
            self.emit(&[], w, &[0x83], op as u8, rm, false, &[i as u8]);
        } else {
            self.emit(&[], w, &[0x81], op as u8, rm, false, &imm.to_le_bytes());
        }
    }
    pub fn cmp8_imm(&mut self, rm: Rm, imm: u8) {
        self.emit(&[], false, &[0x80], 7, rm, false, &[imm]);
    }
    pub fn alu8(&mut self, op: Alu, reg: u8, rm: Rm) {
        self.emit(&[], false, &[(op as u8) << 3 | 2], reg, rm, true, &[]);
    }
    pub fn test(&mut self, w: bool, a: u8, b: u8) {
        self.emit(&[], w, &[0x85], a, Rm::R(b), false, &[]);
    }
    pub fn not(&mut self, w: bool, reg: u8) {
        self.emit(&[], w, &[0xf7], 2, Rm::R(reg), false, &[]);
    }
    pub fn neg(&mut self, w: bool, reg: u8) {
        self.emit(&[], w, &[0xf7], 3, Rm::R(reg), false, &[]);
    }
    /// Unsigned rdx:rax = rax * rm
    pub fn mul(&mut self, w: bool, rm: Rm) {
        self.emit(&[], w, &[0xf7], 4, rm, false, &[]);
    }
    /// Signed rdx:rax = rax * rm
    pub fn imul_wide(&mut self, w: bool, rm: Rm) {
        self.emit(&[], w, &[0xf7], 5, rm, false, &[]);
    }
    pub fn div(&mut self, w: bool, rm: Rm) {
        self.emit(&[], w, &[0xf7], 6, rm, false, &[]);
    }
    pub fn idiv(&mut self, w: bool, rm: Rm) {
        self.emit(&[], w, &[0xf7], 7, rm, false, &[]);
    }
    /// Sign-extends eax into edx, or rax into rdx.
    pub fn cdq(&mut self, w: bool) {
        if w {
            self.code.push(0x48);
        }
        self.code.push(0x99);
    }
    pub fn imul(&mut self, w: bool, reg: u8, rm: Rm) {
        self.emit(&[], w, &[0x0f, 0xaf], reg, rm, false, &[]);
    }
    pub fn imul_imm(&mut self, w: bool, reg: u8, rm: Rm, imm: i32) {
        self.emit(&[], w, &[0x69], reg, rm, false, &imm.to_le_bytes());
    }
    pub fn lzcnt(&mut self, w: bool, reg: u8, rm: Rm) {
        self.emit(&[0xf3], w, &[0x0f, 0xbd], reg, rm, false, &[]);
    }
    pub fn rol_imm(&mut self, w: bool, reg: u8, n: u8) {
        self.emit(&[], w, &[0xc1], 0, Rm::R(reg), false, &[n]);
    }
    pub fn shl_imm(&mut self, w: bool, reg: u8, n: u8) {
        self.emit(&[], w, &[0xc1], 4, Rm::R(reg), false, &[n]);
    }
    pub fn shr_imm(&mut self, w: bool, reg: u8, n: u8) {
        self.emit(&[], w, &[0xc1], 5, Rm::R(reg), false, &[n]);
    }
    pub fn sar_imm(&mut self, w: bool, reg: u8, n: u8) {
        self.emit(&[], w, &[0xc1], 7, Rm::R(reg), false, &[n]);
    }
    pub fn rol_cl(&mut self, w: bool, reg: u8) {
        self.emit(&[], w, &[0xd3], 0, Rm::R(reg), false, &[]);
    }
    pub fn shl_cl(&mut self, w: bool, reg: u8) {
        self.emit(&[], w, &[0xd3], 4, Rm::R(reg), false, &[]);
    }
    pub fn shr_cl(&mut self, w: bool, reg: u8) {
        self.emit(&[], w, &[0xd3], 5, Rm::R(reg), false, &[]);
    }
    pub fn sar_cl(&mut self, w: bool, reg: u8) {
        self.emit(&[], w, &[0xd3], 7, Rm::R(reg), false, &[]);
    }
    /// Shift or rotate by cl, on the low 1, 2 or 4 bytes: /0 rol, /4 shl, /5 shr, /7 sar.
    pub fn shift_cl(&mut self, size: u8, digit: u8, reg: u8) {
        let prefix: &[u8] = if size == 2 { &[0x66] } else { &[] };
        self.emit(prefix, false, &[if size == 1 { 0xd2 } else { 0xd3 }], digit, Rm::R(reg), false, &[]);
    }
    /// Copies bit `n` of `rm` to the carry flag.
    pub fn bt(&mut self, w: bool, rm: Rm, n: u8) {
        self.emit(&[], w, &[0x0f, 0xba], 4, rm, false, &[n]);
    }
    pub fn setcc(&mut self, c: u8, rm: Rm) {
        self.emit(&[], false, &[0x0f, 0x90 | c], 0, rm, true, &[]);
    }
    pub fn lock_cmpxchg(&mut self, w: bool, rm: Rm, reg: u8) {
        self.emit(&[0xf0], w, &[0x0f, 0xb1], reg, rm, false, &[]);
    }
    pub fn lea(&mut self, reg: u8, rm: Rm) {
        self.emit(&[], true, &[0x8d], reg, rm, false, &[]);
    }

    /// Adds bytes to the constant pool, or finds them there.
    pub fn constant(&mut self, bytes: &[u8]) -> Rm {
        let at = self.data.chunks(16).enumerate().map(|c| 16 * c.0).find(|&o| self.data[o..].starts_with(bytes));
        let at = at.unwrap_or_else(|| {
            let o = self.data.len();
            self.data.extend_from_slice(bytes);
            self.data.resize(self.data.len().next_multiple_of(16), 0);
            o
        });
        Rm::Data(at as u32)
    }
    /// A vector with `v` in all four words.
    pub fn splat32(&mut self, v: u32) -> Rm {
        self.constant(&[v; 4].map(u32::to_le_bytes).concat())
    }
    pub fn splat8(&mut self, v: u8) -> Rm {
        self.constant(&[v; 16])
    }

    // --- vector instructions, all in their AVX form. Except for MOVAPS their memory operands
    // need no alignment. ---

    fn vex(&mut self, op: Sse, wide: bool, ymm: bool, reg: u8, a: u8, rm: Rm, imm: &[u8]) {
        let (b, x) = match rm {
            Rm::R(r) => (r, 0),
            Rm::M { base, index, .. } => (base, index.unwrap_or(0)),
            Rm::Data(_) => (0, 0),
        };
        let last = (!a & 15) << 3 | (ymm as u8) << 2 | op.0;
        let r = (reg < 8) as u8;
        if op.1 == 1 && !wide && b < 8 && x < 8 {
            self.code.extend_from_slice(&[0xc5, r << 7 | last]);
        } else {
            let bits = r << 7 | ((x < 8) as u8) << 6 | ((b < 8) as u8) << 5;
            self.code.extend_from_slice(&[0xc4, bits | op.1, (wide as u8) << 7 | last]);
        }
        self.code.push(op.2);
        self.modrm(reg, rm, imm.len());
        self.code.extend_from_slice(imm);
    }
    /// `dst = a op rm`
    pub fn v(&mut self, op: Sse, dst: u8, a: u8, rm: Rm) {
        self.vex(op, false, false, dst, a, rm, &[]);
    }
    /// `dst = op rm`; also for stores, with the operands swapped.
    pub fn v1(&mut self, op: Sse, dst: u8, rm: Rm) {
        self.vex(op, false, false, dst, 0, rm, &[]);
    }
    pub fn vi(&mut self, op: Sse, dst: u8, a: u8, rm: Rm, imm: u8) {
        self.vex(op, false, false, dst, a, rm, &[imm]);
    }
    /// An instruction without a second source, with an immediate.
    pub fn v1i(&mut self, op: Sse, dst: u8, rm: Rm, imm: u8) {
        self.vex(op, false, false, dst, 0, rm, &[imm]);
    }
    /// A conversion or move to or from a 64-bit general register or memory.
    pub fn v1w(&mut self, op: Sse, dst: u8, rm: Rm) {
        self.vex(op, true, false, dst, 0, rm, &[]);
    }
    /// `dst = a op rm` with a 64-bit integer source.
    pub fn vex_wide(&mut self, op: Sse, dst: u8, a: u8, rm: Rm) {
        self.vex(op, true, false, dst, a, rm, &[]);
    }
    /// 256-bit form.
    pub fn v256(&mut self, op: Sse, dst: u8, a: u8, rm: Rm) {
        self.vex(op, false, true, dst, a, rm, &[]);
    }
    pub fn vshift(&mut self, op: sse::Shift, dst: u8, src: u8, n: u8) {
        self.vex(Sse(1, 1, op.0), false, false, op.1, dst, Rm::R(src), &[n]);
    }
    /// Takes each byte from `rm` where the top bit of the byte in `mask` is set, else from `a`.
    pub fn blendv(&mut self, dst: u8, a: u8, rm: Rm, mask: u8) {
        self.vex(Sse(1, 3, 0x4c), false, false, dst, a, rm, &[mask << 4]);
    }
    pub fn ldmxcsr(&mut self, rm: Rm) {
        self.vex(Sse(0, 1, 0xae), false, false, 2, 0, rm, &[]);
    }
    pub fn stmxcsr(&mut self, rm: Rm) {
        self.vex(Sse(0, 1, 0xae), false, false, 3, 0, rm, &[]);
    }

    /// rax = time base: the host's time stamp counter, offset and scaled. Uses rdx.
    pub fn time_base(&mut self) {
        self.code.extend_from_slice(&[0x0f, 0x31]); // rdtsc
        self.shl_imm(true, DX, 32);
        self.alu(Alu::Or, true, AX, Rm::R(DX));
        self.code.extend_from_slice(&[0x48, 0x2b, 0x05]); // sub rax, [rip+...]
        self.rel32(Target::TimeStart);
        self.code.extend_from_slice(&[0x48, 0x0f, 0xaf, 0x05]); // imul rax, [rip+...]
        self.rel32(Target::TimeScale);
        self.shr_imm(true, AX, 16);
    }

    pub fn load_import(&mut self, reg: u8, index: u32) {
        self.code.extend_from_slice(&[0x8b, reg << 3 | 5]);
        self.rel32(Target::Import(index));
    }

    /// Adds code that runs with 28h bytes of stack, as a call needs.
    pub fn framed(&mut self, code: impl FnOnce(&mut Self)) {
        self.alu_imm(Alu::Sub, true, Rm::R(SP), 0x28);
        let start = self.code.len();
        code(self);
        self.alu_imm(Alu::Add, true, Rm::R(SP), 0x28);
        self.frames.push(start..self.code.len());
    }

    /// Full memory barrier.
    pub fn barrier(&mut self) {
        let top = Rm::M { base: SP, index: None, scale: 0, disp: 0 };
        self.emit(&[0xf0], false, &[0x83], 1, top, false, &[0]);
    }
    pub fn ret(&mut self) {
        self.code.push(0xc3);
    }
    /// Short forward jump; `bind` sets where it lands.
    pub fn jcc(&mut self, c: u8) -> Label {
        self.code.extend_from_slice(&[0x70 | c, 0]);
        Label(self.code.len())
    }
    pub fn jmp(&mut self) -> Label {
        self.code.extend_from_slice(&[0xeb, 0]);
        Label(self.code.len())
    }
    pub fn bind(&mut self, l: Label) {
        self.code[l.0 - 1] = i8::try_from(self.code.len() - l.0).expect("short jump too long") as u8;
    }
    pub fn rel32(&mut self, t: Target) {
        self.relocs.push((self.code.len(), t));
        self.code.extend_from_slice(&[0; 4]);
    }
    pub fn jmp_to(&mut self, t: Target) {
        self.code.push(0xe9);
        self.rel32(t);
    }
    pub fn jcc_to(&mut self, c: u8, t: Target) {
        self.code.extend_from_slice(&[0x0f, 0x80 | c]);
        self.rel32(t);
    }
    pub fn call_to(&mut self, t: Target) {
        self.code.push(0xe8);
        self.rel32(t);
    }
    /// Calls through a PrecompiledPointers slot.
    pub fn call_host(&mut self, slot: u32) {
        self.code.extend_from_slice(&[0xff, 0x15]);
        self.rel32(Target::Host(slot));
    }
    pub fn jmp_host(&mut self, slot: u32) {
        self.code.extend_from_slice(&[0xff, 0x25]);
        self.rel32(Target::Host(slot));
    }
    pub fn call_rm(&mut self, rm: Rm) {
        self.emit(&[], false, &[0xff], 2, rm, false, &[]);
    }
    pub fn jmp_rm(&mut self, rm: Rm) {
        self.emit(&[], false, &[0xff], 4, rm, false, &[]);
    }
}
