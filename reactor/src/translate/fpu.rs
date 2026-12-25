//! Floating point instructions.
//!
//! Registers always hold doubles. Microsoft's code rounds the way shown here, so a multiply-add is
//! a separate multiply and add, not a fused one.

use super::*;

/// Context offset of a floating point register.
pub const fn fpr(n: u32) -> i32 {
    match n {
        0 => -0x60,
        1 => -0x58,
        2..=12 => 0x108 + 8 * (n as i32 - 2),
        13 => -0x50,
        14..=30 => 0x160 + 8 * (n as i32 - 14),
        _ => -0x48,
    }
}

const SIGN: u64 = 1 << 63;
/// Flush denormal results and inputs to zero. Vector code runs with both, scalar code with neither.
const FLUSH: i32 = 0x8040;

/// MXCSR exception flags and the FPSCR bits (as shift counts) that stand for them: invalid,
/// overflow, underflow, zero divide, inexact.
const FLAGS: [(u8, u8); 5] = [(0, 29), (3, 28), (4, 27), (2, 26), (5, 25)];
/// Maps the rounding field of MXCSR to that of FPSCR and back, two bits per entry.
const ROUNDING: u64 = 0x6c;

impl Translator<'_> {
    /// Switches the host's MXCSR between scalar and vector mode if needed. Uses rcx.
    pub(super) fn float_mode(&mut self, vector: bool) {
        self.asm.mov(false, CX, ctx(MXCSR));
        if vector {
            self.asm.alu_imm(Alu::Or, false, Rm::R(CX), FLUSH);
        } else {
            self.asm.alu_imm(Alu::And, false, Rm::R(CX), !FLUSH);
        }
        self.asm.alu(Alu::Cmp, false, CX, ctx(MXCSR));
        let same = self.asm.jcc(cc::E);
        self.asm.store(false, ctx(MXCSR), CX);
        self.asm.ldmxcsr(ctx(MXCSR));
        self.asm.bind(same);
    }

    fn ldf(&mut self, x: u8, n: u32) {
        self.asm.v1(sse::MOVSD, x, ctx(fpr(n)));
    }

    fn stf(&mut self, n: u32, x: u8) {
        self.asm.v1(sse::MOVSD_STORE, x, ctx(fpr(n)));
    }

    fn double(&mut self, bits: u64) -> Rm {
        self.asm.constant(&bits.to_le_bytes())
    }

    /// Stores the double in `x`, rounded to single precision first if `single`.
    fn finish(&mut self, d: u32, x: u8, single: bool) {
        if single {
            self.asm.v(sse::SD2SS, x, x, Rm::R(x));
            self.asm.v(sse::SS2SD, x, x, Rm::R(x));
        }
        self.stf(d, x);
    }

    /// Loads and stores. `o.d()` is the floating point register; `disp` is None for rA + rB.
    pub(super) fn float_memory(&mut self, o: Op, store: bool, single: bool, disp: Option<i32>, update: bool) -> Done {
        if update && o.a() == 0 {
            return Err(Unsupported);
        }
        self.float_mode(false);
        let mut ea = guest(CX, 0);
        match disp {
            None => self.ea_x(o),
            Some(i) if !update => ea = self.ea_d(o.a(), i),
            Some(i) => {
                self.ld32(CX, o.a());
                self.asm.alu_imm(Alu::Add, false, Rm::R(CX), i);
            }
        }
        let reg = ctx(fpr(o.d()));
        match (store, single) {
            (false, true) => {
                self.asm.load_be(4, AX, ea);
                self.asm.v1(sse::MOVD, 0, Rm::R(AX));
                self.asm.v(sse::SS2SD, 0, 0, Rm::R(0));
                self.stf(o.d(), 0);
            }
            (false, false) => {
                self.asm.load_be(8, AX, ea);
                self.asm.store(true, reg, AX);
            }
            (true, true) => {
                self.asm.v(sse::SD2SS, 0, 0, reg);
                self.asm.v1(sse::MOVD_TO_GPR, 0, Rm::R(AX));
                self.asm.store_be(4, ea, AX);
            }
            (true, false) => {
                self.asm.mov(true, AX, reg);
                self.asm.store_be(8, ea, AX);
            }
        }
        if update {
            self.asm.store(false, ctx(gpr(o.a())), CX);
        }
        Ok(())
    }

    /// stfiwx: stores the low word of the register as it is.
    pub(super) fn store_float_word(&mut self, o: Op) {
        self.float_mode(false);
        self.ea_x(o);
        self.asm.mov(false, AX, ctx(fpr(o.d())));
        self.asm.store_be(4, guest(CX, 0), AX);
    }

    /// Two-operand arithmetic. Single precision rounds both operands first.
    fn arithmetic(&mut self, op: u8, d: u32, a: u32, b: u32, single: bool) {
        if single {
            self.asm.v(sse::SD2SS, 0, 0, ctx(fpr(a)));
            self.asm.v(sse::SD2SS, 1, 1, ctx(fpr(b)));
            self.asm.v(Sse(2, 1, op), 0, 0, Rm::R(1));
            self.asm.v(sse::SS2SD, 0, 0, Rm::R(0));
        } else {
            self.ldf(0, a);
            self.asm.v(Sse(3, 1, op), 0, 0, ctx(fpr(b)));
        }
        self.stf(d, 0);
    }

    /// fmadd, fmsub, fnmadd, fnmsub: A * C +- B, negated or not.
    fn multiply_add(&mut self, o: Op, subtract: bool, negate: bool, single: bool) {
        self.ldf(0, o.a());
        self.asm.v(Sse(3, 1, sse::MUL), 0, 0, ctx(fpr(o.c())));
        self.asm.v(Sse(3, 1, if subtract { sse::SUB } else { sse::ADD }), 0, 0, ctx(fpr(o.b())));
        if negate {
            // -0.0 - x, which unlike a sign flip leaves a NaN alone
            let zero = self.double(SIGN);
            self.asm.v1(sse::MOVSD, 1, zero);
            self.asm.v(Sse(3, 1, sse::SUB), 0, 1, Rm::R(0));
        }
        self.finish(o.d(), 0, single);
    }

    fn compare_float(&mut self, o: Op) {
        let f = CR + (o.d() & !3) as i32;
        self.ldf(0, o.a());
        self.asm.v1(sse::UCOMISD, 0, ctx(fpr(o.b())));
        // an unordered result sets the below, equal and parity flags together
        self.asm.setcc(cc::P, ctx(f + 3));
        self.asm.setcc(cc::A, ctx(f + 1));
        self.asm.setcc(cc::B, Rm::R(AX));
        self.asm.setcc(cc::E, Rm::R(CX));
        self.asm.alu8(Alu::Xor, AX, ctx(f + 3));
        self.asm.alu8(Alu::Xor, CX, ctx(f + 3));
        self.asm.store8(ctx(f), AX);
        self.asm.store8(ctx(f + 2), CX);
    }

    /// fctiw, fctiwz, fctid, fctidz. The host gives the most negative integer for anything out of
    /// range; adding -1 turns that into the most positive one for large inputs.
    fn to_integer(&mut self, o: Op, wide: bool, truncate: bool) {
        let limit = self.double(if wide { 0x43e0 << 48 } else { 0x41e0 << 48 });
        self.asm.v1(sse::MOVSD, 0, limit);
        self.asm.vi(sse::CMPSD, 0, 0, ctx(fpr(o.b())), sse::LE);
        self.asm.v1w(sse::MOVD_TO_GPR, 0, Rm::R(DX));
        let op = if truncate { sse::SD2SI_TRUNC } else { sse::SD2SI };
        if wide {
            self.asm.v1w(op, AX, ctx(fpr(o.b())));
            self.asm.alu(Alu::Add, true, AX, Rm::R(DX));
        } else {
            self.asm.v1(op, AX, ctx(fpr(o.b())));
            self.asm.alu(Alu::Add, false, AX, Rm::R(DX));
            self.asm.movsxd(AX, Rm::R(AX));
        }
        self.asm.store(true, ctx(fpr(o.d())), AX);
    }

    /// mffs: collects the host's exception flags and rounding mode into FPSCR.
    fn read_fpscr(&mut self, d: u32) {
        self.asm.stmxcsr(ctx(MXCSR));
        self.asm.mov(false, CX, ctx(MXCSR));
        self.asm.mov_imm(DX, 0);
        for (from, to) in FLAGS {
            self.asm.mov(false, AX, Rm::R(CX));
            self.asm.alu_imm(Alu::And, false, Rm::R(AX), 1 << from);
            self.asm.shl_imm(false, AX, to - from);
            self.asm.alu(Alu::Or, false, DX, Rm::R(AX));
        }
        self.asm.test(false, DX, DX);
        let none = self.asm.jcc(cc::E);
        self.asm.alu_imm(Alu::Or, false, Rm::R(DX), i32::MIN); // FX: any exception
        self.asm.bind(none);
        self.asm.alu_imm(Alu::And, false, Rm::R(CX), 0x6000);
        self.asm.shr_imm(false, CX, 12);
        self.asm.mov_imm(AX, ROUNDING);
        self.asm.shr_cl(false, AX);
        self.asm.alu_imm(Alu::And, false, Rm::R(AX), 3);
        self.asm.alu(Alu::Or, false, DX, Rm::R(AX));
        self.asm.mov(false, AX, ctx(FPSCR));
        self.asm.alu_imm(Alu::And, false, Rm::R(AX), 0x01ff_fffc);
        self.asm.alu(Alu::Or, false, AX, Rm::R(DX));
        self.asm.store(false, ctx(FPSCR), AX);
        self.asm.store(true, ctx(fpr(d)), AX);
    }

    /// mtfsf: replaces the chosen fields of FPSCR and passes flags and rounding mode to the host.
    fn write_fpscr(&mut self, o: Op) {
        let fields = o.0 >> 17 & 0xff;
        let mask = (0..8).filter(|f| fields >> f & 1 != 0).fold(0u32, |m, f| m | 0xf << (4 * f));
        self.asm.mov(false, DX, ctx(fpr(o.b())));
        if mask != u32::MAX {
            self.asm.alu_imm(Alu::And, false, Rm::R(DX), mask as i32);
            self.asm.mov(false, AX, ctx(FPSCR));
            self.asm.alu_imm(Alu::And, false, Rm::R(AX), !mask as i32);
            self.asm.alu(Alu::Or, false, DX, Rm::R(AX));
        }
        self.asm.store(false, ctx(FPSCR), DX);
        self.asm.mov(false, CX, Rm::R(DX));
        self.asm.alu_imm(Alu::And, false, Rm::R(CX), 3);
        self.asm.alu(Alu::Add, false, CX, Rm::R(CX));
        self.asm.mov_imm(AX, ROUNDING);
        self.asm.shr_cl(false, AX);
        self.asm.alu_imm(Alu::And, false, Rm::R(AX), 3);
        self.asm.shl_imm(false, AX, 13);
        for (to, from) in FLAGS {
            self.asm.mov(false, CX, Rm::R(DX));
            self.asm.alu_imm(Alu::And, false, Rm::R(CX), 1 << from);
            self.asm.shr_imm(false, CX, from - to);
            self.asm.alu(Alu::Or, false, AX, Rm::R(CX));
        }
        self.asm.alu_imm(Alu::And, false, ctx(MXCSR), !0x603f);
        self.asm.alu(Alu::Or, false, AX, ctx(MXCSR));
        self.asm.store(false, ctx(MXCSR), AX);
        self.asm.ldmxcsr(ctx(MXCSR));
    }

    /// Opcodes 59 (single precision) and 63. The forms that also set cr1 are not translated.
    pub(super) fn group_float(&mut self, o: Op) -> Done {
        if o.rc() {
            return Err(Unsupported);
        }
        let single = o.0 >> 26 == 59;
        let xo = o.xo();
        if !single && matches!(xo, 583 | 711) {
            if xo == 583 {
                self.read_fpscr(o.d());
            } else {
                self.write_fpscr(o);
            }
            return Ok(());
        }
        self.float_mode(false);
        match xo & 31 {
            18 => self.arithmetic(sse::DIV, o.d(), o.a(), o.b(), single),
            20 => self.arithmetic(sse::SUB, o.d(), o.a(), o.b(), single),
            21 => self.arithmetic(sse::ADD, o.d(), o.a(), o.b(), single),
            25 => self.arithmetic(sse::MUL, o.d(), o.a(), o.c(), single),
            22 => {
                if single {
                    self.asm.v(sse::SD2SS, 0, 0, ctx(fpr(o.b())));
                    self.asm.v(Sse(2, 1, sse::SQRT), 0, 0, Rm::R(0));
                    self.asm.v(sse::SS2SD, 0, 0, Rm::R(0));
                } else {
                    self.asm.v(Sse(3, 1, sse::SQRT), 0, 0, ctx(fpr(o.b())));
                }
                self.stf(o.d(), 0);
            }
            // fres and frsqrte: the exact value is a valid estimate
            24 if single => {
                let one = self.double(1f64.to_bits());
                self.asm.v1(sse::MOVSD, 0, one);
                self.asm.v(Sse(3, 1, sse::DIV), 0, 0, ctx(fpr(o.b())));
                self.finish(o.d(), 0, true);
            }
            26 if !single => {
                let one = self.double(1f64.to_bits());
                self.asm.v(Sse(3, 1, sse::SQRT), 1, 1, ctx(fpr(o.b())));
                self.asm.v1(sse::MOVSD, 0, one);
                self.asm.v(Sse(3, 1, sse::DIV), 0, 0, Rm::R(1));
                self.stf(o.d(), 0);
            }
            28 => self.multiply_add(o, true, false, single),
            29 => self.multiply_add(o, false, false, single),
            30 => self.multiply_add(o, true, true, single),
            31 => self.multiply_add(o, false, true, single),
            23 if !single => {
                // fsel: C if A >= 0, else B (also for a NaN)
                self.asm.v(sse::PXOR, 0, 0, Rm::R(0));
                self.asm.vi(sse::CMPSD, 0, 0, ctx(fpr(o.a())), sse::LE);
                self.ldf(1, o.b());
                self.ldf(2, o.c());
                self.asm.blendv(0, 1, Rm::R(2), 0);
                self.stf(o.d(), 0);
            }
            _ if single => return Err(Unsupported),
            _ => match xo {
                0 | 32 => self.compare_float(o),
                12 => {
                    self.asm.v(sse::SD2SS, 0, 0, ctx(fpr(o.b())));
                    self.asm.v(sse::SS2SD, 0, 0, Rm::R(0));
                    self.stf(o.d(), 0);
                }
                14 => self.to_integer(o, false, false),
                15 => self.to_integer(o, false, true),
                814 => self.to_integer(o, true, false),
                815 => self.to_integer(o, true, true),
                846 => {
                    self.asm.v(sse::PXOR, 0, 0, Rm::R(0));
                    self.asm.vex_wide(sse::SI2SD, 0, 0, ctx(fpr(o.b())));
                    self.stf(o.d(), 0);
                }
                40 | 72 | 136 | 264 => {
                    self.asm.mov(true, AX, ctx(fpr(o.b())));
                    if xo != 72 {
                        self.asm.mov_imm(DX, if xo == 264 { !SIGN } else { SIGN });
                        let op = match xo {
                            40 => Alu::Xor,
                            136 => Alu::Or,
                            _ => Alu::And,
                        };
                        self.asm.alu(op, true, AX, Rm::R(DX));
                    }
                    self.asm.store(true, ctx(fpr(o.d())), AX);
                }
                _ => return Err(Unsupported),
            },
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::machine::Machine;
    use super::*;

    const A: u32 = 4;
    const B: u32 = 14;
    const C: u32 = 31;
    const D: u32 = 13;

    /// Runs `op.xo D, A, B, C` and returns the bits of D.
    fn run(op: u32, xo: u32, a: f64, b: f64, c: f64) -> u64 {
        let mut m = Machine::default();
        for (n, v) in [(A, a), (B, b), (C, c)] {
            m.put(fpr(n), v.to_bits().to_le_bytes());
        }
        // only the forms with C have a five-bit code
        let c = if matches!(xo, 23..=26 | 28..=31) { C } else { 0 };
        m.run(op << 26 | D << 21 | A << 16 | B << 11 | c << 6 | xo << 1);
        u64::from_le_bytes(m.get(fpr(D)))
    }

    #[test]
    fn arithmetic() {
        let values = [0.0, -0.0, 1.0, -1.5, 3.1415926535, 1e10, -7.25e-12, 123456789.125];
        for a in values {
            for b in values {
                for c in values {
                    let single = |x: f64| x as f32 as f64;
                    let cases: [(u32, u32, f64); 14] = [
                        (63, 18, a / b),
                        (63, 20, a - b),
                        (63, 21, a + b),
                        (63, 25, a * c),
                        (63, 28, a * c - b),
                        (63, 29, a * c + b),
                        (63, 30, -(a * c - b)),
                        (63, 31, -(a * c + b)),
                        (59, 28, single(a * c - b)),
                        (59, 29, single(a * c + b)),
                        (59, 30, single(-(a * c - b))),
                        (59, 31, single(-(a * c + b))),
                        (63, 23, if a >= 0.0 { c } else { b }),
                        (63, 12, single(b)),
                    ];
                    for (op, xo, expected) in cases {
                        let got = f64::from_bits(run(op, xo, a, b, c));
                        assert!(got == expected || got.is_nan() && expected.is_nan(), "{op}.{xo} of {a}, {b}, {c}: {got}, not {expected}");
                    }
                }
            }
        }
    }

    #[test]
    fn one_operand() {
        let nan = f64::NAN;
        for b in [0.25, 1.0, 2.5, 3.5, 1e9, 7e-3] {
            let one = |op, xo, b| f64::from_bits(run(op, xo, nan, b, nan));
            assert_eq!(one(59, 24, b), (1.0 / b) as f32 as f64);
            assert_eq!(one(59, 24, -b), (-1.0 / b) as f32 as f64);
            assert_eq!(one(63, 26, b), 1.0 / b.sqrt());
            assert_eq!(one(63, 22, b), b.sqrt());
            assert_eq!((one(63, 136, b), one(63, 136, -b)), (-b, -b));
            assert_eq!((one(63, 264, b), one(63, 264, -b)), (b, b));
            assert_eq!((one(63, 40, b), one(63, 72, b)), (-b, b));
        }
        assert_eq!(f64::from_bits(run(59, 24, nan, 0.0, nan)), f64::INFINITY);
        assert_eq!(f64::from_bits(run(63, 26, nan, 0.0, nan)), f64::INFINITY);
    }

    #[test]
    fn to_integers() {
        for b in [0f64, 0.5, 1.5, 2.5, -2.5, -0.75, 2147483647.0, 2147483648.0, -2147483648.0, 1e12, -1e12, 1e30, -1e30] {
            let (near, cut) = (b.round_ties_even(), b.trunc());
            assert_eq!(run(63, 14, 0.0, b, 0.0) as i32, near as i32, "fctiw {b}");
            assert_eq!(run(63, 15, 0.0, b, 0.0) as i32, cut as i32, "fctiwz {b}");
            assert_eq!(run(63, 814, 0.0, b, 0.0) as i64, near as i64, "fctid {b}");
            assert_eq!(run(63, 815, 0.0, b, 0.0) as i64, cut as i64, "fctidz {b}");
        }
        assert_eq!(run(63, 15, 0.0, f64::NAN, 0.0) as u32, 0x8000_0000);
    }

    #[test]
    fn comparisons() {
        for (a, b, expected) in [(1.0, 2.0, [1, 0, 0, 0]), (2.0, 1.0, [0, 1, 0, 0]), (0.0, -0.0, [0, 0, 1, 0]), (f64::NAN, 1.0, [0, 0, 0, 1])] {
            for xo in [0, 32] {
                let mut m = Machine::default();
                m.put(fpr(A), f64::to_bits(a).to_le_bytes());
                m.put(fpr(B), f64::to_bits(b).to_le_bytes());
                m.run(63 << 26 | 5 << 23 | A << 16 | B << 11 | xo << 1);
                assert_eq!(m.get::<4>(CR + 20), expected, "{a} and {b}");
            }
        }
    }
}
