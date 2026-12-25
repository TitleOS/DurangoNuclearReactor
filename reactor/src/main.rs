mod asm;
mod check;
mod dll;
mod pe;
mod translate;
mod x86;
mod xbe;
mod xefu;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "reactor build <image.pe> <out.dll> --code START-END [--code ...] [--base HEX] [--imports FILE]
    Translates an unpacked 360 image and writes the DLL. Microsoft's Emu.exe wants it twice: as
    xeo3_....dll and as xeo3_..._no.dll. tools/make_game.py does all of this for a XEX.
    --code    guest address range that holds code, hex
    --imports text file with the guest address of every import thunk, hex

reactor check <image.pe> <xeo3_..._no.dll> [options]
    Translates each instruction of an unpacked 360 image and compares the result with
    Microsoft's translation of the same image.
    --dll FILE     use the code in this DLL, made by `reactor build`
    --base HEX     load address, if the XEX header has another one than the PE header
    --kind K       only these: an opcode such as 14 or 31.444, or a vector name such as vperm128
    --trials N     random register sets per instruction (default 8)
    --every N      only every Nth instruction
    --examples N   differences to show per kind (default 2)

reactor coverage <image.pe> <xeo3_....dll> [--base HEX]
    Counts the functions that can be translated completely.

reactor xbe <default.xbe> <folder> [--route <file>] [--fixed-hardware] [--check-sections A,B] [--pc]
    Translates an original Xbox game's x86 code and writes xefu_<signature>.dll, the name that
    Emu.exe looks for, into the folder. The instructions at the addresses in the route file (one
    hexadecimal address a line) reach hardware registers through the host; --fixed-hardware adds
    every access to a fixed address from FD000000h up. In the sections named by --check-sections
    (D3D,DSOUND,XPP unless given; an empty value for none), each mov that writes memory looks at
    its address as it runs and goes to the host's write callback for FD000000h-FEFFFFFFh. Reads
    are left to Emu.exe's fault handler.

reactor xbe-check <default.xbe> <Microsoft's xefu_....dll> [--examples N] [--kind K] [--route <file>]
    Compares the translation of each instruction with Microsoft's for the same XBE.";

fn hex(s: &str) -> Result<u32, String> {
    u32::from_str_radix(s.trim(), 16).map_err(|_| format!("{s}: expected a hex address"))
}

fn run() -> Result<bool, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [cmd, xbe, out, rest @ ..] = &args[..] {
        if cmd.starts_with("xbe") {
            return run_xbe(cmd, xbe, out, rest);
        }
    }
    let [cmd, image, dll, rest @ ..] = &args[..] else { return Err(USAGE.into()) };
    let mut base = None;
    let (mut code, mut thunks) = (Vec::new(), Vec::new());
    let mut opt = check::Options { trials: 8, only: None, examples: 2, every: 1, dll: None };
    for pair in rest.chunks(2) {
        let [name, value] = pair else { return Err(USAGE.into()) };
        let number = || value.parse::<usize>().ok().filter(|&n| n > 0).ok_or(format!("{name}: expected a number above 0"));
        match (cmd.as_str(), name.as_str()) {
            (_, "--base") => base = Some(hex(value)?),
            ("build", "--code") => {
                let (start, end) = value.split_once('-').ok_or(format!("{name}: expected START-END"))?;
                code.push(hex(start)?..hex(end)?);
            }
            ("build", "--imports") => {
                let text = std::fs::read_to_string(value).map_err(|e| format!("{value}: {e}"))?;
                thunks = text.split_whitespace().map(hex).collect::<Result<_, _>>()?;
            }
            ("check", "--dll") => opt.dll = Some(PathBuf::from(value)),
            ("check", "--trials") => opt.trials = number()? as u64,
            ("check", "--examples") => opt.examples = number()?,
            ("check", "--every") => opt.every = number()?,
            ("check", "--kind") => opt.only = Some(value.clone()),
            _ => return Err(USAGE.into()),
        }
    }
    let mut image = pe::GuestImage::load(Path::new(image)).map_err(|e| format!("{image}: {e}"))?;
    image.base = base.unwrap_or(image.base);
    if cmd == "build" {
        return build(&image, dll, code, &thunks);
    }
    let dll = pe::TranslatedDll::load(Path::new(dll), image.base).map_err(|e| format!("{dll}: {e}"))?;
    match cmd.as_str() {
        "coverage" => check::coverage(&image, &dll),
        "check" => return check::check(&image, &dll, &opt),
        _ => return Err(USAGE.into()),
    }
    Ok(true)
}

fn build(image: &pe::GuestImage, out: &str, mut code: Vec<std::ops::Range<u32>>, thunks: &[u32]) -> Result<bool, String> {
    code.sort_by_key(|r| r.start);
    let end = image.base as u64 + image.data.len() as u64;
    let fits = |r: &std::ops::Range<u32>| r.start % 4 == 0 && r.end % 4 == 0 && r.start >= image.base && r.end as u64 <= end;
    if code.is_empty() || !code.iter().all(fits) || code.windows(2).any(|p| p[0].end > p[1].start) {
        return Err("--code: need ranges inside the image that do not overlap".into());
    }
    if let Some(t) = thunks.iter().find(|&t| !code.iter().any(|r| r.contains(t))) {
        return Err(format!("import thunk {t:08x} is outside the code ranges"));
    }
    let name = Path::new(out).file_name().and_then(|n| n.to_str()).ok_or("bad output name")?;
    let built = dll::build(image, &code, thunks, name);
    std::fs::write(out, &built.file).map_err(|e| format!("{out}: {e}"))?;
    println!("{} instructions and {} imports in {} MB", built.pieces - thunks.len(), thunks.len(), built.file.len() >> 20);
    let missing: Vec<_> = built.missing.iter().map(|(k, n)| format!("{k} ({n})")).collect();
    println!("{} words without a translation: {}", built.missing.values().sum::<usize>(), missing.join(", "));
    println!("{} branch targets outside the translated code", built.stray_branches);
    Ok(true)
}

/// The guest addresses of instructions that reach hardware registers: one hexadecimal number a
/// line, `#` starts a comment.
fn read_route(path: &str) -> Result<std::collections::HashSet<u32>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    text.lines()
        .map(|l| l.split('#').next().unwrap().trim())
        .filter(|l| !l.is_empty())
        .map(|l| u32::from_str_radix(l.trim_start_matches("0x"), 16).map_err(|_| format!("{path}: not an address: {l}")))
        .collect()
}

fn run_xbe(cmd: &str, path: &str, out: &str, rest: &[String]) -> Result<bool, String> {
    let xbe = xbe::Xbe::load(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    let (mut examples, mut kind, mut route) = (2, None, std::collections::HashSet::new());
    let fixed = rest.iter().any(|a| a == "--fixed-hardware");
    let target = if rest.iter().any(|a| a == "--pc") { xefu::Emulator::Pc } else { xefu::Emulator::XboxOne };
    let rest: Vec<String> = rest.iter().filter(|a| *a != "--fixed-hardware" && *a != "--pc").cloned().collect();
    let mut check_sections = vec!["D3D".to_string(), "DSOUND".to_string(), "XPP".to_string()];
    for pair in rest.chunks(2) {
        match pair {
            [name, value] if name == "--route" => route = read_route(value)?,
            [name, value] if name == "--check-sections" => check_sections = value.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
            [name, value] if name == "--examples" => examples = value.parse().map_err(|_| "--examples: expected a number")?,
            [name, value] if name == "--kind" => kind = Some(value.as_str()),
            _ => return Err(USAGE.into()),
        }
    }
    match cmd {
        "xbe" => {
            let checked: Vec<_> = xbe.sections.iter().filter(|s| check_sections.contains(&s.name)).map(|s| s.va..s.va + s.size).collect();
            for s in xbe.sections.iter().filter(|s| check_sections.contains(&s.name)) {
                println!("checking hardware writes as the code runs in {} {:08x}-{:08x}", s.name, s.va, s.va + s.size);
            }
            for name in check_sections.iter().filter(|n| !xbe.sections.iter().any(|s| &s.name == *n)) {
                println!("warning: the XBE has no section {name}, so its hardware writes are not checked");
            }
            let built = xefu::build(&xbe, &route, fixed, &checked, target);
            let file = Path::new(out).join(format!("{}.dll", xbe.dll_name));
            std::fs::write(&file, &built.file).map_err(|e| format!("{}: {e}", file.display()))?;
            println!("{}: title {:08x}, code {:08x}-{:08x}", file.display(), xbe.title_id, xbe.code().start, xbe.code().end);
            println!("{} instructions on the main path, {} entries in all, {} of them int3; {} MB", built.sweep, built.rows, built.unsupported, built.file.len() >> 20);
            println!("{} branches go to an address without code", built.stray);
            Ok(true)
        }
        "xbe-check" => xefu::check(&xbe, Path::new(out), examples, kind, &route),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
