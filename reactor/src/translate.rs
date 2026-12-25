//! Translates one PowerPC instruction at a time.
//!
//! All guest state lives in the context block between instructions, so every guest address can be
//! entered directly. Host registers rax, rcx, rdx and r8-r11 are scratch; rbx and r15 are fixed.
//! Each call site makes its own stack frame, so code never depends on where a function starts.

use crate::asm::*;
use crate::pe::GuestImage;

pub mod fpu;
pub mod vmx;

// Guest context, relative to rbx.
pub const CR: i32 = -0x40; // one byte per condition bit, bit 0 first
pub const LR: i32 = -0x20;
pub const CTR: i32 = -0x18;
pub const ARRAY: i32 = -0x10; // lookup array: host code for guest address g is at array + g*2
pub const PC: i32 = -0x08; // set before anything that can call into the host
pub const MXCSR: i32 = 0x10;
pub const XER_SO: i32 = 0x14;
pub const XER_OV: i32 = 0x15; // from its place between the other two: no code here uses it
pub const XER_CA: i32 = 0x16;
pub const XER_COUNT: i32 = 0x17; // the byte count for lswx and stswx
const XER_BITS: [(u8, i32); 3] = [(31, XER_SO), (30, XER_OV), (29, XER_CA)];
pub const FPSCR: i32 = 0x1e8;
pub const VSCR: i32 = 0x1ec;
pub const MSR: i32 = 0x1f0;
pub const RESERVED: i32 = 0x9f0; // value seen by lwarx, as stored in memory

// PrecompiledPointers slots.
pub const HOST_SERVICE: u32 = 0x08; // opcode 1, dx = service number
pub const HOST_TRAP: u32 = 0x28; // rcx = guest address of the trap
pub const HOST_MMIO_READ32: u32 = 0x40; // ecx = address; returns the value as stored in eax
pub const HOST_MMIO_WRITE32: u32 = 0x48; // ecx = address, edx = value as stored

/// The instruction has no translation yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported;

pub type Done = Result<(), Unsupported>;

/// Context offset of a general register.
pub const fn gpr(n: u32) -> i32 {
    match n {
        0 => 0x80,
        1 => 0x08,
        2 => 0x88,
        3 => 0x00,
        4..=12 => 0x18 + 8 * (n as i32 - 4),
        13..=27 => 0x90 + 8 * (n as i32 - 13),
        _ => 0x60 + 8 * (n as i32 - 28),
    }
}

/// Bits mb to me (PowerPC numbering, 0 = top); wraps around when mb > me.
fn mask32(mb: u32, me: u32) -> u32 {
    let a = u32::MAX >> mb;
    let b = u32::MAX << (31 - me);
    if mb <= me { a & b } else { a | b }
}

fn mask64(mb: u32, me: u32) -> u64 {
    let a = u64::MAX >> mb;
    let b = u64::MAX << (63 - me);
    if mb <= me { a & b } else { a | b }
}

/// An instruction word and its fields.
#[derive(Clone, Copy)]
struct Op(u32);

impl Op {
    fn d(self) -> u32 {
        self.0 >> 21 & 31
    }
    fn a(self) -> u32 {
        self.0 >> 16 & 31
    }
    fn b(self) -> u32 {
        self.0 >> 11 & 31
    }
    fn c(self) -> u32 {
        self.0 >> 6 & 31
    }
    fn simm(self) -> i32 {
        self.0 as i16 as i32
    }
    fn uimm(self) -> u32 {
        self.0 & 0xffff
    }
    /// Displacement of the 64-bit loads and stores and of bc.
    fn disp14(self) -> i32 {
        (self.0 & 0xfffc) as i16 as i32
    }
    fn rc(self) -> bool {
        self.0 & 1 != 0
    }
    fn xo(self) -> u32 {
        self.0 >> 1 & 0x3ff
    }
    fn spr(self) -> u32 {
        self.b() << 5 | self.a()
    }
}

/// `[array + target*2]` with the target in rcx; loads the array pointer into rdx.
pub fn through_array(a: &mut Asm) -> Rm {
    a.mov(true, DX, ctx(ARRAY));
    Rm::M { base: DX, index: Some(CX), scale: 1, disp: 0 }
}

/// Whether a word access may reach the GPU registers at 7Fxxxxxx, judging by the instructions
/// before it (nearest first): one of them loads such an address into a register it uses. The
/// translation still checks the address, so a wrong yes only costs time.
fn may_reach_gpu(w: u32, before: impl Iterator<Item = u32>) -> bool {
    const REACH: usize = 64;
    let o = Op(w);
    let indexed = match w >> 26 {
        32 | 36 => false,
        31 => matches!(o.xo(), 23 | 151 | 534 | 662),
        _ => return false,
    };
    let mut regs = 1u32 << o.a() | if indexed { 1 << o.b() } else { 0 };
    for p in before.take(REACH) {
        let q = Op(p);
        match p >> 26 {
            15 if q.a() == 0 && regs >> q.d() & 1 != 0 => {
                if q.uimm() >> 8 == 0x7f {
                    return true;
                }
            }
            // addi, addis and ori: follow the source register
            14 | 15 if regs >> q.d() & 1 != 0 => regs |= 1 << q.a(),
            24 if regs >> q.a() & 1 != 0 => regs |= 1 << q.d(),
            _ => {}
        }
    }
    false
}

/// What the code around an instruction says about it.
#[derive(Clone, Copy, Default)]
pub struct Near {
    /// It may access a GPU register; see `may_reach_gpu`.
    pub gpu: bool,
    /// A `blr` follows.
    pub returns: bool,
}

impl Near {
    /// `before` is the code before the instruction, nearest first, and `next` the word after it.
    pub fn new(w: u32, before: impl Iterator<Item = u32>, next: Option<u32>) -> Self {
        Self { gpu: may_reach_gpu(w, before), returns: next == Some(0x4e80_0020) }
    }
}

/// Translates the instruction at guest address `pc`.
pub fn piece(asm: &mut Asm, image: &GuestImage, pc: u32) -> Done {
    let offset = pc.wrapping_sub(image.base);
    if offset as usize + 4 > image.data.len() {
        return Err(Unsupported);
    }
    let w = image.word(offset);
    let before = (0..offset / 4).rev().map(|i| image.word(4 * i));
    let next = (offset as usize + 8 <= image.data.len()).then(|| image.word(offset + 4));
    Translator::new(asm).instruction(pc, w, Near::new(w, before, next))
}

pub struct Translator<'a> {
    asm: &'a mut Asm,
    pc: u32,
    near: Near,
}

impl<'a> Translator<'a> {
    pub fn new(asm: &'a mut Asm) -> Self {
        Self { asm, pc: 0, near: Near::default() }
    }

    /// Adds the code for instruction `w` at guest address `pc`. Afterwards control falls through
    /// to the code for `pc + 4`, unless the instruction always branches.
    pub fn instruction(&mut self, pc: u32, w: u32, near: Near) -> Done {
        (self.pc, self.near) = (pc, near);
        let (code, relocs, frames) = (self.asm.code.len(), self.asm.relocs.len(), self.asm.frames.len());
        let r = self.dispatch(Op(w));
        if r.is_err() {
            self.asm.code.truncate(code);
            self.asm.relocs.truncate(relocs);
            self.asm.frames.truncate(frames);
        }
        r
    }

    // --- registers and flags ---

    fn ld(&mut self, r: u8, n: u32) {
        self.asm.mov(true, r, ctx(gpr(n)));
    }

    fn ld32(&mut self, r: u8, n: u32) {
        self.asm.mov(false, r, ctx(gpr(n)));
    }

    fn st(&mut self, n: u32, r: u8) {
        self.asm.store(true, ctx(gpr(n)), r);
    }

    /// Writes lt, gt and eq from the host flags and copies so. Uses rcx.
    fn set_cr(&mut self, field: u32, lt: u8, gt: u8) {
        let f = CR + 4 * field as i32;
        self.asm.setcc(lt, ctx(f));
        self.asm.setcc(gt, ctx(f + 1));
        self.asm.setcc(cc::E, ctx(f + 2));
        self.asm.movzx8(CX, ctx(XER_SO));
        self.asm.store8(ctx(f + 3), CX);
    }

    /// Stores a result, and compares its low half with zero if the instruction asks for it.
    fn result(&mut self, n: u32, r: u8, rc: bool) {
        self.st(n, r);
        if rc {
            self.asm.test(false, r, r);
            self.set_cr(0, cc::L, cc::G);
        }
    }

    fn set_pc(&mut self) {
        self.asm.mov_imm(AX, self.pc as u64);
        self.asm.store(true, ctx(PC), AX);
    }

    fn call_host(&mut self, slot: u32) {
        self.asm.framed(|a| a.call_host(slot));
    }

    // --- memory ---

    /// Address rA + displacement; uses rcx.
    fn ea_d(&mut self, a: u32, disp: i32) -> Rm {
        if a == 0 {
            self.asm.mov_imm(CX, disp as u32 as u64);
            return guest(CX, 0);
        }
        self.ld32(CX, a);
        guest(CX, disp)
    }

    /// Puts the 32-bit address rA + rB in ecx.
    fn ea_x(&mut self, o: Op) {
        self.ld32(CX, o.b());
        if o.a() != 0 {
            self.asm.alu(Alu::Add, false, CX, ctx(gpr(o.a())));
        }
    }

    fn load(&mut self, d: u32, size: u8, signed: bool, ea: Rm) {
        match (size, signed) {
            (1, _) => self.asm.movzx8(AX, ea),
            (2, true) => {
                self.asm.load_be(2, AX, ea);
                self.asm.movsx16(AX, Rm::R(AX));
            }
            (2, false) => {
                self.asm.load_be(2, AX, ea);
                self.asm.movzx16(AX, Rm::R(AX));
            }
            (4, true) => {
                self.asm.load_be(4, AX, ea);
                self.asm.movsxd(AX, Rm::R(AX));
            }
            _ => self.asm.load_be(size, AX, ea),
        }
        self.st(d, AX);
    }

    fn store(&mut self, s: u32, size: u8, ea: Rm) {
        self.asm.mov(size == 8, AX, ctx(gpr(s)));
        if size == 1 {
            self.asm.store8(ea, AX);
        } else {
            self.asm.store_be(size, ea, AX);
        }
    }

    fn load_d(&mut self, o: Op, size: u8, signed: bool, disp: i32, update: bool) -> Done {
        if !update {
            let ea = self.ea_d(o.a(), disp);
            self.load(o.d(), size, signed, ea);
            return Ok(());
        }
        if o.a() == 0 || o.a() == o.d() {
            return Err(Unsupported);
        }
        self.ld32(CX, o.a());
        self.asm.alu_imm(Alu::Add, false, Rm::R(CX), disp);
        self.load(o.d(), size, signed, guest(CX, 0));
        self.asm.store(false, ctx(gpr(o.a())), CX);
        Ok(())
    }

    fn store_d(&mut self, o: Op, size: u8, disp: i32, update: bool) -> Done {
        if update && o.a() == 0 {
            return Err(Unsupported);
        }
        if update && (size == 2 || size == 8) {
            // Microsoft's code updates only the low half here; stwu and stbu update all 64 bits
            self.ld32(CX, o.a());
            self.asm.alu_imm(Alu::Add, false, Rm::R(CX), disp);
            self.store(o.d(), size, guest(CX, 0));
            self.asm.store(false, ctx(gpr(o.a())), CX);
            return Ok(());
        }
        let ea = self.ea_d(o.a(), disp);
        self.store(o.d(), size, ea);
        if update {
            self.asm.alu_imm(Alu::Add, true, ctx(gpr(o.a())), disp);
        }
        Ok(())
    }

    fn load_x(&mut self, o: Op, size: u8, signed: bool, update: bool) -> Done {
        if update && (o.a() == 0 || o.a() == o.d()) {
            return Err(Unsupported);
        }
        self.ea_x(o);
        self.load(o.d(), size, signed, guest(CX, 0));
        if update {
            self.asm.store(false, ctx(gpr(o.a())), CX);
        }
        Ok(())
    }

    fn store_x(&mut self, o: Op, size: u8, update: bool) -> Done {
        if update && o.a() == 0 {
            return Err(Unsupported);
        }
        self.ea_x(o);
        self.store(o.d(), size, guest(CX, 0));
        if update {
            // Microsoft's stbux clears the upper half; the others leave it alone
            self.asm.store(size == 1, ctx(gpr(o.a())), CX);
        }
        Ok(())
    }

    /// A word access whose address, in ecx, may be a GPU register.
    fn gpu_access(&mut self, load: bool, d: u32, reversed: bool) {
        if !load {
            self.ld32(DX, d);
            if !reversed {
                self.asm.bswap(false, DX);
            }
        }
        self.asm.mov(false, AX, Rm::R(CX));
        self.asm.shr_imm(false, AX, 24);
        self.asm.alu_imm(Alu::Cmp, false, Rm::R(AX), 0x7f);
        let gpu = self.asm.jcc(cc::E);
        if load {
            self.asm.mov(false, AX, guest(CX, 0));
        } else {
            self.asm.store(false, guest(CX, 0), DX);
        }
        let done = self.asm.jmp();
        self.asm.bind(gpu);
        self.call_host(if load { HOST_MMIO_READ32 } else { HOST_MMIO_WRITE32 });
        self.asm.bind(done);
        if load {
            if reversed {
                self.asm.mov(false, AX, Rm::R(AX));
            } else {
                self.asm.bswap(false, AX);
            }
            self.st(d, AX);
        }
    }

    /// lwarx and ldarx
    fn load_reserve(&mut self, o: Op, wide: bool) {
        self.ea_x(o);
        self.asm.mov(wide, AX, guest(CX, 0));
        self.asm.store(wide, ctx(RESERVED), AX);
        self.asm.bswap(wide, AX);
        self.st(o.d(), AX);
    }

    /// stwcx. and stdcx.: succeed if memory still holds the value the reservation saw.
    fn store_conditional(&mut self, o: Op, wide: bool) {
        self.ea_x(o);
        self.asm.mov(wide, DX, ctx(gpr(o.d())));
        self.asm.bswap(wide, DX);
        self.asm.mov(wide, AX, ctx(RESERVED));
        self.asm.lock_cmpxchg(wide, guest(CX, 0), DX);
        self.asm.setcc(cc::E, ctx(CR + 2));
        self.asm.store_imm8(ctx(CR), 0);
        self.asm.store_imm8(ctx(CR + 1), 0);
        self.asm.movzx8(CX, ctx(XER_SO));
        self.asm.store8(ctx(CR + 3), CX);
    }

    // --- arithmetic and logic ---

    /// rA = rS op immediate, where the immediate may not fit a sign-extended 32-bit field.
    fn logic_imm(&mut self, o: Op, op: Alu, imm: u32, rc: bool) {
        self.ld(AX, o.d());
        if let Ok(i) = i32::try_from(imm) {
            self.asm.alu_imm(op, true, Rm::R(AX), i);
        } else {
            self.asm.mov_imm(DX, imm as u64);
            self.asm.alu(op, true, AX, Rm::R(DX));
        }
        self.result(o.a(), AX, rc);
    }

    /// rA = rS op rB; `not_b` and `not_out` give the complemented forms.
    fn logic(&mut self, o: Op, op: Alu, not_b: bool, not_out: bool) {
        self.ld(AX, o.b());
        if not_b {
            self.asm.not(true, AX);
        }
        if o.d() != o.b() || not_b || matches!(op, Alu::Xor) {
            self.asm.alu(op, true, AX, ctx(gpr(o.d())));
        }
        if not_out {
            self.asm.not(true, AX);
        }
        self.result(o.a(), AX, o.rc());
    }

    /// rD = (rA or ~rA) + addend + CA, where the addend is rB or a constant. CA comes from the
    /// low 32 bits.
    fn add_extended(&mut self, o: Op, complement: bool, constant: Option<i32>) {
        self.asm.movzx8(R8, ctx(XER_CA));
        self.ld(AX, o.a());
        if complement {
            self.asm.not(true, AX);
        }
        self.asm.mov(false, DX, Rm::R(AX));
        self.asm.bt(false, Rm::R(R8), 0);
        match constant {
            None => self.asm.alu(Alu::Adc, false, DX, ctx(gpr(o.b()))),
            Some(i) => self.asm.alu_imm(Alu::Adc, false, Rm::R(DX), i),
        }
        self.asm.setcc(cc::B, ctx(XER_CA));
        match constant {
            None => self.asm.alu(Alu::Add, true, AX, ctx(gpr(o.b()))),
            Some(0) => {}
            Some(i) => self.asm.alu_imm(Alu::Add, true, Rm::R(AX), i),
        }
        self.asm.alu(Alu::Add, true, AX, Rm::R(R8));
        self.result(o.d(), AX, o.rc());
    }

    /// Division gives 0 for a zero divisor, where the x64 instruction would fault.
    fn divide(&mut self, o: Op, wide: bool, signed: bool) {
        self.set_pc();
        self.asm.mov(wide, CX, ctx(gpr(o.b())));
        self.asm.mov_imm(AX, 0);
        self.asm.test(wide, CX, CX);
        let zero = self.asm.jcc(cc::E);
        self.asm.mov(wide, AX, ctx(gpr(o.a())));
        if signed {
            // x / -1 is -x. This also avoids the fault for the most negative x.
            self.asm.alu_imm(Alu::Cmp, wide, Rm::R(CX), -1);
            let normal = self.asm.jcc(cc::NE);
            self.asm.neg(wide, AX);
            let done = self.asm.jmp();
            self.asm.bind(normal);
            self.asm.cdq(wide);
            self.asm.idiv(wide, Rm::R(CX));
            self.asm.bind(done);
        } else {
            self.asm.mov_imm(DX, 0);
            self.asm.div(wide, Rm::R(CX));
        }
        self.asm.bind(zero);
        self.result(o.d(), AX, o.rc());
    }

    /// Shift right algebraic. CA is set if the value is negative and a 1 bit was shifted out.
    fn sra(&mut self, o: Op, wide: bool, amount: Option<u8>) {
        if wide {
            self.ld(AX, o.d());
        } else {
            self.asm.movsxd(AX, ctx(gpr(o.d())));
        }
        self.asm.mov(true, R8, Rm::R(AX));
        match amount {
            Some(n) => {
                let lost = if n == 0 { 0 } else { u64::MAX >> (64 - n as u32) };
                self.asm.mov_imm(DX, lost);
                self.asm.sar_imm(true, R8, n);
            }
            None => {
                // shifting by the width or more leaves only copies of the sign
                self.ld32(CX, o.b());
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), if wide { 0x7f } else { 0x3f });
                self.asm.mov_imm(DX, u64::MAX);
                self.asm.alu_imm(Alu::Cmp, false, Rm::R(CX), 0x3f);
                let big = self.asm.jcc(cc::A);
                self.asm.shl_cl(true, DX);
                self.asm.not(true, DX);
                let ok = self.asm.jmp();
                self.asm.bind(big);
                self.asm.mov_imm(CX, 0x3f);
                self.asm.bind(ok);
                self.asm.sar_cl(true, R8);
            }
        }
        // rdx holds a mask of the bits shifted out
        self.asm.alu(Alu::And, true, DX, Rm::R(AX));
        self.asm.sar_imm(true, AX, 63);
        self.asm.test(true, DX, AX);
        self.asm.setcc(cc::NE, ctx(XER_CA));
        self.result(o.a(), R8, o.rc());
    }

    fn compare(&mut self, o: Op, signed: bool, imm: Option<i32>) {
        let wide = o.0 >> 21 & 1 != 0;
        match imm {
            Some(i) => self.asm.alu_imm(Alu::Cmp, wide, ctx(gpr(o.a())), i),
            None => {
                self.asm.mov(wide, AX, ctx(gpr(o.a())));
                self.asm.alu(Alu::Cmp, wide, AX, ctx(gpr(o.b())));
            }
        }
        let (lt, gt) = if signed { (cc::L, cc::G) } else { (cc::B, cc::A) };
        self.set_cr(o.d() >> 2, lt, gt);
    }

    /// Calls the host if the compared values meet one of the TO conditions.
    fn trap(&mut self, o: Op, imm: Option<i32>, wide: bool) {
        let to = o.d();
        let mut hits = Vec::new();
        let mut skip = None;
        if to != 31 {
            self.asm.mov(wide, AX, ctx(gpr(o.a())));
            match imm {
                Some(i) => self.asm.alu_imm(Alu::Cmp, wide, Rm::R(AX), i),
                None => self.asm.alu(Alu::Cmp, wide, AX, ctx(gpr(o.b()))),
            }
            for (bit, c) in [(16, cc::L), (8, cc::G), (4, cc::E), (2, cc::B), (1, cc::A)] {
                if to & bit != 0 {
                    hits.push(self.asm.jcc(c));
                }
            }
            skip = Some(self.asm.jmp());
        }
        for h in hits {
            self.asm.bind(h);
        }
        self.set_pc();
        self.asm.mov(false, CX, Rm::R(AX));
        self.call_host(HOST_TRAP);
        if let Some(s) = skip {
            self.asm.bind(s);
        }
    }

    fn cr_logic(&mut self, o: Op, op: Alu, not_b: bool, not_out: bool) {
        let bit = |n: u32| ctx(CR + n as i32);
        self.asm.movzx8(AX, bit(o.b()));
        if not_b {
            self.asm.alu_imm(Alu::Xor, false, Rm::R(AX), 1);
        }
        self.asm.alu8(op, AX, bit(o.a()));
        if not_out {
            self.asm.alu_imm(Alu::Xor, false, Rm::R(AX), 1);
        }
        self.asm.store8(bit(o.d()), AX);
    }

    // --- branches ---

    /// Sets LR to the next instruction. Branches that link do this even if they are not taken.
    fn link(&mut self) {
        self.asm.mov_imm(AX, self.pc.wrapping_add(4) as u64);
        self.asm.store(true, ctx(LR), AX);
    }

    /// Calls guest code, with LR already set. The callee returns the address it wants to continue
    /// at in ecx. If that is not here, the guest unwound its stack, with longjmp or an exception.
    /// The target is in this very function if r1 is what it was at the call, since a function keeps
    /// r1 while it has calls open. Otherwise it is in one of the callers: pass it up.
    fn call(&mut self, call: impl FnOnce(&mut Asm)) {
        let next = self.pc.wrapping_add(4);
        let saved = Rm::M { base: SP, index: None, scale: 0, disp: 0x20 }; // above the callee's 20h bytes
        self.asm.framed(|a| {
            a.mov(false, AX, ctx(gpr(1)));
            a.store(false, saved, AX);
            call(a);
            a.alu_imm(Alu::Cmp, false, Rm::R(CX), next as i32);
            let here = a.jcc(cc::E);
            a.mov(false, AX, saved);
            a.alu(Alu::Cmp, false, AX, ctx(gpr(1)));
            let up = a.jcc(cc::NE);
            a.mov(false, CX, Rm::R(CX));
            let to = through_array(a);
            a.alu_imm(Alu::Add, true, Rm::R(SP), 0x28);
            a.jmp_rm(to);
            a.bind(up);
            a.alu_imm(Alu::Add, true, Rm::R(SP), 0x28);
            a.ret();
            a.bind(here);
        });
    }

    /// Skips to the returned labels unless the BO/BI condition holds.
    fn unless(&mut self, o: Op) -> Vec<Label> {
        let (bo, bi) = (o.d(), o.a());
        let mut skips = Vec::new();
        if bo & 4 == 0 {
            self.asm.mov(true, AX, ctx(CTR));
            self.asm.alu_imm(Alu::Sub, true, Rm::R(AX), 1);
            self.asm.store(true, ctx(CTR), AX);
            self.asm.test(false, AX, AX);
            skips.push(self.asm.jcc(if bo & 2 != 0 { cc::NE } else { cc::E }));
        }
        if bo & 16 == 0 {
            self.asm.cmp8_imm(ctx(CR + bi as i32), 0);
            skips.push(self.asm.jcc(if bo & 8 != 0 { cc::E } else { cc::NE }));
        }
        skips
    }

    fn branch(&mut self, target: u32, link: bool) {
        if link {
            self.call(|a| a.call_to(Target::Guest(target)));
        } else {
            self.asm.jmp_to(Target::Guest(target));
        }
    }

    fn branch_conditional(&mut self, o: Op) {
        let disp = o.disp14() as u32;
        let target = if o.0 & 2 != 0 { disp } else { self.pc.wrapping_add(disp) };
        let (bo, link) = (o.d(), o.rc());
        if !link && bo & 0x14 == 4 {
            // plain condition test
            self.asm.cmp8_imm(ctx(CR + o.a() as i32), 0);
            self.asm.jcc_to(if bo & 8 != 0 { cc::NE } else { cc::E }, Target::Guest(target));
            return;
        }
        if link {
            self.link();
        }
        let skips = self.unless(o);
        self.branch(target, link);
        for s in skips {
            self.asm.bind(s);
        }
    }

    /// bclr and bcctr
    fn branch_register(&mut self, o: Op, reg: i32) {
        self.asm.mov(false, CX, ctx(reg));
        if o.rc() {
            self.link();
        }
        let skips = self.unless(o);
        if o.rc() {
            self.call(|a| {
                let to = through_array(a);
                a.call_rm(to);
            });
        } else if reg == LR {
            self.asm.mov(true, DX, ctx(ARRAY));
            self.asm.ret();
        } else {
            let to = through_array(self.asm);
            self.asm.jmp_rm(to);
        }
        for s in skips {
            self.asm.bind(s);
        }
    }

    // --- decoding ---

    fn dispatch(&mut self, o: Op) -> Done {
        match o.0 >> 26 {
            op @ (32 | 36) if self.near.gpu => {
                self.ld32(CX, o.a());
                self.asm.alu_imm(Alu::Add, true, Rm::R(CX), o.simm());
                self.gpu_access(op == 32, o.d(), false);
            }
            1 => {
                self.set_pc();
                self.asm.mov_imm(DX, o.uimm() as u64);
                if self.near.returns {
                    // the host returns to LR itself
                    self.asm.jmp_host(HOST_SERVICE);
                } else {
                    self.call_host(HOST_SERVICE);
                }
            }
            2 => self.trap(o, Some(o.simm()), true),
            3 => self.trap(o, Some(o.simm()), false),
            7 => {
                self.asm.imul_imm(true, AX, ctx(gpr(o.a())), o.simm());
                self.st(o.d(), AX);
            }
            8 => {
                // subfic: CA = no borrow
                self.asm.alu_imm(Alu::Cmp, false, ctx(gpr(o.a())), o.simm());
                self.asm.setcc(cc::BE, ctx(XER_CA));
                self.asm.mov_imm(AX, o.simm() as i64 as u64);
                self.asm.alu(Alu::Sub, true, AX, ctx(gpr(o.a())));
                self.st(o.d(), AX);
            }
            10 => self.compare(o, false, Some(o.uimm() as i32)),
            11 => self.compare(o, true, Some(o.simm())),
            op @ (12 | 13) => {
                self.ld(AX, o.a());
                self.asm.mov(false, DX, Rm::R(AX));
                self.asm.alu_imm(Alu::Add, false, Rm::R(DX), o.simm());
                self.asm.setcc(cc::B, ctx(XER_CA));
                self.asm.alu_imm(Alu::Add, true, Rm::R(AX), o.simm());
                self.result(o.d(), AX, op == 13);
            }
            op @ (14 | 15) => {
                let imm = if op == 15 { o.simm() << 16 } else { o.simm() };
                if o.a() == 0 {
                    self.asm.store_imm(true, ctx(gpr(o.d())), imm);
                } else if o.a() == o.d() {
                    self.asm.alu_imm(Alu::Add, true, ctx(gpr(o.d())), imm);
                } else {
                    self.ld(AX, o.a());
                    self.asm.alu_imm(Alu::Add, true, Rm::R(AX), imm);
                    self.st(o.d(), AX);
                }
            }
            16 => self.branch_conditional(o),
            // sc, a call to the 360's hypervisor, always fails here with "not implemented". Microsoft's code calls
            // the emulator (slot 10h), but that stops for the calls xbdm.xex makes.
            17 if o.0 == 0x4400_0002 => self.asm.store_imm(true, ctx(gpr(3)), 0xc000_0002u32 as i32),
            18 => {
                let disp = (((o.0 & 0x03ff_fffc) << 6) as i32 >> 6) as u32;
                let target = if o.0 & 2 != 0 { disp } else { self.pc.wrapping_add(disp) };
                if o.rc() {
                    self.link();
                }
                self.branch(target, o.rc());
            }
            19 => return self.group19(o),
            20 | 21 | 23 => self.rotate32(o),
            24 => self.logic_imm(o, Alu::Or, o.uimm(), false),
            25 => self.logic_imm(o, Alu::Or, o.uimm() << 16, false),
            26 => self.logic_imm(o, Alu::Xor, o.uimm(), false),
            27 => self.logic_imm(o, Alu::Xor, o.uimm() << 16, false),
            28 => self.logic_imm(o, Alu::And, o.uimm(), true),
            29 => self.logic_imm(o, Alu::And, o.uimm() << 16, true),
            30 => return self.rotate64(o),
            31 => return self.group31(o),
            32 => return self.load_d(o, 4, false, o.simm(), false),
            33 => return self.load_d(o, 4, false, o.simm(), true),
            34 => return self.load_d(o, 1, false, o.simm(), false),
            35 => return self.load_d(o, 1, false, o.simm(), true),
            36 => return self.store_d(o, 4, o.simm(), false),
            37 => return self.store_d(o, 4, o.simm(), true),
            38 => return self.store_d(o, 1, o.simm(), false),
            39 => return self.store_d(o, 1, o.simm(), true),
            40 => return self.load_d(o, 2, false, o.simm(), false),
            41 => return self.load_d(o, 2, false, o.simm(), true),
            42 => return self.load_d(o, 2, true, o.simm(), false),
            43 => return self.load_d(o, 2, true, o.simm(), true),
            44 => return self.store_d(o, 2, o.simm(), false),
            45 => return self.store_d(o, 2, o.simm(), true),
            op @ 48..=55 => {
                let (store, single, update) = (op & 4 != 0, op & 2 == 0, op & 1 != 0);
                return self.float_memory(o, store, single, Some(o.simm()), update);
            }
            59 | 63 => return self.group_float(o),
            4..=6 => return self.vector(o.0),
            58 => match o.0 & 3 {
                0 => return self.load_d(o, 8, false, o.disp14(), false),
                1 => return self.load_d(o, 8, false, o.disp14(), true),
                2 => return self.load_d(o, 4, true, o.disp14(), false),
                _ => return Err(Unsupported),
            },
            62 => match o.0 & 3 {
                0 => return self.store_d(o, 8, o.disp14(), false),
                1 => return self.store_d(o, 8, o.disp14(), true),
                _ => return Err(Unsupported),
            },
            _ => return Err(Unsupported),
        }
        Ok(())
    }

    fn group19(&mut self, o: Op) -> Done {
        match o.xo() {
            0 => {
                self.asm.mov(false, AX, ctx(CR + (o.a() & !3) as i32));
                self.asm.store(false, ctx(CR + (o.d() & !3) as i32), AX);
            }
            16 => self.branch_register(o, LR),
            528 => self.branch_register(o, CTR),
            33 => self.cr_logic(o, Alu::Or, false, true),
            129 => self.cr_logic(o, Alu::And, true, false),
            193 => self.cr_logic(o, Alu::Xor, false, false),
            225 => self.cr_logic(o, Alu::And, false, true),
            257 => self.cr_logic(o, Alu::And, false, false),
            289 => self.cr_logic(o, Alu::Xor, false, true),
            417 => self.cr_logic(o, Alu::Or, true, false),
            449 => self.cr_logic(o, Alu::Or, false, false),
            150 => {} // isync
            _ => return Err(Unsupported),
        }
        Ok(())
    }

    /// rlwimi, rlwinm, rlwnm
    fn rotate32(&mut self, o: Op) {
        let m = mask32(o.0 >> 6 & 31, o.0 >> 1 & 31);
        self.ld32(AX, o.d());
        if o.0 >> 26 == 23 {
            self.ld32(CX, o.b());
            self.asm.rol_cl(false, AX);
        } else if o.b() != 0 {
            self.asm.rol_imm(false, AX, o.b() as u8);
        }
        // A mask that wraps also covers the upper half, where the rotated word is repeated.
        let wraps = o.0 >> 6 & 31 > o.0 >> 1 & 31;
        let m64 = if wraps { m as i32 as i64 as u64 } else { m as u64 };
        if wraps {
            self.asm.mov(false, DX, Rm::R(AX));
            self.asm.shl_imm(true, DX, 32);
            self.asm.alu(Alu::Or, true, AX, Rm::R(DX));
        }
        if m != u32::MAX {
            self.asm.alu_imm(Alu::And, wraps, Rm::R(AX), m as i32);
        }
        if o.0 >> 26 == 20 {
            self.asm.mov_imm(DX, !m64);
            self.asm.alu(Alu::And, true, DX, ctx(gpr(o.a())));
            self.asm.alu(Alu::Or, true, AX, Rm::R(DX));
        }
        self.result(o.a(), AX, o.rc());
    }

    /// rldicl, rldicr, rldic, rldimi, rldcl, rldcr
    fn rotate64(&mut self, o: Op) -> Done {
        let form = o.0 >> 2 & 7;
        let sh = o.b() | (o.0 >> 1 & 1) << 5;
        let m = (o.0 >> 6 & 31) | (o.0 >> 5 & 1) << 5;
        let mask = match form {
            0 => mask64(m, 63),
            1 => mask64(0, m),
            2 | 3 => mask64(m, 63 - sh),
            4 if o.0 & 2 == 0 => mask64(m, 63),
            4 => mask64(0, m),
            _ => return Err(Unsupported),
        };
        self.ld(AX, o.d());
        if form == 4 {
            self.ld32(CX, o.b());
            self.asm.rol_cl(true, AX);
        } else if sh != 0 {
            self.asm.rol_imm(true, AX, sh as u8);
        }
        if mask != u64::MAX {
            self.asm.mov_imm(DX, mask);
            self.asm.alu(Alu::And, true, AX, Rm::R(DX));
        }
        if form == 3 {
            self.asm.mov_imm(DX, !mask);
            self.asm.alu(Alu::And, true, DX, ctx(gpr(o.a())));
            self.asm.alu(Alu::Or, true, AX, Rm::R(DX));
        }
        self.result(o.a(), AX, o.rc());
        Ok(())
    }

    fn group31(&mut self, o: Op) -> Done {
        let rc = o.rc();
        match o.xo() {
            0 => self.compare(o, true, None),
            32 => self.compare(o, false, None),
            4 => self.trap(o, None, false),
            xo @ (23 | 151 | 534 | 662) if self.near.gpu => {
                self.ea_x(o);
                self.gpu_access(matches!(xo, 23 | 534), o.d(), matches!(xo, 534 | 662));
            }
            68 => self.trap(o, None, true),

            // add, addc, subf, subfc
            xo @ (266 | 10 | 40 | 8) => {
                let add = xo & 2 != 0;
                let (first, second) = if add { (o.a(), o.b()) } else { (o.b(), o.a()) };
                self.ld(AX, first);
                if xo == 10 {
                    self.asm.mov(false, DX, Rm::R(AX));
                    self.asm.alu(Alu::Add, false, DX, ctx(gpr(second)));
                    self.asm.setcc(cc::B, ctx(XER_CA));
                } else if xo == 8 {
                    self.asm.alu(Alu::Cmp, false, AX, ctx(gpr(second)));
                    self.asm.setcc(cc::AE, ctx(XER_CA));
                }
                self.asm.alu(if add { Alu::Add } else { Alu::Sub }, true, AX, ctx(gpr(second)));
                self.result(o.d(), AX, rc);
            }
            104 => {
                self.ld(AX, o.a());
                self.asm.neg(true, AX);
                self.result(o.d(), AX, rc);
            }
            138 => self.add_extended(o, false, None),
            202 => self.add_extended(o, false, Some(0)),
            234 => self.add_extended(o, false, Some(-1)),
            136 => self.add_extended(o, true, None),
            200 => self.add_extended(o, true, Some(0)),
            232 => self.add_extended(o, true, Some(-1)),
            xo @ (235 | 75) => {
                self.asm.movsxd(AX, ctx(gpr(o.a())));
                self.asm.movsxd(DX, ctx(gpr(o.b())));
                self.asm.imul(true, AX, Rm::R(DX));
                if xo == 75 {
                    self.asm.sar_imm(true, AX, 32);
                }
                self.result(o.d(), AX, rc);
            }
            11 => {
                self.ld32(AX, o.a());
                self.ld32(DX, o.b());
                self.asm.imul(true, AX, Rm::R(DX));
                self.asm.shr_imm(true, AX, 32);
                self.result(o.d(), AX, rc);
            }
            233 => {
                self.ld(AX, o.a());
                self.asm.imul(true, AX, ctx(gpr(o.b())));
                self.result(o.d(), AX, rc);
            }
            xo @ (9 | 73) => {
                self.ld(AX, o.a());
                if xo == 9 {
                    self.asm.mul(true, ctx(gpr(o.b())));
                } else {
                    self.asm.imul_wide(true, ctx(gpr(o.b())));
                }
                self.result(o.d(), DX, rc);
            }
            459 => self.divide(o, false, false),
            491 => self.divide(o, false, true),
            457 => self.divide(o, true, false),
            489 => self.divide(o, true, true),

            // logic
            28 => self.logic(o, Alu::And, false, false),
            60 => self.logic(o, Alu::And, true, false),
            124 => self.logic(o, Alu::Or, false, true),
            284 => self.logic(o, Alu::Xor, false, true),
            316 => self.logic(o, Alu::Xor, false, false),
            412 => self.logic(o, Alu::Or, true, false),
            444 => self.logic(o, Alu::Or, false, false),
            476 => self.logic(o, Alu::And, false, true),
            xo @ (954 | 922 | 986 | 26 | 58) => {
                let s = ctx(gpr(o.d()));
                match xo {
                    954 => self.asm.movsx8(AX, s),
                    922 => self.asm.movsx16(AX, s),
                    986 => self.asm.movsxd(AX, s),
                    _ => self.asm.lzcnt(xo == 58, AX, s),
                }
                self.result(o.a(), AX, rc);
            }

            // slw, srw: a 64-bit shift gives the right zero for amounts of 32 to 63
            xo @ (24 | 536) => {
                self.ld32(AX, o.d());
                self.ld32(CX, o.b());
                if xo == 24 {
                    self.asm.shl_cl(true, AX);
                    self.asm.mov(false, AX, Rm::R(AX));
                } else {
                    self.asm.shr_cl(true, AX);
                }
                self.result(o.a(), AX, rc);
            }
            // sld, srd: amounts of 64 to 127 give zero
            xo @ (27 | 539) => {
                self.ld32(CX, o.b());
                self.asm.mov_imm(AX, 0);
                self.asm.bt(false, Rm::R(CX), 6);
                let zero = self.asm.jcc(cc::B);
                self.ld(AX, o.d());
                if xo == 27 {
                    self.asm.shl_cl(true, AX);
                } else {
                    self.asm.shr_cl(true, AX);
                }
                self.asm.bind(zero);
                self.result(o.a(), AX, rc);
            }
            792 => self.sra(o, false, None),
            794 => self.sra(o, true, None),
            824 => self.sra(o, false, Some(o.b() as u8)),
            xo @ (826 | 827) => self.sra(o, true, Some((o.b() | (xo & 1) << 5) as u8)),

            // memory
            23 => return self.load_x(o, 4, false, false),
            55 => return self.load_x(o, 4, false, true),
            87 => return self.load_x(o, 1, false, false),
            119 => return self.load_x(o, 1, false, true),
            279 => return self.load_x(o, 2, false, false),
            311 => return self.load_x(o, 2, false, true),
            343 => return self.load_x(o, 2, true, false),
            375 => return self.load_x(o, 2, true, true),
            341 => return self.load_x(o, 4, true, false),
            373 => return self.load_x(o, 4, true, true),
            21 => return self.load_x(o, 8, false, false),
            53 => return self.load_x(o, 8, false, true),
            151 => return self.store_x(o, 4, false),
            183 => return self.store_x(o, 4, true),
            215 => return self.store_x(o, 1, false),
            247 => return self.store_x(o, 1, true),
            407 => return self.store_x(o, 2, false),
            439 => return self.store_x(o, 2, true),
            149 => return self.store_x(o, 8, false),
            181 => return self.store_x(o, 8, true),
            xo @ (534 | 532 | 790) => {
                self.ea_x(o);
                if xo == 790 {
                    self.asm.movzx16(AX, guest(CX, 0));
                } else {
                    self.asm.mov(xo == 532, AX, guest(CX, 0));
                }
                self.st(o.d(), AX);
            }
            xo @ (918 | 660) => {
                self.ea_x(o);
                self.ld(AX, o.d());
                if xo == 918 {
                    self.asm.store16(guest(CX, 0), AX);
                } else {
                    self.asm.store(true, guest(CX, 0), AX);
                }
            }
            662 => {
                self.ea_x(o);
                self.ld32(AX, o.d());
                self.asm.store(false, guest(CX, 0), AX);
            }
            20 => self.load_reserve(o, false),
            84 => self.load_reserve(o, true),
            150 if rc => self.store_conditional(o, false),
            214 if rc => self.store_conditional(o, true),
            1014 => {
                // dcbz and dcbz128 both clear a whole 128-byte cache line
                self.ea_x(o);
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), -128);
                for i in (0..128).step_by(8) {
                    self.asm.store_imm(true, guest(CX, i), 0);
                }
            }
            54 | 86 | 246 | 278 | 854 | 982 => {} // cache hints and eieio: x64 needs nothing
            598 => self.asm.barrier(),

            535 => return self.float_memory(o, false, true, None, false),
            567 => return self.float_memory(o, false, true, None, true),
            599 => return self.float_memory(o, false, false, None, false),
            631 => return self.float_memory(o, false, false, None, true),
            663 => return self.float_memory(o, true, true, None, false),
            695 => return self.float_memory(o, true, true, None, true),
            727 => return self.float_memory(o, true, false, None, false),
            759 => return self.float_memory(o, true, false, None, true),
            983 => self.store_float_word(o),
            xo if vmx::memory(xo).is_some() => self.vector_memory(o, vmx::memory(xo).unwrap(), o.d()),

            // special registers
            339 | 371 if matches!(o.spr(), 268 | 269) => {
                self.asm.time_base();
                if o.spr() == 269 {
                    self.asm.shr_imm(true, AX, 32);
                }
                self.st(o.d(), AX);
            }
            339 if o.spr() == 287 => {
                // the processor's version: the constant in Microsoft's translation of the kernel, at 8008ef60
                self.asm.mov_imm(AX, 0x0071_0800);
                self.st(o.d(), AX);
            }
            339 if o.spr() == 1 => {
                self.asm.movzx8(AX, ctx(XER_COUNT));
                for (bit, flag) in XER_BITS {
                    self.asm.movzx8(CX, ctx(flag));
                    self.asm.shl_imm(false, CX, bit);
                    self.asm.alu(Alu::Or, false, AX, Rm::R(CX));
                }
                self.st(o.d(), AX);
            }
            467 if o.spr() == 1 => {
                self.ld(AX, o.d());
                for (bit, flag) in XER_BITS {
                    self.asm.bt(false, Rm::R(AX), bit);
                    self.asm.setcc(cc::B, ctx(flag));
                }
                self.asm.alu_imm(Alu::And, false, Rm::R(AX), 0x7f);
                self.asm.store8(ctx(XER_COUNT), AX);
            }
            xo @ (339 | 467) => {
                let reg = match o.spr() {
                    8 => LR,
                    9 => CTR,
                    _ => return Err(Unsupported),
                };
                if xo == 339 {
                    self.asm.mov(true, AX, ctx(reg));
                    self.st(o.d(), AX);
                } else {
                    self.ld(AX, o.d());
                    self.asm.store(true, ctx(reg), AX);
                }
            }
            19 => {
                // mfcr: gather the 32 condition bytes into bits, eight at a time
                self.asm.mov_imm(DX, 0);
                self.asm.mov_imm(R8, 0x0102_0408_1020_4080);
                for i in 0..4 {
                    // each byte is 0 or 1; the multiply collects them in the top byte
                    self.asm.load_be(8, AX, ctx(CR + 8 * i));
                    self.asm.imul(true, AX, Rm::R(R8));
                    self.asm.shr_imm(true, AX, 56);
                    self.asm.shl_imm(false, DX, 8);
                    self.asm.alu(Alu::Or, false, DX, Rm::R(AX));
                }
                self.st(o.d(), DX);
            }
            144 => {
                let fields = o.0 >> 12 & 0xff;
                self.ld32(AX, o.d());
                for bit in (0..32).filter(|b| fields >> (7 - b / 4) & 1 != 0) {
                    self.asm.bt(false, Rm::R(AX), 31 - bit as u8);
                    self.asm.setcc(cc::B, ctx(CR + bit));
                }
            }
            83 => {
                self.asm.mov(true, AX, ctx(MSR));
                self.st(o.d(), AX);
            }
            178 if o.0 >> 16 & 1 != 0 => {
                // With L = 1 only EE and RI change. Guest code passes r13 (its processor block,
                // which has both bits clear) to turn interrupts off.
                self.asm.alu_imm(Alu::And, false, ctx(MSR), !0x8002);
                if o.d() != 13 {
                    self.ld32(AX, o.d());
                    self.asm.alu_imm(Alu::And, false, Rm::R(AX), 0x8002);
                    self.asm.alu(Alu::Or, false, AX, ctx(MSR));
                    self.asm.store(false, ctx(MSR), AX);
                }
            }
            _ => return Err(Unsupported),
        }
        Ok(())
    }
}

/// Runs single instructions, for the tests.
#[cfg(test)]
mod machine {
    use super::*;
    use crate::asm::Target;

    extern "system" {
        fn VirtualAlloc(addr: *mut std::ffi::c_void, size: usize, kind: u32, protect: u32) -> *mut std::ffi::c_void;
    }

    const BEFORE: usize = 0x80;
    const CODE: usize = 4096; // the constants come after the code

    #[repr(C, align(16))]
    pub struct Machine {
        context: [u8; 0xa80],
        code: *mut u8,
    }

    impl Default for Machine {
        fn default() -> Self {
            let code = unsafe { VirtualAlloc(std::ptr::null_mut(), 2 * CODE, 0x3000, 0x40) } as *mut u8;
            assert!(!code.is_null());
            let mut m = Self { context: [0; 0xa80], code };
            m.put(MXCSR, 0x1f80u32.to_le_bytes());
            m
        }
    }

    impl Machine {
        pub fn put<const N: usize>(&mut self, at: i32, v: [u8; N]) {
            self.context[(BEFORE as i32 + at) as usize..][..N].copy_from_slice(&v);
        }

        pub fn get<const N: usize>(&self, at: i32) -> [u8; N] {
            self.context[(BEFORE as i32 + at) as usize..][..N].try_into().unwrap()
        }

        /// Runs an instruction that does not access memory or branch.
        pub fn run(&mut self, word: u32) {
            let mut asm = Asm::default();
            assert!(Translator::new(&mut asm).instruction(0x8200_0000, word, Near::default()).is_ok(), "{word:08x}");
            asm.ret();
            for &(at, target) in &asm.relocs {
                let Target::Data(offset) = target else { panic!("{word:08x} refers to {target:?}") };
                let add = i32::from_le_bytes(asm.code[at..at + 4].try_into().unwrap());
                let rel = (CODE + offset as usize) as i32 - (at as i32 + 4) + add;
                asm.code[at..at + 4].copy_from_slice(&rel.to_le_bytes());
            }
            assert!(asm.code.len() <= CODE && asm.data.len() <= CODE);
            unsafe {
                self.code.copy_from_nonoverlapping(asm.code.as_ptr(), asm.code.len());
                self.code.add(CODE).copy_from_nonoverlapping(asm.data.as_ptr(), asm.data.len());
                std::arch::asm!(
                    "push rbx", "mov rbx, rcx", "sub rsp, 32", "call rdx",
                    "mov dword ptr [rsp], 0x1f80", "ldmxcsr [rsp]", "add rsp, 32", "pop rbx",
                    inout("rcx") self.context.as_mut_ptr().add(BEFORE) => _, inout("rdx") self.code => _,
                    clobber_abi("system"),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::machine::Machine;
    use super::*;

    #[test]
    fn masks() {
        assert_eq!(mask32(0, 31), u32::MAX);
        assert_eq!(mask32(24, 27), 0xf0);
        assert_eq!(mask32(31, 0), 0x8000_0001);
        assert_eq!(mask64(32, 63), 0xffff_ffff);
        assert_eq!(mask64(0, 15), 0xffff_0000_0000_0000);
    }

    /// Runs `div rD=3, rA=4, rB=5` and returns r3.
    fn run_divide(xo: u32, a: u64, b: u64) -> u64 {
        let mut machine = Machine::default();
        machine.put(gpr(4), a.to_le_bytes());
        machine.put(gpr(5), b.to_le_bytes());
        machine.run(31 << 26 | 3 << 21 | 4 << 16 | 5 << 11 | xo << 1);
        u64::from_le_bytes(machine.get(gpr(3)))
    }

    #[test]
    fn division_never_faults() {
        let (divwu, divw, divdu, divd) = (459, 491, 457, 489);
        for xo in [divwu, divw, divdu, divd] {
            assert_eq!(run_divide(xo, 7, 0), 0);
            assert_eq!(run_divide(xo, 42, 5), 8);
        }
        assert_eq!(run_divide(divw, 0x8000_0000, 0xffff_ffff) as u32, 0x8000_0000);
        assert_eq!(run_divide(divd, 1 << 63, u64::MAX), 1 << 63);
        assert_eq!(run_divide(divw, -42i64 as u64, 5) as u32, -8i32 as u32);
        assert_eq!(run_divide(divd, -42i64 as u64, 5), -8i64 as u64);
    }

    #[test]
    fn hypervisor_calls_fail() {
        let mut machine = Machine::default();
        machine.put(gpr(3), [0; 8]);
        machine.run(0x4400_0002);
        assert_eq!(i64::from_le_bytes(machine.get(gpr(3))), 0xc000_0002u32 as i32 as i64);
    }

    #[test]
    fn reads_the_processor_version() {
        let mut machine = Machine::default();
        machine.put(gpr(4), [0xff; 8]);
        machine.run(0x7c9f_42a6);
        assert_eq!(u64::from_le_bytes(machine.get(gpr(4))), 0x0071_0800);
    }

    #[test]
    fn moves_the_fixed_point_status() {
        let (mtxer_r3, mfxer_r4) = (0x7c61_03a6, 0x7c81_02a6);
        for value in [0x2000_0000u64, 0x8000_0000, 0xe000_0000, 0x4000_007f, 0x15, 0] {
            let mut machine = Machine::default();
            machine.put(gpr(3), value.to_le_bytes());
            machine.run(mtxer_r3);
            assert_eq!(machine.get(XER_SO), [value >> 31 & 1, value >> 30 & 1, value >> 29 & 1].map(|b| b as u8));
            machine.run(mfxer_r4);
            assert_eq!(u64::from_le_bytes(machine.get(gpr(4))), value);
        }
    }

    #[test]
    fn register_offsets_are_distinct() {
        let mut all: Vec<i32> = (0..32).map(gpr).collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 32);
        assert_eq!((gpr(12), gpr(13), gpr(27), gpr(28), gpr(31)), (0x58, 0x90, 0x100, 0x60, 0x78));
    }
}
