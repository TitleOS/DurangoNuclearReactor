//! Vector instructions: VMX and the Xbox 360's VMX128 forms.
//!
//! A vector register is held byte-reversed as a whole, so PowerPC element 0 is the host's highest
//! element, and element numbers count down on the host where they count up in the guest.

use super::*;
use crate::asm::sse::*;

/// Context offset of a vector register.
pub const fn vr(n: u32) -> i32 {
    match n {
        0..=62 => 0x200 + 16 * n as i32,
        63 => -0x80,
        64..=126 => 0x5f0 + 16 * (n as i32 - 64),
        _ => -0x70,
    }
}

/// What an instruction does with its operands.
#[derive(Clone, Copy, Debug)]
enum Action {
    /// D = A op B, on integers or bits
    Int(Sse),
    /// D = B op A
    Swapped(Sse),
    Or,
    Nor,
    /// As `Int`, with the top bit of each element of this size inverted in A, B and D.
    Biased(Sse, u8),
    /// Adds or subtracts unsigned words, limited to the range.
    AddWordsLimited,
    SubWordsLimited,
    /// The same for signed words; true = subtract
    SignedWordsLimited(bool),
    /// 1 where adding words carries, or where subtracting them does not borrow
    AddCarry,
    SubCarry,
    /// Average of words; true = signed
    AverageWords(bool),
    /// A > B for unsigned elements of this size
    AboveUnsigned(Sse, u8),
    /// Shift or rotate each element by its own amount: element size, host opcode /digit
    Shift(u8, u8),
    /// Shift the whole register; true = left
    ShiftBits(bool),
    ShiftBytes(bool),
    /// Packs the low halves of elements (2 or 4 bytes).
    PackLow(Sse, u8),
    /// Packs unsigned elements, limiting them to the range.
    PackLimited(Sse, u8),
    UnpackHigh(Sse),
    UnpackLow(Sse),
    Splat(u8),
    SplatImmediate(u8),

    /// D = A op B, on floats
    Float(Sse),
    /// Float comparison: predicate, operands swapped
    CompareFloat(u8, bool),
    CompareBounds,
    Estimate(Sse),
    /// Host rounding mode; whether Microsoft's code switches to vector mode first
    Round(u8, bool),
    Dot(u8),
    MultiplyAdd(Order, bool),
    Exp2,
    Log2,
    FromSigned,
    FromUnsigned,
    ToSigned,
    ToUnsigned,

    Select,
    Permute,
    ShiftDouble,
    PermuteWords,
    RotateInsert,
    PackD3d,
    UnpackD3d,
    ReadVscr,
    WriteVscr,
    Memory(Access),
}

/// The registers of a multiply-add, x * y + z or -(x * y - z), as x, y, z.
#[derive(Clone, Copy, Debug)]
enum Order {
    Acb,
    Abd,
    Adb,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Access {
    Load,
    LoadLeft,
    LoadRight,
    AlignLeft,
    AlignRight,
    Store,
    StoreElement(u8),
    StoreLeft,
    StoreRight,
}

use Access::*;
use Action::*;

/// The vector loads and stores of opcode 31.
pub fn memory(xo: u32) -> Option<Access> {
    Some(match xo {
        6 => AlignLeft,
        38 => AlignRight,
        // lvebx, lvehx and lvewx leave the other elements undefined, so load them all
        7 | 39 | 71 | 103 | 359 => Load,
        135 => StoreElement(1),
        167 => StoreElement(2),
        199 => StoreElement(4),
        231 | 487 => Store,
        519 | 775 => LoadLeft,
        551 | 807 => LoadRight,
        647 | 903 => StoreLeft,
        679 | 935 => StoreRight,
        _ => return None,
    })
}

type Row = (u32, &'static str, Action);

/// Opcode 4 with an 11-bit extended opcode.
const VMX: &[Row] = &[
    (0, "vaddubm", Int(PADDB)),
    (64, "vadduhm", Int(PADDW)),
    (128, "vadduwm", Int(PADDD)),
    (384, "vaddcuw", AddCarry),
    (512, "vaddubs", Int(PADDUSB)),
    (576, "vadduhs", Int(PADDUSW)),
    (640, "vadduws", AddWordsLimited),
    (768, "vaddsbs", Int(PADDSB)),
    (832, "vaddshs", Int(PADDSW)),
    (896, "vaddsws", SignedWordsLimited(false)),
    (1024, "vsububm", Int(PSUBB)),
    (1088, "vsubuhm", Int(PSUBW)),
    (1152, "vsubuwm", Int(PSUBD)),
    (1408, "vsubcuw", SubCarry),
    (1536, "vsububs", Int(PSUBUSB)),
    (1600, "vsubuhs", Int(PSUBUSW)),
    (1664, "vsubuws", SubWordsLimited),
    (1792, "vsubsbs", Int(PSUBSB)),
    (1856, "vsubshs", Int(PSUBSW)),
    (1920, "vsubsws", SignedWordsLimited(true)),
    (2, "vmaxub", Int(PMAXUB)),
    (66, "vmaxuh", Int(PMAXUW)),
    (130, "vmaxuw", Int(PMAXUD)),
    (258, "vmaxsb", Int(PMAXSB)),
    (322, "vmaxsh", Int(PMAXSW)),
    (386, "vmaxsw", Int(PMAXSD)),
    (514, "vminub", Int(PMINUB)),
    (578, "vminuh", Int(PMINUW)),
    (642, "vminuw", Int(PMINUD)),
    (770, "vminsb", Int(PMINSB)),
    (834, "vminsh", Int(PMINSW)),
    (898, "vminsw", Int(PMINSD)),
    (1026, "vavgub", Int(PAVGB)),
    (1090, "vavguh", Int(PAVGW)),
    (1154, "vavguw", AverageWords(false)),
    (1282, "vavgsb", Biased(PAVGB, 1)),
    (1346, "vavgsh", Biased(PAVGW, 2)),
    (1410, "vavgsw", AverageWords(true)),
    (4, "vrlb", Shift(1, 0)),
    (68, "vrlh", Shift(2, 0)),
    (132, "vrlw", Shift(4, 0)),
    (260, "vslb", Shift(1, 4)),
    (324, "vslh", Shift(2, 4)),
    (388, "vslw", Shift(4, 4)),
    (516, "vsrb", Shift(1, 5)),
    (580, "vsrh", Shift(2, 5)),
    (644, "vsrw", Shift(4, 5)),
    (772, "vsrab", Shift(1, 7)),
    (836, "vsrah", Shift(2, 7)),
    (900, "vsraw", Shift(4, 7)),
    (452, "vsl", ShiftBits(true)),
    (708, "vsr", ShiftBits(false)),
    (1036, "vslo", ShiftBytes(true)),
    (1100, "vsro", ShiftBytes(false)),
    (1028, "vand", Int(PAND)),
    (1092, "vandc", Swapped(PANDN)),
    (1156, "vor", Or),
    (1220, "vxor", Int(PXOR)),
    (1284, "vnor", Nor),
    (10, "vaddfp", Float(ADDPS)),
    (74, "vsubfp", Float(SUBPS)),
    (1034, "vmaxfp", Float(MAXPS)),
    (1098, "vminfp", Float(MINPS)),
    (266, "vrefp", Estimate(RCPPS)),
    (330, "vrsqrtefp", Estimate(RSQRTPS)),
    (394, "vexptefp", Exp2),
    (458, "vlogefp", Log2),
    (522, "vrfin", Round(0, false)),
    (586, "vrfiz", Round(3, false)),
    (650, "vrfip", Round(2, true)),
    (714, "vrfim", Round(1, true)),
    (778, "vcfux", FromUnsigned),
    (842, "vcfsx", FromSigned),
    (906, "vctuxs", ToUnsigned),
    (970, "vctsxs", ToSigned),
    (12, "vmrghb", Swapped(PUNPCKHBW)),
    (76, "vmrghh", Swapped(PUNPCKHWD)),
    (140, "vmrghw", Swapped(PUNPCKHDQ)),
    (268, "vmrglb", Swapped(PUNPCKLBW)),
    (332, "vmrglh", Swapped(PUNPCKLWD)),
    (396, "vmrglw", Swapped(PUNPCKLDQ)),
    (524, "vspltb", Splat(1)),
    (588, "vsplth", Splat(2)),
    (652, "vspltw", Splat(4)),
    (780, "vspltisb", SplatImmediate(1)),
    (844, "vspltish", SplatImmediate(2)),
    (908, "vspltisw", SplatImmediate(4)),
    (14, "vpkuhum", PackLow(PACKUSWB, 2)),
    (78, "vpkuwum", PackLow(PACKUSDW, 4)),
    (142, "vpkuhus", PackLimited(PACKUSWB, 2)),
    (206, "vpkuwus", PackLimited(PACKUSDW, 4)),
    (270, "vpkshus", Swapped(PACKUSWB)),
    (334, "vpkswus", Swapped(PACKUSDW)),
    (398, "vpkshss", Swapped(PACKSSWB)),
    (462, "vpkswss", Swapped(PACKSSDW)),
    (526, "vupkhsb", UnpackHigh(PMOVSXBW)),
    (590, "vupkhsh", UnpackHigh(PMOVSXWD)),
    (654, "vupklsb", UnpackLow(PMOVSXBW)),
    (718, "vupklsh", UnpackLow(PMOVSXWD)),
    (1540, "mfvscr", ReadVscr),
    (1604, "mtvscr", WriteVscr),
];

/// Opcode 4 comparisons, with a 10-bit extended opcode; the bit above it is Rc.
const COMPARE: &[Row] = &[
    (6, "vcmpequb", Int(PCMPEQB)),
    (70, "vcmpequh", Int(PCMPEQW)),
    (134, "vcmpequw", Int(PCMPEQD)),
    (198, "vcmpeqfp", CompareFloat(EQ, false)),
    (454, "vcmpgefp", CompareFloat(LE, true)),
    (518, "vcmpgtub", AboveUnsigned(PCMPGTB, 1)),
    (582, "vcmpgtuh", AboveUnsigned(PCMPGTW, 2)),
    (646, "vcmpgtuw", AboveUnsigned(PCMPGTD, 4)),
    (710, "vcmpgtfp", CompareFloat(LT, true)),
    (774, "vcmpgtsb", Int(PCMPGTB)),
    (838, "vcmpgtsh", Int(PCMPGTW)),
    (902, "vcmpgtsw", Int(PCMPGTD)),
    (966, "vcmpbfp", CompareBounds),
];

/// Opcode 4 with a 6-bit extended opcode and four registers.
const FOUR: &[Row] = &[
    (42, "vsel", Select),
    (43, "vperm", Permute),
    (44, "vsldoi", ShiftDouble),
    (46, "vmaddfp", MultiplyAdd(Order::Acb, false)),
    (47, "vnmsubfp", MultiplyAdd(Order::Acb, true)),
];

/// VMX128 loads and stores, opcode 4, under mask 7F1h.
const MEMORY128: &[Row] = &[
    (0x001, "lvsl128", Memory(AlignLeft)),
    (0x041, "lvsr128", Memory(AlignRight)),
    (0x081, "lvewx128", Memory(Load)),
    (0x0c1, "lvx128", Memory(Load)),
    (0x181, "stvewx128", Memory(StoreElement(4))),
    (0x1c1, "stvx128", Memory(Store)),
    (0x2c1, "lvxl128", Memory(Load)),
    (0x3c1, "stvxl128", Memory(Store)),
    (0x401, "lvlx128", Memory(LoadLeft)),
    (0x441, "lvrx128", Memory(LoadRight)),
    (0x501, "stvlx128", Memory(StoreLeft)),
    (0x541, "stvrx128", Memory(StoreRight)),
    (0x601, "lvlxl128", Memory(LoadLeft)),
    (0x641, "lvrxl128", Memory(LoadRight)),
    (0x701, "stvlxl128", Memory(StoreLeft)),
    (0x741, "stvrxl128", Memory(StoreRight)),
];

/// Opcode 5, under mask 3D0h.
const ARITHMETIC128: &[Row] = &[
    (0x010, "vaddfp128", Float(ADDPS)),
    (0x050, "vsubfp128", Float(SUBPS)),
    (0x090, "vmulfp128", Float(MULPS)),
    (0x0d0, "vmaddfp128", MultiplyAdd(Order::Abd, false)),
    (0x110, "vmaddcfp128", MultiplyAdd(Order::Adb, false)),
    (0x150, "vnmsubfp128", MultiplyAdd(Order::Abd, true)),
    (0x190, "vmsum3fp128", Dot(0xef)),
    (0x1d0, "vmsum4fp128", Dot(0xff)),
    (0x200, "vpkshss128", Swapped(PACKSSWB)),
    (0x210, "vand128", Int(PAND)),
    (0x240, "vpkshus128", Swapped(PACKUSWB)),
    (0x250, "vandc128", Swapped(PANDN)),
    (0x280, "vpkswss128", Swapped(PACKSSDW)),
    (0x290, "vnor128", Nor),
    (0x2c0, "vpkswus128", Swapped(PACKUSDW)),
    (0x2d0, "vor128", Or),
    (0x300, "vpkuhum128", PackLow(PACKUSWB, 2)),
    (0x310, "vxor128", Int(PXOR)),
    (0x340, "vpkuhus128", PackLimited(PACKUSWB, 2)),
    (0x350, "vsel128", Select),
    (0x380, "vpkuwum128", PackLow(PACKUSDW, 4)),
    (0x390, "vslo128", ShiftBytes(true)),
    (0x3c0, "vpkuwus128", PackLimited(PACKUSDW, 4)),
    (0x3d0, "vsro128", ShiftBytes(false)),
];

/// Opcode 6 with one source register, under mask 7F0h.
const UNARY128: &[Row] = &[
    (0x230, "vcfpsxws128", ToSigned),
    (0x270, "vcfpuxws128", ToUnsigned),
    (0x2b0, "vcsxwfp128", FromSigned),
    (0x2f0, "vcuxwfp128", FromUnsigned),
    (0x330, "vrfim128", Round(1, true)),
    (0x370, "vrfin128", Round(0, false)),
    (0x3b0, "vrfip128", Round(2, true)),
    (0x3f0, "vrfiz128", Round(3, false)),
    (0x630, "vrefp128", Estimate(RCPPS)),
    (0x670, "vrsqrtefp128", Estimate(RSQRTPS)),
    (0x6b0, "vexptefp128", Exp2),
    (0x6f0, "vlogefp128", Log2),
    (0x730, "vspltw128", Splat(4)),
    (0x770, "vspltisw128", SplatImmediate(4)),
    (0x7f0, "vupkd3d128", UnpackD3d),
    (0x380, "vupkhsb128", UnpackHigh(PMOVSXBW)),
    (0x3c0, "vupklsb128", UnpackLow(PMOVSXBW)),
    (0x7a0, "vupkhsh128", UnpackHigh(PMOVSXWD)),
    (0x7e0, "vupklsh128", UnpackLow(PMOVSXWD)),
];

/// Opcode 6, under mask 390h; bit 40h is Rc.
const COMPARE128: &[Row] = &[
    (0x000, "vcmpeqfp128", CompareFloat(EQ, false)),
    (0x080, "vcmpgefp128", CompareFloat(LE, true)),
    (0x100, "vcmpgtfp128", CompareFloat(LT, true)),
    (0x180, "vcmpbfp128", CompareBounds),
    (0x200, "vcmpequw128", Int(PCMPEQD)),
];

/// Opcode 6 with two source registers, under mask 3D0h.
const BINARY128: &[Row] = &[
    (0x050, "vrlw128", Shift(4, 0)),
    (0x0d0, "vslw128", Shift(4, 4)),
    (0x150, "vsraw128", Shift(4, 7)),
    (0x1d0, "vsrw128", Shift(4, 5)),
    (0x280, "vmaxfp128", Float(MAXPS)),
    (0x2c0, "vminfp128", Float(MINPS)),
    (0x300, "vmrghw128", Swapped(PUNPCKHDQ)),
    (0x340, "vmrglw128", Swapped(PUNPCKLDQ)),
];

/// A decoded vector instruction.
#[derive(Clone, Copy, Debug)]
pub struct Vector {
    pub name: &'static str,
    action: Action,
    d: u32,
    a: u32,
    b: u32,
    c: u32,
    /// The immediate in the place of A.
    imm: u32,
    /// Shift amount or rotation, from the bits from 40h up.
    extra: u32,
    /// Set cr6.
    rc: bool,
}

/// Decodes opcodes 4, 5 and 6.
pub fn decode(w: u32) -> Option<Vector> {
    let find = |table: &[Row], key: u32| table.iter().find(|r| r.0 == key).copied();
    let o = Op(w);
    let wide = |(_, name, action): Row| {
        let (d, a, b) = (o.d() | (w & 0xc) << 3, o.a() | w & 0x20 | (w & 0x400) >> 4, o.b() | (w & 3) << 5);
        Vector { name, action, d, a, b, c: d, imm: o.a(), extra: w >> 6 & 15, rc: false }
    };
    let classic = |(_, name, action): Row| {
        Vector { name, action, d: o.d(), a: o.a(), b: o.b(), c: o.c(), imm: o.a(), extra: w >> 6 & 15, rc: false }
    };
    match w >> 26 {
        4 => {
            if let Some(r) = find(MEMORY128, w & 0x7f1) {
                return Some(wide(r));
            }
            if w & 0x10 != 0 {
                return Some(wide((0, "vsldoi128", ShiftDouble)));
            }
            if w & 0x20 != 0 {
                return find(FOUR, w & 0x3f).map(classic);
            }
            if let Some(r) = find(VMX, w & 0x7ff) {
                return Some(classic(r));
            }
            find(COMPARE, w & 0x3ff).map(|r| Vector { rc: w & 0x400 != 0, ..classic(r) })
        }
        5 if w & 0x210 == 0 => Some(Vector { c: w >> 6 & 7, ..wide((0, "vperm128", Permute)) }),
        5 => find(ARITHMETIC128, w & 0x3d0).map(wide),
        6 if w & 0x630 == 0x210 => Some(Vector { imm: o.a() | (w >> 6 & 7) << 5, ..wide((0, "vpermwi128", PermuteWords)) }),
        6 if w & 0x730 == 0x610 => Some(Vector { extra: w >> 6 & 3, ..wide((0, "vpkd3d128", PackD3d)) }),
        6 if w & 0x730 == 0x710 => Some(Vector { extra: w >> 6 & 3, ..wide((0, "vrlimi128", RotateInsert)) }),
        6 => {
            if let Some(r) = find(UNARY128, w & 0x7f0) {
                return Some(wide(r));
            }
            if let Some(r) = find(COMPARE128, w & 0x390) {
                return Some(Vector { rc: w & 0x40 != 0, ..wide(r) });
            }
            find(BINARY128, w & 0x3d0).map(wide)
        }
        _ => None,
    }
}

/// 15 times 80h, then 15 down to 0, then 16 times 80h. Loaded at 15 - n, these are the shuffles of
/// lvlx and stvlx for an address n bytes into its block; at 31 - n, those of lvrx and stvrx.
fn partial_table() -> Vec<u8> {
    (0..47).map(|k| if (15..31).contains(&k) { 30 - k } else { 0x80 }).collect()
}

/// 16 times 80h, then 0 to 15, then 16 times 80h: byte shifts of a whole register.
fn slide_table() -> Vec<u8> {
    (0..48).map(|k| if (16..32).contains(&k) { k - 16 } else { 0x80 }).collect()
}

/// The top bit of each element.
fn top_bits(size: u8) -> u32 {
    match size {
        1 => 0x8080_8080,
        2 => 0x8000_8000,
        _ => 0x8000_0000,
    }
}

/// The pshufd order that moves words up by `n`, around the end.
fn rotation(n: u32) -> u8 {
    (0..4).fold(0, |order, i| order | (i + 4 - n as u8 & 3) << (2 * i))
}

/// An entry of a table whose address is in rdx.
fn entry(index: u8, disp: i32) -> Rm {
    Rm::M { base: DX, index: Some(index), scale: 0, disp }
}

impl Translator<'_> {
    fn ldv(&mut self, x: u8, n: u32) {
        self.asm.v1(MOVAPS, x, ctx(vr(n)));
    }

    fn stv(&mut self, n: u32, x: u8) {
        self.asm.v1(MOVAPS_STORE, x, ctx(vr(n)));
    }

    /// x = x op v, with the constant in all four words
    fn with_splat(&mut self, op: Sse, x: u8, v: u32) {
        let c = self.asm.splat32(v);
        self.asm.v(op, x, x, c);
    }

    fn with_float(&mut self, op: Sse, x: u8, v: f32) {
        self.with_splat(op, x, v.to_bits());
    }

    /// dst = v compared with x
    fn float_mask(&mut self, dst: u8, v: f32, predicate: u8, x: u8) {
        let c = self.asm.splat32(v.to_bits());
        self.asm.v1(MOVAPS, dst, c);
        self.asm.vi(CMPPS, dst, dst, Rm::R(x), predicate);
    }

    /// Multiplies or divides floats by 2^bits.
    fn scale(&mut self, x: u8, bits: u32, up: bool) {
        if bits != 0 {
            self.with_splat(MULPS, x, (if up { 127 + bits } else { 127 - bits }) << 23);
        }
    }

    /// Reverses the bytes: converts between memory and register order.
    fn reverse(&mut self, x: u8) {
        let order: Vec<u8> = (0..16).rev().collect();
        let order = self.asm.constant(&order);
        self.asm.v(PSHUFB, x, x, order);
    }

    /// Sets cr6 from a comparison result: lt = all elements true, eq = none.
    fn set_cr6(&mut self, x: u8) {
        self.asm.v1(PMOVMSKB, AX, Rm::R(x));
        self.asm.alu_imm(Alu::Cmp, false, Rm::R(AX), 0xffff);
        self.asm.setcc(cc::E, ctx(CR + 24));
        self.asm.test(false, AX, AX);
        self.asm.setcc(cc::E, ctx(CR + 26));
        self.asm.store_imm8(ctx(CR + 25), 0);
        self.asm.store_imm8(ctx(CR + 27), 0);
    }

    pub(super) fn vector_memory(&mut self, o: Op, access: Access, d: u32) {
        self.ea_x(o);
        match access {
            Load => {
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), -16);
                self.asm.v1(MOVAPS, 0, guest(CX, 0));
                self.reverse(0);
                self.stv(d, 0);
            }
            Store => {
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), -16);
                self.ldv(0, d);
                self.reverse(0);
                self.asm.v1(MOVAPS_STORE, 0, guest(CX, 0));
            }
            StoreElement(size) => {
                // the address picks the element; the register holds them last to first
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), -(size as i32));
                self.asm.mov(false, AX, Rm::R(CX));
                self.asm.alu_imm(Alu::And, false, Rm::R(AX), 15);
                self.asm.alu_imm(Alu::Xor, false, Rm::R(AX), 16 - size as i32);
                let element = Rm::M { base: BX, index: Some(AX), scale: 0, disp: vr(d) };
                match size {
                    1 => self.asm.movzx8(AX, element),
                    2 => self.asm.movzx16(AX, element),
                    _ => self.asm.mov(false, AX, element),
                }
                if size == 1 {
                    self.asm.store8(guest(CX, 0), AX);
                } else {
                    self.asm.store_be(size, guest(CX, 0), AX);
                }
            }
            AlignLeft | AlignRight => {
                // 16 of the bytes 31 down to 0, from position 16 - n or n
                let table: Vec<u8> = (0..32).rev().collect();
                let table = self.asm.constant(&table);
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), 15);
                if access == AlignLeft {
                    self.asm.alu_imm(Alu::Xor, false, Rm::R(CX), 15);
                }
                self.asm.lea(DX, table);
                self.asm.v1(MOVUPS, 0, entry(CX, (access == AlignLeft) as i32));
                self.stv(d, 0);
            }
            LoadLeft | LoadRight | StoreLeft | StoreRight => {
                let right = matches!(access, LoadRight | StoreRight);
                let store = matches!(access, StoreLeft | StoreRight);
                let table = self.asm.constant(&partial_table());
                self.asm.mov(false, AX, Rm::R(CX));
                if right && !store {
                    self.asm.v(PXOR, 0, 0, Rm::R(0));
                }
                self.asm.alu_imm(Alu::And, false, Rm::R(AX), 15);
                // the part to the left of an aligned address is empty: leave memory alone
                let empty = right.then(|| self.asm.jcc(cc::E));
                self.asm.alu_imm(Alu::Xor, false, Rm::R(AX), 15);
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), -16);
                self.asm.lea(DX, table);
                self.asm.v1(MOVUPS, 1, entry(AX, if right { 16 } else { 0 }));
                if store {
                    self.ldv(0, d);
                    self.asm.v(PSHUFB, 0, 0, Rm::R(1));
                    self.asm.blendv(0, 0, guest(CX, 0), 1);
                    self.asm.v1(MOVAPS_STORE, 0, guest(CX, 0));
                } else {
                    self.asm.v1(MOVAPS, 0, guest(CX, 0));
                    self.asm.v(PSHUFB, 0, 0, Rm::R(1));
                }
                if let Some(l) = empty {
                    self.asm.bind(l);
                }
                if !store {
                    self.stv(d, 0);
                }
            }
        }
    }

    /// Opcodes 4, 5 and 6. Leaves the result in xmm0 and stores it at the end.
    pub(super) fn vector(&mut self, w: u32) -> Done {
        let v = decode(w).ok_or(Unsupported)?;
        let (d, a, b, c) = (v.d, v.a, v.b, v.c);
        let (ra, rb) = (ctx(vr(a)), ctx(vr(b)));
        if matches!(
            v.action,
            Float(_) | CompareFloat(..) | CompareBounds | Estimate(_) | Dot(_) | MultiplyAdd(..) | Exp2 | Log2 | ToSigned
                | ToUnsigned | PackD3d | Round(_, true)
        ) {
            self.float_mode(true);
        }
        match v.action {
            Or if a == b => self.ldv(0, a),
            Or => {
                self.ldv(0, a);
                self.asm.v(POR, 0, 0, rb);
            }
            Int(op) | Float(op) => {
                self.ldv(0, a);
                self.asm.v(op, 0, 0, rb);
            }
            Swapped(op) => {
                self.ldv(0, b);
                self.asm.v(op, 0, 0, ra);
            }
            Nor => {
                self.ldv(0, a);
                self.asm.v(POR, 0, 0, rb);
                self.with_splat(PXOR, 0, u32::MAX);
            }
            Biased(op, size) | AboveUnsigned(op, size) => {
                self.ldv(0, a);
                self.with_splat(PXOR, 0, top_bits(size));
                self.ldv(1, b);
                self.with_splat(PXOR, 1, top_bits(size));
                self.asm.v(op, 0, 0, Rm::R(1));
                if matches!(v.action, Biased(..)) {
                    self.with_splat(PXOR, 0, top_bits(size));
                }
            }
            AddWordsLimited => {
                // a + min(!a, b)
                self.ldv(0, a);
                self.asm.v1(MOVAPS, 1, Rm::R(0));
                self.with_splat(PXOR, 1, u32::MAX);
                self.asm.v(PMINUD, 1, 1, rb);
                self.asm.v(PADDD, 0, 0, Rm::R(1));
            }
            SubWordsLimited => {
                // a - min(a, b)
                self.ldv(0, a);
                self.asm.v(PMINUD, 1, 0, rb);
                self.asm.v(PSUBD, 0, 0, Rm::R(1));
            }
            SignedWordsLimited(subtract) => {
                // The result overflows if its sign differs from that of a, and the signs of a and b
                // are the same (add) or not (subtract). Then take the limit on a's side.
                self.ldv(0, a);
                self.ldv(1, b);
                self.asm.v(if subtract { PSUBD } else { PADDD }, 2, 0, Rm::R(1));
                self.asm.v(PXOR, 1, 1, Rm::R(0));
                self.asm.v(PXOR, 3, 0, Rm::R(2));
                if subtract {
                    self.asm.v(PAND, 1, 1, Rm::R(3));
                } else {
                    self.asm.v(PANDN, 1, 1, Rm::R(3));
                }
                self.asm.vshift(SRAD, 0, 0, 31);
                self.with_splat(PXOR, 0, 0x7fff_ffff);
                self.asm.vshift(SRAD, 1, 1, 31);
                self.asm.blendv(0, 2, Rm::R(0), 1);
            }
            AddCarry | SubCarry => {
                // a + b carries if b > !a; a - b borrows if b > a
                self.ldv(1, a);
                if matches!(v.action, AddCarry) {
                    self.with_splat(PXOR, 1, u32::MAX);
                }
                // b > x, unsigned, is max(b, x) != x
                self.asm.v(PMAXUD, 0, 1, rb);
                self.asm.v(PCMPEQD, 0, 0, Rm::R(1));
                if matches!(v.action, AddCarry) {
                    self.with_splat(PADDD, 0, 1); // -1 or 0 becomes 0 or 1
                } else {
                    self.asm.vshift(SRLD, 0, 0, 31);
                }
            }
            AverageWords(signed) => {
                // rounded up: (a | b) - ((a ^ b) >> 1)
                self.ldv(0, a);
                self.asm.v(PXOR, 1, 0, rb);
                self.asm.v(POR, 0, 0, rb);
                self.asm.vshift(if signed { SRAD } else { SRLD }, 1, 1, 1);
                self.asm.v(PSUBD, 0, 0, Rm::R(1));
            }
            Shift(size, digit) => {
                self.shift_elements(size, digit, &v);
                return Ok(());
            }
            ShiftBits(left) => {
                // Shift both halves, and also the value moved down by one word: that has the bits
                // that cross from one half to the other.
                self.ldv(0, b);
                self.asm.vshift(SLLQ, 0, 0, 61);
                self.asm.vshift(SRLQ, 0, 0, 61);
                self.ldv(2, a);
                self.asm.vshift(SRLDQ, 1, 2, 4);
                let op = if left { PSLLQ } else { PSRLQ };
                self.asm.v(op, 1, 1, Rm::R(0));
                self.asm.v(op, 0, 2, Rm::R(0));
                self.asm.vi(INSERTPS, 0, 0, Rm::R(1), if left { 0x60 } else { 0x10 });
            }
            ShiftBytes(left) => {
                // the amount is in bits 3 to 6 of the last byte
                let table = self.asm.constant(&slide_table());
                self.asm.mov(false, AX, rb);
                self.asm.shr_imm(false, AX, 3);
                self.asm.alu_imm(Alu::And, false, Rm::R(AX), 15);
                if left {
                    self.asm.alu_imm(Alu::Xor, false, Rm::R(AX), 15);
                }
                self.asm.lea(DX, table);
                self.asm.v1(MOVUPS, 1, entry(AX, if left { 1 } else { 16 }));
                self.ldv(0, a);
                self.asm.v(PSHUFB, 0, 0, Rm::R(1));
            }
            PackLow(op, size) | PackLimited(op, size) => {
                let limit = match (v.action, size) {
                    (PackLow(..), _) => PAND,
                    (_, 2) => PMINUW,
                    _ => PMINUD,
                };
                let max = if size == 2 { 0x00ff_00ff } else { 0xffff };
                self.ldv(0, b);
                self.with_splat(limit, 0, max);
                self.ldv(1, a);
                self.with_splat(limit, 1, max);
                self.asm.v(op, 0, 0, Rm::R(1));
            }
            UnpackHigh(op) => self.asm.v1(op, 0, ctx(vr(b) + 8)),
            UnpackLow(op) => self.asm.v1(op, 0, rb),
            Splat(4) => self.asm.v1i(PSHUFD, 0, rb, (3 - (v.imm as u8 & 3)) * 0x55),
            Splat(size) => {
                let first = 16 - size - size * (v.imm as u8 & (16 / size - 1));
                let order: Vec<u8> = (0..16).map(|i| first + i % size).collect();
                let order = self.asm.constant(&order);
                self.ldv(0, b);
                self.asm.v(PSHUFB, 0, 0, order);
            }
            SplatImmediate(size) => {
                let i = (v.imm << 27) as i32 >> 27;
                let word = match size {
                    1 => i as u8 as u32 * 0x0101_0101,
                    2 => i as u16 as u32 * 0x0001_0001,
                    _ => i as u32,
                };
                let word = self.asm.splat32(word);
                self.asm.v1(MOVAPS, 0, word);
            }

            CompareFloat(predicate, swap) => {
                let (first, second) = if swap { (b, ra) } else { (a, rb) };
                self.ldv(0, first);
                self.asm.vi(CMPPS, 0, 0, second, predicate);
            }
            CompareBounds => {
                // the top bit is set where not A <= B, the next one where not -B <= A
                let sign = self.asm.splat32(0x8000_0000);
                self.asm.v1(MOVAPS, 2, sign);
                self.ldv(0, a);
                self.asm.vi(CMPPS, 0, 0, rb, LE);
                self.asm.v(PANDN, 0, 0, Rm::R(2));
                self.asm.v(PXOR, 1, 2, rb);
                self.asm.vi(CMPPS, 1, 1, ra, LE);
                self.asm.v(PANDN, 1, 1, Rm::R(2));
                self.asm.vshift(SRLD, 1, 1, 1);
                self.asm.v(POR, 0, 0, Rm::R(1));
            }
            Estimate(op) => self.asm.v1(op, 0, rb),
            Round(mode, _) => self.asm.v1i(ROUNDPS, 0, rb, 8 | mode),
            Dot(lanes) => {
                self.ldv(0, a);
                self.asm.vi(DPPS, 0, 0, rb, lanes);
            }
            MultiplyAdd(order, negate) => {
                // in double precision, rounded to single once at the end
                let (x, y, z) = match order {
                    Order::Acb => (a, c, b),
                    Order::Abd => (a, b, d),
                    Order::Adb => (a, d, b),
                };
                for (reg, n) in [(0, x), (1, z), (2, y)] {
                    self.asm.v256(PS2PD, reg, 0, ctx(vr(n)));
                }
                self.asm.v256(MULPD, 0, 0, Rm::R(2));
                self.asm.v256(if negate { SUBPD } else { ADDPD }, 0, 0, Rm::R(1));
                self.asm.v256(PD2PS, 0, 0, Rm::R(0));
                if negate {
                    self.with_splat(PXOR, 0, 0x8000_0000);
                }
            }
            Exp2 => self.exp2(b),
            Log2 => self.log2(b),
            FromSigned => {
                self.asm.v1(DQ2PS, 0, rb);
                self.scale(0, v.imm, false);
            }
            FromUnsigned => {
                // the two halves convert exactly, and the sum rounds once
                self.ldv(1, b);
                self.asm.vshift(SRLD, 0, 1, 16);
                self.asm.v1(DQ2PS, 0, Rm::R(0));
                self.with_float(MULPS, 0, 65536.0);
                self.with_splat(PAND, 1, 0xffff);
                self.asm.v1(DQ2PS, 1, Rm::R(1));
                self.asm.v(ADDPS, 0, 0, Rm::R(1));
                self.scale(0, v.imm, false);
            }
            ToSigned => {
                // The host gives 80000000h for what is out of range: turn that round for large
                // values, and make a NaN zero.
                self.ldv(1, b);
                self.scale(1, v.imm, true);
                self.asm.v1(PS2DQ_TRUNC, 0, Rm::R(1));
                self.float_mask(2, 2147483648.0, LE, 1);
                self.asm.v(PXOR, 0, 0, Rm::R(2));
                self.asm.vi(CMPPS, 1, 1, Rm::R(1), ORD);
                self.asm.v(PAND, 0, 0, Rm::R(1));
            }
            ToUnsigned => {
                // above 2^31, convert the part above it and put the top bit back
                self.ldv(1, b);
                self.scale(1, v.imm, true);
                self.float_mask(2, 2147483648.0, LT, 1);
                self.asm.vshift(SLLD, 3, 2, 31);
                self.with_float(PAND, 2, 2147483648.0);
                self.asm.v(SUBPS, 0, 1, Rm::R(2));
                self.asm.v1(PS2DQ_TRUNC, 0, Rm::R(0));
                self.asm.v(POR, 0, 0, Rm::R(3));
                self.float_mask(2, 0.0, LE, 1);
                self.asm.v(PAND, 0, 0, Rm::R(2));
                // Microsoft's code uses < here and gives 80000000h for exactly 2^32
                self.float_mask(2, 4294967296.0, LE, 1);
                self.asm.v(POR, 0, 0, Rm::R(2));
            }

            Select => {
                self.ldv(0, c);
                self.asm.v(PAND, 1, 0, rb);
                self.asm.v(PANDN, 0, 0, ra);
                self.asm.v(POR, 0, 0, Rm::R(1));
            }
            Permute => {
                // element numbers count down on the host; bit 4 picks B over A
                self.ldv(1, c);
                let low = self.asm.splat8(15);
                self.asm.v(PANDN, 2, 1, low);
                self.ldv(0, a);
                self.asm.v(PSHUFB, 0, 0, Rm::R(2));
                if a != b {
                    self.ldv(3, b);
                    self.asm.v(PSHUFB, 3, 3, Rm::R(2));
                    self.asm.vshift(SLLD, 1, 1, 3);
                    self.asm.blendv(0, 0, Rm::R(3), 1);
                }
            }
            ShiftDouble => {
                self.ldv(0, a);
                self.asm.vi(PALIGNR, 0, 0, rb, 16 - v.extra as u8);
            }
            PermuteWords => self.asm.v1i(PSHUFD, 0, rb, !v.imm as u8),
            RotateInsert => {
                self.asm.v1i(PSHUFD, 1, rb, rotation(v.extra));
                self.ldv(0, d);
                self.asm.vi(BLENDPS, 0, 0, Rm::R(1), v.imm as u8 & 15);
            }
            PackD3d => self.pack_d3d(&v)?,
            UnpackD3d => self.unpack_d3d(&v)?,
            ReadVscr => self.asm.v1(MOVD, 0, ctx(VSCR)),
            WriteVscr => {
                self.asm.mov(false, AX, rb);
                self.asm.alu_imm(Alu::And, false, Rm::R(AX), 0x10001);
                self.asm.store(false, ctx(VSCR), AX);
                return Ok(());
            }
            Memory(access) => {
                self.vector_memory(Op(w), access, d);
                return Ok(());
            }
        }
        self.stv(d, 0);
        if v.rc {
            if matches!(v.action, CompareBounds) {
                // only the top bit of each byte counts: bring in the second bit
                self.asm.vshift(SLLD, 1, 0, 1);
                self.asm.v(POR, 0, 0, Rm::R(1));
            }
            self.set_cr6(0);
        }
        Ok(())
    }

    /// Shifts or rotates one element at a time: AVX has no shift with separate amounts.
    fn shift_elements(&mut self, size: u8, digit: u8, v: &Vector) {
        for i in (0..16).step_by(size as usize) {
            let [to, from, amount] = [v.d, v.a, v.b].map(|n| ctx(vr(n) + i));
            self.asm.movzx8(CX, amount);
            match size {
                1 => self.asm.movzx8(AX, from),
                2 => self.asm.movzx16(AX, from),
                _ => self.asm.mov(false, AX, from),
            }
            if size < 4 {
                self.asm.alu_imm(Alu::And, false, Rm::R(CX), 8 * size as i32 - 1);
            }
            self.asm.shift_cl(size, digit, AX);
            match size {
                1 => self.asm.store8(to, AX),
                2 => self.asm.store16(to, AX),
                _ => self.asm.store(false, to, AX),
            }
        }
    }

    /// xmm0 = 2^b, as e^(b ln 2): the whole part goes into the exponent, the rest through a
    /// rational approximation, the one in the Cephes library.
    fn exp2(&mut self, b: u32) {
        self.asm.v1(PS2DQ, 3, ctx(vr(b)));
        self.ldv(4, b);
        self.with_float(MULPS, 4, std::f32::consts::LN_2);
        // take off the whole part, with ln 2 in two pieces to keep the rest exact
        self.asm.v1(DQ2PS, 0, Rm::R(3));
        self.asm.v1(MOVAPS, 1, Rm::R(0));
        self.with_float(MULPS, 1, 0.693359375);
        self.with_splat(MULPS, 0, 0xb95e_8083); // -2.12194442e-4
        self.asm.v(SUBPS, 1, 4, Rm::R(1));
        self.asm.v(SUBPS, 1, 1, Rm::R(0));
        // e^r / 2 = 1/2 + p / (q - p)
        self.asm.v(MULPS, 2, 1, Rm::R(1));
        self.asm.v1(MOVAPS, 0, Rm::R(2));
        self.with_splat(MULPS, 0, 0x3b88_5308); // 4.16028872e-3
        self.with_float(ADDPS, 0, 0.25);
        self.asm.v(MULPS, 0, 0, Rm::R(1));
        self.with_splat(MULPS, 2, 0x3d4c_bf5b); // 4.99871783e-2
        self.with_float(ADDPS, 2, 0.5);
        self.asm.v(SUBPS, 2, 2, Rm::R(0));
        self.asm.v(DIVPS, 0, 0, Rm::R(2));
        self.with_float(ADDPS, 0, 0.5);
        self.with_splat(PADDD, 3, 1);
        self.asm.vshift(SLLD, 3, 3, 23);
        self.asm.v(PADDD, 0, 0, Rm::R(3));
        // too large gives infinity, too small zero, a NaN itself
        self.float_mask(1, f32::from_bits(0x42b1_7217), LT, 4);
        let infinity = self.asm.splat32(f32::INFINITY.to_bits());
        self.asm.blendv(0, 0, infinity, 1);
        self.float_mask(1, f32::from_bits(0xc2ae_ac50), LE, 4);
        self.asm.v(PAND, 0, 0, Rm::R(1));
        self.asm.vi(CMPPS, 1, 4, Rm::R(4), UNORD);
        self.asm.blendv(0, 0, Rm::R(4), 1);
    }

    /// xmm0 = log2(b): the exponent plus a polynomial in the mantissa, with the coefficients
    /// DirectXMath uses. Denormals count as zero, as they do on the 360 in this mode.
    fn log2(&mut self, b: u32) {
        const COEFFICIENTS: [f32; 8] = [-0.010578, 0.057148, -0.145700, 0.248590, -0.350295, 0.479384, -0.721242, 1.442693];
        self.ldv(4, b);
        self.asm.v1(MOVAPS, 1, Rm::R(4));
        self.with_splat(PAND, 1, 0x007f_ffff);
        self.with_float(POR, 1, 1.0);
        self.with_float(SUBPS, 1, 1.0);
        let first = self.asm.splat32(COEFFICIENTS[0].to_bits());
        self.asm.v1(MOVAPS, 0, first);
        for c in &COEFFICIENTS[1..] {
            self.asm.v(MULPS, 0, 0, Rm::R(1));
            self.with_float(ADDPS, 0, *c);
        }
        self.asm.v(MULPS, 0, 0, Rm::R(1));
        self.asm.vshift(SRLD, 2, 4, 23);
        self.with_splat(PSUBD, 2, 127);
        self.asm.v1(DQ2PS, 2, Rm::R(2));
        self.asm.v(ADDPS, 0, 0, Rm::R(2));
        for (predicate, limit, result) in [
            (EQ, f32::INFINITY, 0x7f80_0000),
            (LT, 0.0, 0xffc0_0000),
            (EQ, 0.0, 0xff80_0000),
            (UNORD, 0.0, 0x7fc0_0000),
        ] {
            let limit = self.asm.splat32(limit.to_bits());
            self.asm.vi(CMPPS, 1, 4, limit, predicate);
            let result = self.asm.splat32(result);
            self.asm.blendv(0, 0, result, 1);
        }
    }

    /// Converts floats to a Direct3D vertex format and inserts the result into D. Only the formats
    /// that Microsoft's translations here contain are done.
    fn pack_d3d(&mut self, v: &Vector) -> Done {
        let (format, size, shift) = (v.imm >> 2, v.imm & 3, v.extra);
        let words = match size {
            1 => 1,
            2 | 3 if shift < 3 => 2,
            _ => return Err(Unsupported),
        };
        self.ldv(1, v.b);
        match format {
            0 => {
                // D3DCOLOR: 3.0 + n / 2^22 has the byte n in its low bits; a NaN gives 0
                let low = self.asm.splat32(3f32.to_bits());
                self.asm.vi(CMPPS, 2, 1, low, LT);
                self.float_mask(3, f32::from_bits(0x4040_00ff), LT, 1);
                self.asm.vi(CMPPS, 4, 1, Rm::R(1), ORD);
                self.asm.v(POR, 0, 1, Rm::R(3));
                self.asm.v(PANDN, 0, 2, Rm::R(0));
                self.asm.v(PAND, 0, 0, Rm::R(4));
                let order = self.asm.constant(&[&[4, 8, 12, 0][..], &[0x80; 12]].concat());
                self.asm.v(PSHUFB, 0, 0, order);
                self.asm.v(POR, 2, 2, Rm::R(3));
                self.asm.v1(MOVMSKPS, AX, Rm::R(2));
                self.asm.test(false, AX, AX);
                let inside = self.asm.jcc(cc::E);
                self.asm.alu_imm(Alu::Or, false, ctx(VSCR), 1); // a value was limited
                self.asm.bind(inside);
            }
            3 | 5 => {
                // half floats, without infinities: cut the mantissa, limit the exponent
                self.asm.vshift(SRLD, 0, 1, 13);
                self.asm.v1(MOVAPS, 2, Rm::R(1));
                self.with_splat(PAND, 2, 0x7f80_0000);
                let small = self.asm.splat32(0x3880_0000);
                self.asm.v1(MOVAPS, 3, small);
                self.asm.v(PCMPGTD, 3, 3, Rm::R(2));
                self.with_splat(PCMPGTD, 2, 0x4780_0000);
                self.asm.v(PANDN, 0, 3, Rm::R(0));
                self.asm.v(POR, 0, 0, Rm::R(2));
                self.with_splat(PAND, 0, 0x3fff);
                self.asm.vshift(SRLD, 1, 1, 16);
                self.with_splat(PAND, 1, 0xc000);
                self.asm.v(POR, 0, 0, Rm::R(1));
                let z = 0x80;
                let order = if format == 3 { [8, 9, 12, 13, z, z, z, z] } else { [0, 1, 4, 5, 8, 9, 12, 13] };
                let order = self.asm.constant(&[order, [z; 8]].concat());
                self.asm.v(PSHUFB, 0, 0, order);
            }
            _ => return Err(Unsupported),
        }
        self.asm.v1i(PSHUFD, 0, Rm::R(0), rotation(shift));
        self.ldv(1, v.d);
        self.asm.vi(BLENDPS, 0, 1, Rm::R(0), ((1 << words) - 1) << shift);
        Ok(())
    }

    fn unpack_d3d(&mut self, v: &Vector) -> Done {
        match v.imm >> 2 {
            0 => {
                // D3DCOLOR: each byte n becomes 1.0 + n / 2^23
                let z = 0x80;
                let order = self.asm.constant(&[3, z, z, z, 0, z, z, z, 1, z, z, z, 2, z, z, z]);
                self.ldv(0, v.b);
                self.asm.v(PSHUFB, 0, 0, order);
                self.with_float(POR, 0, 1.0);
            }
            1 => {
                // two shorts n become 3.0 + n / 2^22, then 0.0 and 1.0; -32768 gives a NaN
                self.asm.v1(PMOVSXWD, 0, ctx(vr(v.b)));
                self.asm.vshift(SLLDQ, 0, 0, 8);
                self.asm.v1(MOVAPS, 1, Rm::R(0));
                self.with_splat(PCMPEQD, 1, 0xffff_8000);
                let base = self.asm.constant(&[1f32, 0.0, 3.0, 3.0].map(f32::to_le_bytes).concat());
                self.asm.v(PADDD, 0, 0, base);
                let nan = self.asm.splat32(0x7fc0_0000);
                self.asm.blendv(0, 0, nan, 1);
            }
            format @ (3 | 5) => {
                // half floats, where exponent 0 means zero and 31 is not special
                self.asm.v1(PMOVZXWD, 2, ctx(vr(v.b)));
                self.asm.v1(MOVAPS, 1, Rm::R(2));
                self.with_splat(PAND, 1, 0x7c00);
                self.with_splat(PCMPEQD, 1, 0);
                self.asm.v1(MOVAPS, 0, Rm::R(2));
                self.with_splat(PAND, 0, 0x7fff);
                self.with_splat(PADDD, 0, 0x1c000);
                self.asm.vshift(SLLD, 0, 0, 13);
                self.asm.v(PANDN, 0, 1, Rm::R(0));
                self.with_splat(PAND, 2, 0x8000);
                self.asm.vshift(SLLD, 2, 2, 16);
                self.asm.v(POR, 0, 0, Rm::R(2));
                if format == 3 {
                    // only two, then 0.0 and 1.0
                    self.asm.vshift(SLLDQ, 0, 0, 8);
                    let rest = self.asm.constant(&[1f32, 0.0, 0.0, 0.0].map(f32::to_le_bytes).concat());
                    self.asm.v(POR, 0, 0, rest);
                }
            }
            _ => return Err(Unsupported),
        }
        Ok(())
    }
}
