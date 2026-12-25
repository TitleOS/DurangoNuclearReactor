//! Compares our translation of each instruction with Microsoft's `_no` DLL, which has a separately
//! enterable piece of code for every guest instruction.
//!
//! Both versions start from the same random guest registers and memory. Every place control can
//! go afterwards holds a breakpoint, so a vectored exception handler sees how each run ends. Guest
//! memory is filled in page by page as it is touched, with contents that depend only on the address.
//!
//! Our code is either translated on the spot, or comes from a DLL that `dll::build` wrote. That one
//! is loaded and initialised as `Emu.exe` would do it.

use crate::asm::{Asm, Target};
use crate::pe::{GuestImage, TranslatedDll};
use crate::translate::{self, fpu::fpr, vmx, Near, Translator};
use std::path::Path;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::c_void;
use std::ptr::{addr_of, addr_of_mut, null_mut};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const CTX_BEFORE: usize = 0x80; // the context block starts this far below rbx
const CTX_SIZE: usize = 0xa80;
const PAGE: usize = 0x1000;
const GUEST_MARGIN: usize = 0x10_0000; // displacements can leave the 4 GB on either side
const GUEST_SIZE: usize = (1 << 32) + 2 * GUEST_MARGIN;
const ARRAY_SIZE: usize = 1 << 33;
const OURS_SIZE: usize = 0x10000;
/// Our constant pool starts here in our code block.
const OURS_DATA: usize = 0xc000;
const HOST_SLOTS: usize = 10;
const MAX_BLOCK: u32 = 160;

/// Where our code finds the time base multiplier and start, after the host callback pointers.
const TIME: (u64, u64) = (0x12345, 0x1234_5678);
const TIME_SCALE: usize = 0x78;
const TIME_START: usize = 0x80;

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_DECOMMIT: u32 = 0x4000;
const PAGE_READWRITE: u32 = 4;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;

const ACCESS_VIOLATION: u32 = 0xc000_0005;
const BREAKPOINT: u32 = 0x8000_0003;

#[link(name = "kernel32")]
extern "system" {
    fn VirtualAlloc(addr: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, size: usize, protect: u32, old: *mut u32) -> i32;
    fn LoadLibraryW(path: *const u16) -> usize;
    fn RtlLookupFunctionEntry(pc: usize, base: *mut usize, history: *mut c_void) -> *mut c_void;
    fn RtlVirtualUnwind(
        kind: u32, base: usize, pc: usize, entry: *mut c_void, context: *mut Unwound, data: *mut usize,
        frame: *mut usize, saved: *mut c_void,
    ) -> usize;
    fn GetProcAddress(dll: usize, name: *const u8) -> usize;
    fn VirtualFree(addr: *mut c_void, size: usize, kind: u32) -> i32;
    fn AddVectoredExceptionHandler(first: u32, f: extern "system" fn(*mut Pointers) -> i32) -> *mut c_void;
}

#[repr(C)]
struct Record {
    code: u32,
    flags: u32,
    next: *mut Record,
    address: usize,
    count: u32,
    info: [usize; 15],
}

/// The start of the x64 CONTEXT structure, up to rip.
#[repr(C)]
struct Context {
    home: [u64; 6],
    flags: u32,
    mxcsr: u32,
    segs: [u16; 6],
    eflags: u32,
    dr: [u64; 6],
    rax: u64,
    rcx: u64,
    rdx: u64,
    rbx: u64,
    rsp: u64,
    rbp: u64,
    rsi: u64,
    rdi: u64,
    r: [u64; 8],
    rip: u64,
}

#[repr(C)]
struct Pointers {
    record: *mut Record,
    context: *mut Context,
}

/// Room for a whole CONTEXT.
#[repr(C, align(16))]
struct Unwound {
    start: Context,
    rest: [u8; 1232 - size_of::<Context>()],
}

/// Whether Windows finds its way out of the call site that the code at `pc` returns to, given the
/// stack pointer after that return. Each of ours has 28h bytes of stack and the return address.
unsafe fn unwinds(pc: usize, rsp: u64) -> bool {
    let (mut base, mut data, mut frame) = (0, 0, 0);
    let entry = RtlLookupFunctionEntry(pc, &mut base, null_mut());
    if entry.is_null() {
        return false;
    }
    let mut c: Unwound = std::mem::zeroed();
    (c.start.flags, c.start.rip, c.start.rsp) = (0x10_000b, pc as u64, rsp);
    RtlVirtualUnwind(0, base, pc, entry, &mut c, &mut data, &mut frame, null_mut());
    c.start.rsp == rsp + 0x30
}

// reactor_run(context, guest memory, code, &saved rsp, return address, scratch dword, extra stack
// in qwords)
std::arch::global_asm!(
    ".globl reactor_run",
    "reactor_run:",
    "push rbx; push rbp; push rdi; push rsi; push r12; push r13; push r14; push r15",
    "sub rsp, 0xa8",
    "movups [rsp], xmm6; movups [rsp+0x10], xmm7; movups [rsp+0x20], xmm8; movups [rsp+0x30], xmm9",
    "movups [rsp+0x40], xmm10; movups [rsp+0x50], xmm11; movups [rsp+0x60], xmm12",
    "movups [rsp+0x70], xmm13; movups [rsp+0x80], xmm14; movups [rsp+0x90], xmm15",
    "mov [r9], rsp",
    "mov rbx, rcx",
    "mov r15, rdx",
    "mov rax, [rsp+0x110]",
    "mov r14, [rsp+0x118]",
    // fill the stack with return addresses, so a return works whatever the frame size is
    "mov rcx, [rsp+0x120]",
    "add rcx, 0x41",
    "lea rdi, [rcx*8]",
    "sub rsp, rdi",
    "mov rdi, rsp",
    "cld",
    "rep stosq",
    "ldmxcsr [rbx+0x10]",
    "jmp r8",
    ".globl reactor_exit",
    "reactor_exit:",
    "mov dword ptr [rsp-8], 0x1f80",
    "ldmxcsr [rsp-8]",
    "movups xmm6, [rsp]; movups xmm7, [rsp+0x10]; movups xmm8, [rsp+0x20]; movups xmm9, [rsp+0x30]",
    "movups xmm10, [rsp+0x40]; movups xmm11, [rsp+0x50]; movups xmm12, [rsp+0x60]",
    "movups xmm13, [rsp+0x70]; movups xmm14, [rsp+0x80]; movups xmm15, [rsp+0x90]",
    "add rsp, 0xa8",
    "pop r15; pop r14; pop r13; pop r12; pop rsi; pop rdi; pop rbp; pop rbx",
    "ret",
);

extern "system" {
    fn reactor_run(ctx: *mut u8, guest: usize, code: usize, rsp: *mut u64, ret: usize, scratch: usize, extra: usize);
    fn reactor_exit();
}

/// What a run did that is visible from outside.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Event {
    /// Continued at a guest address.
    Go(u32),
    /// Continued at this offset in Microsoft's DLL; becomes `Go` once looked up.
    GoRva(u32),
    Call(u32),
    Return(u32),
    Host { slot: u32, rcx: u32, rdx: u32 },
    Fault(u32),
}

/// Shared with the exception handler, which runs on the same thread.
struct Shared {
    guest: usize,
    array: usize,
    ms: usize,
    ms_size: usize,
    ours: usize,
    ours_size: usize,
    /// Guest addresses of the pieces of code in a DLL of ours.
    pieces: HashMap<usize, u32>,
    /// Breakpoints: lookup array entries, returns, then one per host callback.
    stubs: usize,
    ctx: usize,
    rsp: u64,
    seed: u64,
    exits: Vec<(usize, u32)>,
    events: Vec<Event>,
    pages: Vec<usize>,
    misaligned: bool,
    /// Windows cannot unwind the stack from a call.
    lost: bool,
    /// Make stand-in callees return somewhere other than their caller.
    unwind: Unwind,
}

static mut S: Option<Shared> = None;

fn shared() -> &'static Shared {
    unsafe { (*addr_of!(S)).as_ref().unwrap() }
}

fn shared_mut() -> &'static mut Shared {
    unsafe { (*addr_of_mut!(S)).as_mut().unwrap() }
}

#[derive(Clone, Copy, PartialEq)]
enum Unwind {
    No,
    /// To another place in the function that made the call, where r1 is the same.
    Here,
    /// To a function further up.
    Up,
}

/// Changes the return address when a stand-in callee unwinds.
const UNWIND: u32 = 0x100;

fn mix(mut x: u64) -> u64 {
    x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ x >> 31
}

fn page_word(seed: u64, page: usize, i: usize) -> u64 {
    mix(seed ^ (page as u64) << 9 ^ i as u64)
}

unsafe fn commit(addr: usize) -> *mut u64 {
    VirtualAlloc(addr as _, PAGE, MEM_COMMIT, PAGE_READWRITE) as *mut u64
}

extern "system" fn handler(p: *mut Pointers) -> i32 {
    const CONTINUE_EXECUTION: i32 = -1;
    const CONTINUE_SEARCH: i32 = 0;
    unsafe {
        let (rec, c) = (&*(*p).record, &mut *(*p).context);
        let Some(s) = (*addr_of_mut!(S)).as_mut() else { return CONTINUE_SEARCH };
        if s.ctx == 0 {
            return CONTINUE_SEARCH;
        }
        if rec.code == ACCESS_VIOLATION {
            let a = rec.info[1];
            if a.wrapping_sub(s.guest) < GUEST_SIZE {
                let page = (a - s.guest) / PAGE;
                let m = commit(s.guest + page * PAGE);
                for i in 0..PAGE / 8 {
                    *m.add(i) = page_word(s.seed, page, i);
                }
                s.pages.push(page);
                return CONTINUE_EXECUTION;
            }
            if a.wrapping_sub(s.array) < ARRAY_SIZE {
                let m = commit(a & !(PAGE - 1));
                for i in 0..PAGE / 8 {
                    *m.add(i) = s.stubs as u64;
                }
                return CONTINUE_EXECUTION;
            }
        }
        let rip = c.rip as usize;
        let top = *(c.rsp as *const u64) as usize;
        // A return address into either code block means a call, not a jump, got us here.
        let called = top.wrapping_sub(s.ms) < s.ms_size || top.wrapping_sub(s.ours) < s.ours_size;
        let event = if rec.code != BREAKPOINT {
            Event::Fault(rec.code)
        } else if rip == s.stubs {
            if called { Event::Call(c.rcx as u32) } else { Event::Go(c.rcx as u32) }
        } else if rip == s.stubs + 1 {
            Event::Return(c.rcx as u32)
        } else if rip.wrapping_sub(s.stubs + 2) < HOST_SLOTS {
            Event::Host { slot: 8 * (rip - s.stubs - 2) as u32, rcx: c.rcx as u32, rdx: c.rdx as u32 }
        } else if rip.wrapping_sub(s.ms) < s.ms_size {
            Event::GoRva((rip - s.ms) as u32)
        } else if let Some(g) = s.exits.iter().find(|e| e.0 == rip).map(|e| e.1).or(s.pieces.get(&rip).copied()) {
            if called { Event::Call(g) } else { Event::Go(g) }
        } else {
            return CONTINUE_SEARCH;
        };
        s.events.push(event);
        if called && matches!(event, Event::Call(_) | Event::Host { .. }) && s.events.len() < 8 {
            // Stand in for the callee: change a guest register, lose the host's scratch
            // registers, and return the way translated code does.
            if rip.wrapping_sub(s.ours) < s.ours_size || top.wrapping_sub(s.ours) < s.ours_size {
                s.misaligned |= c.rsp & 15 != 8;
                s.lost |= !s.pieces.is_empty() && !unwinds(top, c.rsp + 8);
            }
            *(s.ctx as *mut u64) ^= 0x1111;
            let junk = 0xdead_dead_dead_dead;
            (c.rax, c.rdx, c.rbp, c.rsi, c.rdi) = (junk, junk, junk, junk, junk);
            c.r[..6].fill(junk);
            c.rcx = *((s.ctx as isize + translate::LR as isize) as *const u32) as u64;
            if s.unwind != Unwind::No {
                c.rcx ^= UNWIND as u64;
            }
            if s.unwind == Unwind::Up {
                *(s.ctx as *mut u64).add(translate::gpr(1) as usize / 8) ^= 0x40;
            }
            c.rip = top as u64;
            c.rsp += 8;
        } else {
            c.rip = reactor_exit as *const () as u64;
            c.rsp = s.rsp;
        }
        CONTINUE_EXECUTION
    }
}

/// Outcome of one run.
struct Run {
    ctx: Vec<u8>,
    pages: BTreeMap<usize, Vec<u64>>,
    events: Vec<Event>,
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix(self.0)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    /// Register values that hit the interesting cases often.
    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }
    /// The bits of a single precision number: ordinary, or at some limit.
    fn float(&mut self) -> u32 {
        const EDGE: [u32; 22] = [
            0, 0x8000_0000, 0x3f80_0000, 0xbf80_0000, 0x7f80_0000, 0xff80_0000, 0x7fc0_0000, 0xffc1_2345, 0x7f80_0001, 1,
            0x807f_ffff, 0x0080_0000, 0x7f7f_ffff, 0x4f00_0000, 0xcf00_0000, 0x4eff_ffff, 0x4f7f_ffff, 0x5f00_0000, 0x3880_0000,
            0x477f_e000, 0x4780_0000, 0x3f00_0000,
        ];
        match self.below(8) {
            0 | 1 => self.pick(&EDGE),
            2 => (self.below(2001) as f32 - 1000.0).to_bits(),
            3 => (3f32.to_bits() as i32 + self.below(0x300) as i32 - 0x100) as u32, // packed vertex data
            4 => self.next() as u32,
            5 => (self.below(1 << 24) as f32 / 65536.0 - 128.0).to_bits(),
            _ => (self.below(1 << 24) as f32 / 4194304.0 - 2.0).to_bits(),
        }
    }
    fn double(&mut self) -> u64 {
        match self.below(8) {
            0 => self.next(),
            1 => self.value(),
            2 => (self.next() as i64 as f64 / (1u64 << self.below(64)) as f64).to_bits(),
            _ => {
                let f = self.float();
                // the conversion would quiet a signalling NaN; keep some
                if f == 0x7f80_0001 { 0x7ff0_0000_2000_0000 } else { (f32::from_bits(f) as f64).to_bits() }
            }
        }
    }
    fn vector(&mut self) -> [u32; 4] {
        match self.below(6) {
            0 => [self.next(), self.next()].map(|x| [x as u32, (x >> 32) as u32]).concat().try_into().unwrap(),
            1 => [self.value() as u32; 4],
            2 => [0; 4].map(|_| self.value() as u32),
            3 => [0; 4].map(|_| (self.next() as u32) & 0x1f1f_1f1f), // byte numbers for vperm
            _ => [0; 4].map(|_| self.float()),
        }
    }
    fn value(&mut self) -> u64 {
        const EDGE: [u64; 10] = [
            0, 1, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff, u64::MAX, 1 << 63, 0x8000, 0xffff, i32::MIN as i64 as u64,
        ];
        match self.below(8) {
            0 => EDGE[self.below(EDGE.len() as u64) as usize],
            1 => self.below(256),
            2 => self.next() as i32 as i64 as u64,
            3 => self.next(),
            _ => self.next() as u32 as u64,
        }
    }
}

fn put(ctx: &mut [u8], offset: i32, v: u64) {
    let o = (CTX_BEFORE as i32 + offset) as usize;
    ctx[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

fn random_context(rng: &mut Rng, array: usize, w: u32) -> Vec<u8> {
    let mut c: Vec<u8> = (0..CTX_SIZE / 8).flat_map(|_| rng.next().to_le_bytes()).collect();
    // Comparisons and carries go wrong at equality, so half the time keep all registers within 1
    // of each other, or of the instruction's constant.
    let imm = w as i16 as i64 as u64;
    let near = match rng.below(8) {
        0 => Some(imm),
        1 => Some(imm.wrapping_neg()),
        2 => Some(w as u16 as u64),
        3 => Some(rng.value()),
        _ => None,
    };
    for n in 0..32 {
        let v = match near {
            Some(v) => v.wrapping_add(rng.below(3)).wrapping_sub(1),
            None => rng.value(),
        };
        put(&mut c, translate::gpr(n), v);
    }
    for i in 0..32 {
        c[CTX_BEFORE - 0x40 + i] = rng.below(2) as u8;
    }
    for o in [translate::XER_SO, translate::XER_CA] {
        c[CTX_BEFORE + o as usize] = rng.below(2) as u8;
    }
    let high = if rng.below(2) == 0 { 0 } else { rng.next() << 32 };
    put(&mut c, translate::LR, high | rng.next() & 0xffff_fffc);
    let count = if rng.below(2) == 0 { 4 * rng.below(3) } else { rng.next() & 0xffff_fffc };
    put(&mut c, translate::CTR, if rng.below(4) == 0 { 1 } else { high | count });
    put(&mut c, translate::ARRAY, array as u64);
    let mut last = 0;
    for n in 0..32 {
        last = if rng.below(4) == 0 { last } else { rng.double() };
        put(&mut c, fpr(n), last);
    }
    let mut last = [0; 4];
    for n in 0..128 {
        last = if rng.below(4) == 0 { last } else { rng.vector() };
        if vmx::decode(w).is_some_and(|v| v.name.starts_with("vlogefp")) {
            // Microsoft's version looks at denormals, which the 360 takes as zero here
            last = last.map(|f| if f & 0x7f80_0000 == 0 { f & 0x8000_0000 } else { f });
        }
        put(&mut c, vmx::vr(n), last[0] as u64 | (last[1] as u64) << 32);
        put(&mut c, vmx::vr(n) + 8, last[2] as u64 | (last[3] as u64) << 32);
    }
    // MXCSR: exceptions masked; mode of scalar or vector code, sometimes another rounding mode
    // and sticky flags
    let rounding = if rng.below(4) == 0 { (rng.below(4) as u32) << 13 } else { 0 };
    let flags = if rng.below(2) == 0 { rng.below(64) as u32 } else { 0 };
    let mxcsr = 0x1f80 | rng.pick(&[0, 0x8040]) | rounding | flags;
    c[CTX_BEFORE + translate::MXCSR as usize..][..4].copy_from_slice(&mxcsr.to_le_bytes());
    c
}

/// A DLL of ours, loaded by Windows. Every piece of code in it starts with a breakpoint, like the
/// pieces in Microsoft's.
struct Written {
    /// Address and first byte of each piece, by guest address.
    pieces: HashMap<u32, (usize, u8)>,
}

/// Gives any import thunk a target, the same one in both DLLs.
fn import_target(thunk: u32) -> u32 {
    thunk ^ 0x1234_5670
}

/// Does what Emu.exe does to a PrecompiledImportTable when the guest kernel resolves the imports.
unsafe fn resolve_imports(mut entry: *mut u32) {
    while *entry != 0 {
        *entry.add(1) = import_target(*entry);
        entry = entry.add(2);
    }
}

impl Written {
    /// Loads the DLL and calls its InitPrecompiledDll. Returns it with its address and size.
    fn load(path: &Path, image: &GuestImage, stubs: usize) -> Result<(Self, usize, usize), String> {
        type SetTime = extern "system" fn(*mut c_void, *mut u64, *mut u64, *mut u64);
        type Init = extern "system" fn(*mut *const [u32; 2], *mut u64, *const *const SetTime, *mut [u32; 2]) -> i32;
        extern "system" fn set_time(_host: *mut c_void, other: *mut u64, scale: *mut u64, start: *mut u64) {
            unsafe { (*other, *scale, *start) = (0, TIME.0, TIME.1) }
        }
        use std::os::windows::ffi::OsStrExt;
        let full = path.canonicalize().map_err(|e| e.to_string())?;
        let full: Vec<u16> = full.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let dll = LoadLibraryW(full.as_ptr());
            if dll == 0 {
                return Err(format!("Windows cannot load it: {}", std::io::Error::last_os_error()));
            }
            let export = |name: &str| match GetProcAddress(dll, name.as_ptr()) {
                0 => Err(format!("no export {}", name.trim_end_matches('\0'))),
                a => Ok(a),
            };
            let pe = dll + *((dll + 0x3c) as *const u32) as usize;
            let size = *((pe + 24 + 56) as *const u32) as usize;
            let init: Init = std::mem::transmute(export("InitPrecompiledDll\0")?);
            let (mut table, mut count, mut info) = (null_mut::<[u32; 2]>() as *const _, 0, [0, 44]);
            let vtable = [set_time as SetTime; 40];
            let host = vtable.as_ptr();
            let version = init(&mut table, &mut count, &host, &mut info);
            if !(33..=44).contains(&version) || info[0] != 1 {
                return Err(format!("InitPrecompiledDll returned {version}, {info:x?}"));
            }
            let table = std::slice::from_raw_parts(table, count as usize);
            if !table.windows(2).all(|p| p[0][0] < p[1][0]) || table.iter().any(|e| e[1] == 0) {
                return Err("the function table is not sorted or has an empty entry".into());
            }
            resolve_imports(export("PrecompiledImportTable\0")? as *mut u32);
            let pointers = export("PrecompiledPointers\0")?;
            for i in 0..HOST_SLOTS {
                *((pointers + 8 * i) as *mut u64) = (stubs + 2 + i) as u64;
            }
            // only the code becomes writable: the rest keeps the protection it will have in use
            let (text, text_size) = (dll + *((pe + 24 + 20) as *const u32) as usize, *((pe + 24 + 4) as *const u32) as usize);
            let mut old = 0;
            VirtualProtect(text as _, text_size, PAGE_EXECUTE_READWRITE, &mut old);
            let pieces = table.iter().map(|&[g, rva]| {
                let at = dll + rva as usize;
                (image.base + g, (at, *(at as *const u8)))
            });
            let pieces: HashMap<u32, (usize, u8)> = pieces.collect();
            pieces.values().for_each(|p| *(p.0 as *mut u8) = 0xcc);
            Ok((Self { pieces }, dll, size))
        }
    }

    /// Makes the pieces for `n` instructions runnable, or puts the breakpoints back.
    fn open(&self, pc: u32, n: u32, open: bool) -> Option<usize> {
        for i in 0..n {
            let &(at, byte) = self.pieces.get(&pc.wrapping_add(4 * i))?;
            unsafe { *(at as *mut u8) = if open { byte } else { 0xcc } };
        }
        Some(self.pieces[&pc].0)
    }
}

struct Checker<'a> {
    dll: &'a TranslatedDll,
    written: Option<Written>,
    rvas: HashMap<u32, u32>,
    /// Entries that are only a jump, and where it goes. Branches in the DLL may skip the jump.
    jumps: HashMap<u32, u32>,
    /// Aligned copy of the context block.
    ctx: usize,
    scratch: usize,
}

impl<'a> Checker<'a> {
    fn new(dll: &'a TranslatedDll, image: &GuestImage, written: Option<&Path>) -> Result<Self, String> {
        unsafe {
            let code = |n: usize| VirtualAlloc(null_mut(), n, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
            let reserve = |n: usize| VirtualAlloc(null_mut(), n, MEM_RESERVE, PAGE_READWRITE) as usize;
            let (ms, stubs, data) = (code(dll.image.len() + PAGE), code(PAGE), code(PAGE));
            // our code sits at the end of a block whose start has the host callback pointers
            let ours = code(OURS_SIZE + PAGE);
            std::ptr::copy_nonoverlapping(dll.image.as_ptr(), ms as *mut u8, dll.image.len());
            std::ptr::write_bytes(stubs as *mut u8, 0xcc, PAGE);
            let entries: HashSet<u32> = dll.table.iter().map(|e| e.1).collect();
            let mut jumps = HashMap::new();
            for &rva in &entries {
                let code = &dll.image[rva as usize..];
                let to = (rva + 5).wrapping_add(u32::from_le_bytes(code[1..5].try_into().unwrap()));
                if code[0] == 0xe9 && !entries.contains(&to) && (to as usize) < dll.image.len() {
                    jumps.insert(rva, to);
                    *((ms + to as usize) as *mut u8) = 0xcc;
                }
                *((ms + rva as usize) as *mut u8) = 0xcc;
            }
            for i in 0..HOST_SLOTS {
                for base in [ms + dll.pointers as usize, ours + OURS_SIZE] {
                    *((base + 8 * i) as *mut u64) = (stubs + 2 + i) as u64;
                }
            }
            let time = (ours + OURS_SIZE + TIME_SCALE, ours + OURS_SIZE + TIME_START);
            for (scale, start) in [Some(time), dll.time.map(|(a, b)| (ms + a as usize, ms + b as usize))].into_iter().flatten() {
                *(scale as *mut u64) = TIME.0;
                *(start as *mut u64) = TIME.1;
            }
            resolve_imports((ms + dll.imports as usize) as *mut u32);
            let (written, ours, ours_size) = match written {
                Some(path) => {
                    let (w, at, size) = Written::load(path, image, stubs)?;
                    (Some(w), at, size)
                }
                None => (None, ours, OURS_SIZE),
            };
            let pieces = written.iter().flat_map(|w| w.pieces.iter().map(|(&g, p)| (p.0, g))).collect();
            let (guest, array) = (reserve(GUEST_SIZE), reserve(ARRAY_SIZE + PAGE));
            assert!(ms != 0 && ours != 0 && guest != 0 && array != 0, "out of address space");
            *addr_of_mut!(S) = Some(Shared {
                guest,
                array,
                ms,
                ms_size: dll.image.len(),
                ours,
                ours_size,
                pieces,
                stubs,
                ctx: 0,
                rsp: 0,
                seed: 0,
                exits: Vec::new(),
                events: Vec::with_capacity(16),
                pages: Vec::with_capacity(64),
                misaligned: false,
                lost: false,
                unwind: Unwind::No,
            });
            AddVectoredExceptionHandler(1, handler);
            Ok(Self { dll, written, rvas: dll.table.iter().copied().collect(), jumps, ctx: data, scratch: data + CTX_SIZE })
        }
    }

    fn run(&self, code: usize, ctx: &[u8], seed: u64, extra: usize) -> Run {
        unsafe {
            std::ptr::copy_nonoverlapping(ctx.as_ptr(), self.ctx as *mut u8, CTX_SIZE);
            let s = shared_mut();
            s.seed = seed;
            s.events.clear();
            s.pages.clear();
            s.ctx = self.ctx + CTX_BEFORE;
            let (rbx, guest, ret) = (s.ctx as *mut u8, s.guest + GUEST_MARGIN, s.stubs + 1);
            reactor_run(rbx, guest, code, addr_of_mut!(s.rsp), ret, self.scratch, extra);
            let s = shared_mut();
            s.ctx = 0;
            let mut pages = BTreeMap::new();
            for &p in &s.pages {
                let at = s.guest + p * PAGE;
                pages.insert(p, std::slice::from_raw_parts(at as *const u64, PAGE / 8).to_vec());
                VirtualFree(at as _, PAGE, MEM_DECOMMIT);
            }
            let ctx = std::slice::from_raw_parts(self.ctx as *const u8, CTX_SIZE).to_vec();
            Run { ctx, pages, events: s.events.clone() }
        }
    }

    /// Runs Microsoft's code for one instruction.
    fn reference(&self, rva: u32, ctx: &[u8], seed: u64) -> Run {
        unsafe {
            let ms = shared().ms;
            let at = (ms + rva as usize) as *mut u8;
            let behind = self.jumps.get(&rva).map(|&to| ((ms + to as usize) as *mut u8, self.dll.image[to as usize]));
            *at = self.dll.image[rva as usize];
            if let Some((p, byte)) = behind {
                *p = byte;
            }
            let mut r = self.run(at as usize, ctx, seed, 0);
            if r.events == [Event::Fault(ACCESS_VIOLATION)] {
                // perhaps this is inside a function with a stack frame, with the other alignment
                r = self.run(at as usize, ctx, seed, 1);
            }
            *at = 0xcc;
            if let Some((p, _)) = behind {
                *p = 0xcc;
            }
            r
        }
    }

    /// Places our code in memory, with breakpoints as the targets of its branches.
    fn install(&self, asm: &Asm, next: u32) -> usize {
        unsafe {
            let s = shared_mut();
            let mut code = asm.code.clone();
            s.exits.clear();
            s.exits.push((s.ours + code.len(), next));
            code.push(0xcc);
            for &(at, target) in &asm.relocs {
                let to = match target {
                    Target::Guest(g) => {
                        s.exits.push((s.ours + code.len(), g));
                        code.push(0xcc);
                        code.len() - 1
                    }
                    Target::Host(slot) => OURS_SIZE + slot as usize,
                    Target::TimeScale => OURS_SIZE + TIME_SCALE,
                    Target::TimeStart => OURS_SIZE + TIME_START,
                    Target::Data(offset) => OURS_DATA + offset as usize,
                    Target::Import(_) => unreachable!("only dll::build makes import thunks"),
                };
                let add = i32::from_le_bytes(code[at..at + 4].try_into().unwrap());
                let rel = to as i32 - (at as i32 + 4) + add;
                code[at..at + 4].copy_from_slice(&rel.to_le_bytes());
            }
            assert!(code.len() <= OURS_DATA && asm.data.len() <= OURS_SIZE - OURS_DATA);
            std::ptr::copy_nonoverlapping(asm.data.as_ptr(), (s.ours + OURS_DATA) as *mut u8, asm.data.len());
            std::ptr::copy_nonoverlapping(code.as_ptr(), s.ours as *mut u8, code.len());
            s.misaligned = false;
            s.ours
        }
    }

    /// Makes our version of `n` instructions from `pc` ready to run and returns where it is.
    fn ours(&self, image: &GuestImage, pc: u32, n: u32) -> Option<usize> {
        if let Some(w) = &self.written {
            return w.open(pc, n, true);
        }
        let mut asm = Asm::default();
        for i in 0..n {
            translate::piece(&mut asm, image, pc.wrapping_add(4 * i)).ok()?;
        }
        Some(self.install(&asm, pc.wrapping_add(4 * n)))
    }

    fn compare(&self, image: &GuestImage, pc: u32, n: u32, rva: u32, trials: u64, rng: &mut Rng) -> Outcome {
        let outcome = match self.ours(image, pc, n) {
            Some(code) => self.compare_at(code, image, pc, n, rva, trials, rng),
            None => Outcome::Unsupported,
        };
        if let Some(w) = &self.written {
            w.open(pc, n, false);
        }
        outcome
    }

    /// Runs `n` instructions from `pc` in our version against Microsoft's code at `rva`.
    fn compare_at(&self, code: usize, image: &GuestImage, pc: u32, n: u32, rva: u32, trials: u64, rng: &mut Rng) -> Outcome {
        let first = image.word(pc - image.base);
        let time = (first & 0xfc1f_f7fe == 0x7c0c_42e6).then(|| translate::gpr(first >> 21 & 31));
        let mut faults = 0;
        for _ in 0..trials {
            let seed = rng.next();
            let mut before = random_context(rng, shared().array, image.word(pc - image.base));
            let mut ms = self.reference(rva, &before, seed);
            if ms.events.iter().any(|e| matches!(e, Event::Host { slot: translate::HOST_MMIO_READ32 | translate::HOST_MMIO_WRITE32, .. })) {
                // Microsoft's code always calls the host here; ours needs an address that fits.
                let w = image.word(pc - image.base);
                let (a, b) = (w >> 16 & 31, w >> 11 & 31);
                put(&mut before, translate::gpr(b), if w >> 26 == 31 && a == 0 { 0x7fc8_0000 } else { 16 * rng.below(64) });
                if a != 0 {
                    put(&mut before, translate::gpr(a), 0x7fc8_0000);
                }
                ms = self.reference(rva, &before, seed);
            }
            if ms.events.iter().any(|e| matches!(e, Event::Fault(_))) {
                faults += 1;
                continue;
            }
            let ours = self.run(code, &before, seed, 0);
            let mmio = |r: &Run| r.events.iter().any(|e| matches!(e, Event::Host { slot: translate::HOST_MMIO_READ32 | translate::HOST_MMIO_WRITE32, rcx, .. } if rcx >> 24 == 0x7f));
            if mmio(&ours) && !mmio(&ms) {
                continue; // a random address that happens to look like a GPU register
            }
            if let Some(why) = self.difference(&before, &ms, &ours, seed, time) {
                return Outcome::Different(why);
            }
            if shared().misaligned {
                return Outcome::Different("called with a misaligned stack".into());
            }
            if shared().lost {
                return Outcome::Different("wrong unwind record for a call".into());
            }
            if let [Event::Call(_), _] = ours.events[..] {
                // a callee that returns elsewhere: continue there, or pass it on to our own caller
                let to = pc.wrapping_add(4 * n) ^ UNWIND;
                for (unwind, end) in [(Unwind::Here, Event::Go(to)), (Unwind::Up, Event::Return(to))] {
                    shared_mut().unwind = unwind;
                    let run = self.run(code, &before, seed, 0);
                    shared_mut().unwind = Unwind::No;
                    if !matches!(run.events[..], [Event::Call(_), e] if e == end) {
                        return Outcome::Different(format!("unwinding went {:x?}, not to {end:x?}", run.events));
                    }
                }
            }
        }
        if faults == trials { Outcome::Faulted } else { Outcome::Same }
    }

    /// Describes the first difference between the two runs. `time` is the context offset of a
    /// register that received the time base.
    fn difference(&self, before: &[u8], ms: &Run, ours: &Run, seed: u64, time: Option<i32>) -> Option<String> {
        // Several guest addresses can share one piece of code, so compare by position in the DLL.
        let settle = |r: u32| Event::GoRva(*self.jumps.get(&r).unwrap_or(&r));
        let place = |e: &Event| match *e {
            Event::GoRva(r) => settle(r),
            Event::Go(g) => self.rvas.get(&g.wrapping_sub(self.dll.guest_base)).map_or(Event::Go(g), |&r| settle(r)),
            e => e,
        };
        let (a, b): (Vec<_>, Vec<_>) = (ms.events.iter().map(place).collect(), ours.events.iter().map(place).collect());
        if a.len() != b.len() || a.iter().zip(&b).any(|(a, b)| !same_event(a, b)) {
            return Some(format!("went {:x?}, Microsoft's {:x?}", ours.events, ms.events));
        }
        for i in (0..CTX_SIZE).step_by(8) {
            let get = |c: &[u8]| u64::from_le_bytes(c[i..i + 8].try_into().unwrap());
            if get(&ms.ctx) != get(&ours.ctx) {
                if time.is_some_and(|r| i as i32 == CTX_BEFORE as i32 + r) && get(&ours.ctx).abs_diff(get(&ms.ctx)) < 1 << 32 {
                    continue; // the time base, read a moment later
                }
                let (o, was) = (i as i32 - CTX_BEFORE as i32, get(before));
                return Some(format!("[rbx{o:+#x}] was {was:x}, is {:x}, Microsoft's {:x}", get(&ours.ctx), get(&ms.ctx)));
            }
        }
        for p in ms.pages.keys().chain(ours.pages.keys()) {
            for i in 0..PAGE / 8 {
                let get = |r: &Run| r.pages.get(p).map_or_else(|| page_word(seed, *p, i), |m| m[i]);
                if get(ms) != get(ours) {
                    let a = (p * PAGE + 8 * i).wrapping_sub(GUEST_MARGIN);
                    return Some(format!("memory {a:x} is {:x}, Microsoft's {:x}", get(ours), get(ms)));
                }
            }
        }
        None
    }
}

fn same_event(a: &Event, b: &Event) -> bool {
    match (a, b) {
        // only opcode 1 and the register writes pass something in dx
        (Event::Host { slot: s, rcx: c, rdx: d }, Event::Host { slot: t, rcx: e, rdx: f }) if s == t => match *s {
            translate::HOST_SERVICE => *d as u16 == *f as u16,
            translate::HOST_TRAP => c == e,
            _ => c == e && d == f,
        },
        _ => a == b,
    }
}

enum Outcome {
    Same,
    Different(String),
    Unsupported,
    Faulted,
}

#[derive(Default)]
struct Tally {
    same: usize,
    different: usize,
    unsupported: usize,
    /// Microsoft's code faulted (division by zero), so there is nothing to compare with.
    faulted: usize,
    /// Microsoft's table gives this instruction no code of its own, or it branches to itself.
    merged: usize,
    /// A C library function, or a call to one, that Microsoft's code does natively instead.
    replaced: usize,
    examples: Vec<String>,
}

pub struct Options {
    pub trials: u64,
    pub only: Option<String>,
    pub examples: usize,
    pub every: usize,
    /// Check the code in this DLL of ours.
    pub dll: Option<std::path::PathBuf>,
}

/// Opcode and extended opcode, e.g. "14" (addi) or "31.444" (or), or the name of a vector instruction.
pub fn kind(w: u32) -> String {
    let op = w >> 26;
    let xo = w >> 1 & 0x3ff;
    match op {
        30 => format!("30.{}", w >> 2 & 7),
        58 | 62 => format!("{op}.{}", w & 3),
        19 | 31 => format!("{op}.{xo}"),
        59 | 63 if xo & 31 >= 18 => format!("{op}.{}", xo & 31),
        59 | 63 => format!("{op}.{xo}"),
        4..=6 => vmx::decode(w).map_or_else(|| format!("{op}.{}", w & 0x7ff), |v| v.name.into()),
        _ => op.to_string(),
    }
}

/// Whether Microsoft's code at `rva` hands over to native code: it passes the context pointer
/// (rbx - 80h) and the guest memory base to a direct call. Those functions can spin or copy gigabytes on random registers.
fn is_native(dll: &TranslatedDll, rva: u32, end: u32) -> bool {
    let code = &dll.image[rva as usize..end.clamp(rva, rva + 0x60) as usize];
    let pointer = |w: &[u8]| w == [0x48, 0x2d, 0x80, 0, 0, 0] || w == [0x81, 0xe9, 0x80, 0, 0, 0];
    code.windows(6).position(pointer).is_some_and(|p| {
        // then mov rdx, r15 or mov r8, r15, the other arguments, and the call
        let base = &code[p + 6..p + 9];
        (base == [0x4c, 0x89, 0xfa] || base == [0x4d, 0x89, 0xf8]) && code[p + 9..].iter().take(16).any(|&b| b == 0xe8)
    })
}

/// Guest address being checked, for the watchdog.
static CURRENT: AtomicU32 = AtomicU32::new(0);

/// Ends the program if one instruction never finishes.
fn watchdog() {
    let mut last = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let now = CURRENT.load(Relaxed);
        if now == last {
            eprintln!("stuck at {now:08x}");
            std::process::exit(3);
        }
        last = now;
    }
}

/// Returns whether every translated instruction matched.
pub fn check(image: &GuestImage, dll: &TranslatedDll, opt: &Options) -> Result<bool, String> {
    let checker = Checker::new(dll, image, opt.dll.as_deref())?;
    let mut tally: BTreeMap<String, Tally> = BTreeMap::new();
    let mut rng = Rng(360);
    std::thread::spawn(watchdog);
    for (i, &(offset, rva)) in dll.table.iter().enumerate().step_by(opt.every) {
        let (pc, w) = (image.base + offset, image.word(offset));
        let k = kind(w);
        CURRENT.store(pc, Relaxed);
        if opt.only.as_ref().is_some_and(|o| *o != k) {
            continue;
        }
        let t = tally.entry(k).or_default();
        let next = dll.table.get(i + 1);
        // a branch to itself may never end
        let stays = w == 0x4800_0000 || w & 0xfc00_ffff == 0x4000_0000;
        if next.is_some_and(|n| n.1 == rva) || stays {
            t.merged += 1;
            continue;
        }
        if is_native(dll, rva, next.map_or(u32::MAX, |n| if n.1 > rva { n.1 } else { u32::MAX })) {
            t.replaced += 1;
            continue;
        }
        // Microsoft's code for one instruction sometimes runs on through the ones after it, so on
        // a mismatch try again with more of them.
        let mut first = None;
        for n in 1..=MAX_BLOCK {
            let outcome = checker.compare(image, pc, n, rva, opt.trials, &mut rng);
            match outcome {
                Outcome::Different(why) => first = first.or(Some(why)),
                Outcome::Unsupported if n > 1 => break,
                _ => {
                    first = None;
                    match outcome {
                        Outcome::Unsupported => t.unsupported += 1,
                        Outcome::Faulted => t.faulted += 1,
                        _ => t.same += 1,
                    }
                    break;
                }
            }
        }
        if let Some(why) = first {
            t.different += 1;
            if t.examples.len() < opt.examples {
                t.examples.push(format!("{pc:08x} {w:08x}: {why}"));
            }
        }
    }
    Ok(report(&tally))
}

fn report(tally: &BTreeMap<String, Tally>) -> bool {
    let mut rows: Vec<_> = tally.iter().collect();
    let total = |t: &Tally| t.same + t.different + t.unsupported + t.faulted + t.merged + t.replaced;
    rows.sort_by_key(|(_, t)| std::cmp::Reverse((t.different, t.unsupported)));
    for (k, t) in rows.iter().filter(|(_, t)| t.different > 0) {
        println!("{k:8} {} of {} differ", t.different, total(t));
        t.examples.iter().for_each(|e| println!("    {e}"));
    }
    let missing: Vec<_> = rows.iter().filter(|(_, t)| t.unsupported > 0).map(|(k, t)| format!("{k} ({})", t.unsupported)).collect();
    if !missing.is_empty() {
        println!("no translation yet: {}", missing.join(", "));
    }
    let checked: Vec<_> = tally.iter().filter(|(_, t)| t.same > 0).map(|(k, t)| format!("{k} ({})", t.same)).collect();
    println!("checked: {}", checked.join(", "));
    let sum = |f: fn(&Tally) -> usize| tally.values().map(f).sum::<usize>();
    let all = sum(|t| t.same + t.different + t.unsupported + t.faulted + t.merged + t.replaced);
    println!(
        "{all} instructions: {} same, {} different, {} not translated, {} not comparable ({} faulted, {} merged, {} native)",
        sum(|t| t.same), sum(|t| t.different), sum(|t| t.unsupported),
        sum(|t| t.faulted + t.merged + t.replaced), sum(|t| t.faulted), sum(|t| t.merged), sum(|t| t.replaced),
    );
    sum(|t| t.different) == 0
}

/// Counts the functions whose every instruction has a translation. `main` is Microsoft's optimised
/// DLL, which has one table entry per function.
pub fn coverage(image: &GuestImage, main: &TranslatedDll) {
    let supported = |offset: u32| Translator::new(&mut Asm::default()).instruction(image.base + offset, image.word(offset), Near::default()).is_ok();
    let (mut functions, mut whole) = (0, 0);
    for pair in main.table.windows(2) {
        functions += 1;
        // zero words are padding between functions
        whole += (pair[0].0..pair[1].0).step_by(4).filter(|&o| image.word(o) != 0).all(supported) as usize;
    }
    println!("{whole} of {functions} functions use only translated instructions");
}
