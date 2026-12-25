"""make_game.py --og: a package for an original Xbox game, run by the emulator's original Xbox mode ("fusion").

The game is a folder with default.xbe, for example a disc extracted with tools/god.py or extract-xiso. It goes to
the package's DVD folder as it is. The package is made from the FuelRod package, which stays as it is, without
its 360 games, plugins, Enrichment and XAM changes: those are for the 360 mode.

What it takes:
  - the original Xbox kernel pair in Flash (xboxkrnlce.bin and .hvdata), in place of the 360 one. It comes from
    the base package's own Flash folder: FuelRod-Sideload-OG has Black's, from a Microsoft backward-compatible
    original Xbox package. --og-kernel names another Flash folder. Its DLL, xeo3_<PE time stamp>_<PE checksum>,
    has to be in the base package.
  - SystemPartition\\Compatibility\\xefu.xex and xefutitle.xex, the 360's original Xbox emulator, with their DLLs
  - a change to xefu.xex's DLL: xefu checks each XBE section's SHA-1 as it loads it, and dumped XBEs often have
    patched code. The jne after the check becomes two nops (DIGEST_JUMP), and the DLL's security directory is
    cleared, so that the emulator does not check the DLL against the catalog.
  - two changes to the original Xbox kernel's DLL (KERNEL_CHANGES), so that its XBE loader takes XBEs that a retail
    Xbox would refuse: one whose header signature does not check out (debug or homebrew XBEs, or a changed
    header), and one that may not run from a DVD, such as the XDK dashboard, which is for the hard disk only
  - an XBE made with the debug or beta keys gets its entry point and kernel import table address without a key,
    in the package's copy: the 360 side only removes the retail key, and only when the signature checks out, so
    for an XBE whose signature is not checked the kernel takes the values as they are
  - imports that only a debug kernel has (XDK programs such as its dashboard use them) are pointed at retail
    functions with the same arguments (STAND_INS), in the package's copy: the emulator's kernel has no debug
    functions, and its loader stops at a missing import
  - the game's own DLL, xefu_<SHA-1 of the XBE header>.dll, which reactor xbe translates from default.xbe
  - for the dashboard (xboxdash.xbe), its folder goes to the drive it runs from, C:, which xefu keeps on the 360 hard
    disk in Compatibility\\Dash: the package's HDD folder, which is copied there at every start. The DVD folder only
    has the XBE that the emulator starts
  - LaunchArguments: fusion, and noNet unless the network is allowed"""
import os, re, shutil, stat, struct
from pathlib import Path
import package_identity
from xam_changes import SECURITY
from xbe import Xbe
from xeo3 import FUELROD, KERNEL_DLL, PE
from xex import Xex

KERNEL_FILES = ('xboxkrnlce.bin', 'xboxkrnlce.hvdata')
TEMPLATE = FUELROD / 'FuelRod-Sideload-OG'                  # --og's package when none is given
COMPATIBILITY = Path('SystemPartition/Compatibility')
XEFU_DLL = 'xeo3_d00a4da8_c6804ebe_398dcfca_46acf6d5_c27ebfc2'   # xefu.xex; DIGEST_JUMP is for this one
DIGEST_JUMP = 0xf311, b'\x75\x59', b'\x90\x90'               # RVA, jne, nops
# --widescreen: on a widescreen display, xefu shows a game's standard-definition picture at 3/4 of the width
# (guest 820d1efc-820d1f2c, in the function that sets the video mode) unless the title config's cfg2 has 0x200,
# the community's "widescreen" bit. These make that test always skip the shrink, for every game:
# {DLL name suffix: (RVA, bytes, changed to)}
WIDESCREEN = {
    '': (0x10ae27, b'\x72\x2b', b'\xeb\x2b'),                         # jb -> jmp past the shrink
    '_no': (0x367f8c, bytes.fromhex('0f8505000000'), b'\x90' * 6),     # jne -> nops: on to the jmp past it
}
# --texture-check: xefu keeps converted copies of textures and checks a texture's contents again only for 64 KB
# granules that its dirty bitmap marks (guest 82044748, replaced by native code in the main DLL: it copies a bitmap
# the host fills, or with that off, a fill value). Nothing marks the granules our translated stores write, so a texture
# loaded where another was keeps the old copy (Hit & Run's menu). These make it take the fill path with every bit set:
# each check pass hashes every cached texture again. RVA in the main DLL: (bytes, changed to)
TEXTURE_CHECK = [
    (0x216d67, b'\x75\x36', b'\xeb\x36'),                                   # jne -> jmp: always the fill path
    (0x216d9f, bytes.fromhex('488b059a980300'), bytes.fromhex('48c7c0ffffffff')),   # the fill value -> all ones
]
OG_KERNEL_DLL = 'xefu_5cf5aed7_000290c5'                     # the original Xbox kernel, inside xefu.xex
# In its XBE loader (guest 80024475-80024535), RVA in the DLL: (bytes, changed to, what for)
KERNEL_CHANGES = [
    (0x36279, b'\x75\x0a', b'\xeb\x0a', 'jne -> jmp: go on when the header signature does not check out'),
    (0x36382, b'\x74\x1a', b'\x90\x90', 'je -> nops: go on when the XBE may not run from this medium'),
]
GAME = 'DVD'
DASHBOARD = 'xboxdash.xbe'
DASH = Path('HDD/Compatibility/Dash')     # the original Xbox's C: drive, on the emulated 360 hard disk
START = 'default.xbe'                                        # the XBE that the emulator starts
LOGOS = ('Logo.png', 'SmallLogo.png', 'StoreLogo.png', 'WideLogo.png')   # the original Xbox's, from Images/og
SPLASH = 'SplashScreen.png'                                  # FuelRod's, from Images
LEAVE_OUT = {'dvd', 'game', 'games', 'hdd', 'hdd-delete.txt', 'plugins', 'plugins.ini', 'xamuiautomation.xex',
             'launch.xex', 'enrichment.xex', 'launcharguments.txt', 'launcharguments.old.txt',
             'scorpiolauncharguments.txt', 'scorpiolauncharguments.old.txt', 'fuelrod_kernel.dll'}


def writable(path):
    """Files from a disc or a recovery are often read-only, so the copies are too: they could not be replaced."""
    os.chmod(path, os.stat(path).st_mode | stat.S_IWRITE)


def remove(path):
    """Deletes a file or a folder, read-only files in it too."""
    if path.is_dir():
        for f in path.rglob('*'):
            writable(f)
        shutil.rmtree(path)
    else:
        writable(path)
        path.unlink()


def kernel_dll(path):
    """The emulator's name for a kernel's DLL: its PE time stamp and checksum."""
    d = path.read_bytes()
    pe, = struct.unpack_from('<I', d, 0x3c)
    stamp, = struct.unpack_from('<I', d, pe + 8)
    checksum, = struct.unpack_from('<I', d, pe + 24 + 64)
    return f'xeo3_{stamp:08x}_{checksum:08x}'


def kernel_source(base):
    """The original Xbox kernel: the one in the package's own Flash folder, as FuelRod-Sideload-OG has it."""
    return base / 'Flash'


def check(game, base, kernel_source, start=START):
    """Everything that can stop the package, before the translator is built. Returns the XBE and the kernel's DLL."""
    xbe = game / start
    if not xbe.is_file():
        raise SystemExit(f'--og {game}: there is no {start} in it; give the XBE itself if it has another name')
    x = Xbe(xbe)
    for name in KERNEL_FILES:
        if not (kernel_source / name).is_file():
            raise SystemExit(f'{kernel_source}: no {name}; give FuelRod-Sideload-OG as --package, or with --og-kernel '
                             'the Flash folder of a backward-compatible original Xbox package')
    dll = kernel_dll(kernel_source / KERNEL_FILES[0])
    if dll == KERNEL_DLL:
        raise SystemExit(f'{kernel_source}: that is the 360 kernel, not the original Xbox one; give FuelRod-Sideload-OG '
                         'as --package, or the Flash folder of an original Xbox package with --og-kernel')
    needed = [f'{dll}.dll', f'{OG_KERNEL_DLL}.dll']
    for name in ('xefu.xex', 'xefutitle.xex'):
        path = base / COMPATIBILITY / name
        if not path.is_file():
            raise SystemExit(f'{base}: no {COMPATIBILITY / name}, the 360\'s original Xbox emulator')
        needed += [f'{Xex(path).dll_name}.dll', f'{Xex(path).dll_name}_no.dll']
    missing = [n for n in needed if not (base / n).is_file()]
    if missing:
        raise SystemExit(f'{base}: the original Xbox mode needs {", ".join(missing)}')
    if Xex(base / COMPATIBILITY / 'xefu.xex').dll_name != XEFU_DLL:
        raise SystemExit(f'{base}: xefu.xex is not the one that the digest change is known for ({XEFU_DLL})')
    digest_jump(base / f'{XEFU_DLL}.dll')                     # stops if the bytes are not the known ones
    return x, dll


def copy_base(base, out, kernel):
    """The FuelRod package without its games, plugins, their DLLs and 360 profiles. The game's folder in out stays."""
    if out.exists() and any(out.iterdir()) and not (out / 'Emu.exe').exists():
        raise SystemExit(f'--og-package {out}: that folder is not a package, and everything in it would be replaced')
    out.mkdir(exist_ok=True)
    for item in out.iterdir():
        if item.name.lower() != GAME.lower():
            remove(item)
    plugins = {p.lower() for p in plugin_dlls(base)}
    system = system_dlls(base) | {KERNEL_DLL, kernel}
    for item in base.iterdir():
        name = item.name.lower()
        if name in LEAVE_OUT or name in plugins:
            continue
        if name.startswith('xefu_') and not name.startswith(OG_KERNEL_DLL):
            continue                                        # the DLLs of other original Xbox games
        if name.startswith('xeo3_') and name.removesuffix('.dll').removesuffix('_no') not in system:
            continue                                        # the DLLs of the base's 360 games
        if item.is_dir():
            shutil.copytree(item, out / item.name, ignore=profiles)
        else:
            shutil.copy2(item, out / item.name)
    (out / 'Game').mkdir(exist_ok=True)                     # the 360 DVD drive: the emulator needs the folder
    (out / 'Game/README.txt').write_text('The original Xbox game is in the DVD folder.\n')
    for source in [FUELROD / 'Images' / 'og' / name for name in LOGOS] + [FUELROD / 'Images' / SPLASH]:
        if source.exists():                                 # every original Xbox package shows the Xbox's icon
            shutil.copy2(source, out / source.name)
    real = base / 'fuelrod_kernel.dll'                      # when the base has the startup DLL in its place
    if real.exists():                                       # of the 360 kernel's DLL, or of an original Xbox
        pe = PE(real)                                       # kernel's: its export name says which
        name = pe.cstr(struct.unpack_from('<I', pe.d, pe.off(pe.dirs[0][0]) + 12)[0])
        shutil.copy2(real, out / name)


def profiles(folder, names):
    """For copytree: a 360 profile's folder below Content, named after its XUID (not 0000000000000000)."""
    if Path(folder).name.lower() != 'content':
        return []
    return [n for n in names if len(n) == 16 and n != '0' * 16]


def system_dlls(base):
    """The names of the DLL pairs of the system's XEXs: those in Flash and the system partitions."""
    names = set()
    for top in ('Flash', 'SystemPartition', 'SystemAuxPartition', 'SystemExtPartition'):
        for path in (base / top).rglob('*.xex') if (base / top).is_dir() else []:
            try:
                names.add(Xex(path).dll_name)
            except SystemExit:                              # not a XEX after all
                pass
    return names


def plugin_dlls(base):
    """The DLL pairs of the base's plugins and of our loader, and plugins kept in Flash, which stay out."""
    from make_game import LOADER, ENRICHMENT, dll_pair, listed_plugins
    names = []
    for path in listed_plugins(base) + [base / x.name for x in (*LOADER, ENRICHMENT)]:
        if path.is_file():
            names += [p.name for p in dll_pair(Xex(path), base)]
    return names


def flash_plugins(base, out):
    """Plugins that make_game.py put in Flash (only the system flash loads them) are not the emulator's."""
    from make_game import listed_plugins
    for path in listed_plugins(base):
        if path.parent.name.lower() == 'flash':
            (out / 'Flash' / path.name).unlink(missing_ok=True)


def sync(source, target):
    """Copies the game's folder; files that are there already, with the same size and time, are not copied again."""
    if source.resolve() == target.resolve():
        return 0, 0
    copied, kept, seen = 0, 0, set()
    for f in source.rglob('*'):
        if not f.is_file():
            continue
        rel = f.relative_to(source)
        seen.add(rel)
        t = target / rel
        s = f.stat()
        if t.is_file() and t.stat().st_size == s.st_size and int(t.stat().st_mtime) == int(s.st_mtime):
            kept += 1
            continue
        t.parent.mkdir(parents=True, exist_ok=True)
        if t.exists():
            writable(t)
        shutil.copy2(f, t)
        writable(t)
        copied += 1
    for t in sorted(target.rglob('*'), reverse=True):
        rel = t.relative_to(target)
        if t.is_file() and rel not in seen:
            remove(t)
        elif t.is_dir() and not any(t.iterdir()):
            t.rmdir()
    return copied, kept


def rva_offset(d, rva):
    pe, = struct.unpack_from('<I', d, 0x3c)
    count, = struct.unpack_from('<H', d, pe + 6)
    sections = pe + 24 + struct.unpack_from('<H', d, pe + 20)[0]
    for i in range(count):
        size, va, raw_size, raw = struct.unpack_from('<4I', d, sections + 40 * i + 8)
        if va <= rva < va + max(size, raw_size):
            return raw + rva - va
    raise SystemExit(f'RVA {rva:x} is in no section')


def digest_jump(path):
    """Where the jne is in xefu.xex's DLL, and whether it is changed already."""
    d = path.read_bytes()
    at = rva_offset(d, DIGEST_JUMP[0])
    found = d[at:at + 2]
    if found not in DIGEST_JUMP[1:]:
        raise SystemExit(f'{path.name}: {found.hex()} at RVA {DIGEST_JUMP[0]:x}, not the section check that '
                         'the original Xbox mode changes')
    return at, found == DIGEST_JUMP[2]


def change_xefu(out, widescreen=False, texture_check=False):
    """Lets xefu load XBEs whose sections no longer match their SHA-1, and with widescreen, show every game at the
    full width. The base may be an original Xbox package made with --widescreen, so without it the bytes go back."""
    for suffix, (rva, was, now) in WIDESCREEN.items():
        path = out / f'{XEFU_DLL}{suffix}.dll'
        d = bytearray(path.read_bytes())
        if not suffix:
            at, done = digest_jump(path)
            d[at:at + 2] = DIGEST_JUMP[2]
            for crva, cwas, cnow in TEXTURE_CHECK:
                cat = rva_offset(d, crva)
                if d[cat:cat + len(cwas)] not in (cwas, cnow):
                    raise SystemExit(f'{path.name}: {d[cat:cat + len(cwas)].hex()} at RVA {crva:x}, not the dirty bitmap')
                d[cat:cat + len(cwas)] = cnow if texture_check else cwas
        at = rva_offset(d, rva)
        if d[at:at + len(was)] not in (was, now):
            raise SystemExit(f'{path.name}: {d[at:at + len(was)].hex()} at RVA {rva:x}, not the widescreen test')
        want = now if widescreen else was
        if d[at:at + len(was)] == want and suffix:
            continue                                        # the _no DLL as it is: leave Microsoft's file alone
        d[at:at + len(was)] = want
        security = struct.unpack_from('<I', d, 0x3c)[0] + SECURITY
        d[security:security + 8] = bytes(8)
        path.write_bytes(d)


# Debug kernel imports, and the retail export used in their place: {ordinal: (stand-in, what)}. The kernel's
# exports end at 366; checked in its code (guest 8001e48c and 8002235c).
STAND_INS = {
    7: (279, 'DbgLoadImageSymbols(name, base, id) -> RtlEqualString, which returns when the lengths differ'),
    374: (169, 'MmDbgAllocateMemory(size, protect) -> MmAllocateSystemMemory(size, protect)'),
}
LAST_EXPORT = 366


def stand_ins(path):
    """Points the XBE's debug kernel imports at STAND_INS. Returns what it changed, and imports that have none."""
    x = Xbe(path)
    d, changed, missing = bytearray(x.d), [], []
    for va, ordinal in x.kernel_imports():
        if ordinal in STAND_INS:
            new, what = STAND_INS[ordinal]
            for name, flags, sva, vsize, raw, rsize in x.sections:
                if sva <= va < sva + min(vsize, rsize):
                    struct.pack_into('<I', d, raw + va - sva, 0x80000000 | new)
                    changed.append(what)
                    break
        elif ordinal > LAST_EXPORT:
            missing.append(ordinal)
    if changed:
        path.write_bytes(d)
    return changed, missing


def change_kernel(out, name=OG_KERNEL_DLL, changes=KERNEL_CHANGES):
    """KERNEL_CHANGES in the package's copy of the original Xbox kernel's DLL, and its security directory cleared."""
    path = out / f'{name}.dll'
    d = bytearray(path.read_bytes())
    for rva, was, now, why in changes:
        at = rva_offset(d, rva)
        if d[at:at + len(was)] not in (was, now):
            raise SystemExit(f'{path.name}: {d[at:at + len(was)].hex()} at RVA {rva:x}, not the code that is changed '
                             f'({why})')
        d[at:at + len(now)] = now
    security = struct.unpack_from('<I', d, 0x3c)[0] + SECURITY
    d[security:security + 8] = bytes(8)
    path.write_bytes(d)


def unkeyed(path):
    """Takes the key off a debug or beta XBE's entry point and kernel thunk address. Returns the keys it had."""
    x = Xbe(path)
    if x.kind in ('retail', 'none'):
        return None
    d = bytearray(x.d)
    struct.pack_into('<I', d, 0x128, x.entry)
    struct.pack_into('<I', d, 0x158, x.thunk)
    path.write_bytes(d)
    return x.kind


def make(game, base, out, kernel_source, kernel, reactor, title_id, start=START, widescreen=False,
         texture_check=False):
    """Writes the package for the game in folder `game` to out, from the FuelRod package base. start is the
    game's XBE; the emulator starts default.xbe, so another one is copied to that name."""
    from reactor import build_xefu
    copy_base(base, out, kernel)
    package_identity.set_identity(out, title_id)            # first: never the FuelRod package's identity
    flash_plugins(base, out)
    for name in KERNEL_FILES:
        shutil.copy2(kernel_source / name, out / 'Flash' / name)
    change_xefu(out, widescreen, texture_check)
    change_kernel(out)
    print(f'{kernel_source.name}: the original Xbox kernel, {kernel}; xefu.xex and the kernel take XBEs that a '
          'retail Xbox would refuse')
    if widescreen:
        print('widescreen: standard-definition pictures fill the width; a game made only for 4:3 is stretched')
    dashboard = start.lower() == DASHBOARD
    if dashboard:                   # its files go to its own drive, C:; the DVD only has the XBE to start
        copied, kept = sync(game, out / DASH)
        print(f'{out / DASH}: the dashboard\'s drive C:, {copied} files')
        if (out / GAME).exists():
            remove(out / GAME)
        (out / GAME).mkdir()
        shutil.copy2(game / start, out / GAME / START)
        writable(out / GAME / START)
        print(f'{start} is copied to {GAME}\\{START}, which the emulator starts')
    else:
        copied, kept = sync(game, out / GAME)
        print(f'{out / GAME}: the game, {copied} files copied' + (f', {kept} were there already' if kept else ''))
        if start != START:
            shutil.copy2(out / GAME / start, out / GAME / START)
            writable(out / GAME / START)
            print(f'{start} is copied to {START}, which the emulator starts')
    changed, missing = stand_ins(out / GAME / START)
    for what in changed:
        print(f'{START}: a debug kernel import in its place, {what}')
    if missing:
        print(f'WARNING: {START} imports kernel functions that the emulator\'s kernel does not have: ordinals '
              f'{", ".join(map(str, missing))}; it will not start')
    keys = unkeyed(out / GAME / START)
    if keys:
        print(f'{START} was made with the {keys} keys; the package\'s copy has its entry point and kernel '
              'import table without a key')
    if dashboard:                   # the same XBE where the kernel starts the dashboard again, after a game
        shutil.copy2(out / GAME / START, out / DASH / start)
    print(build_xefu(reactor, out / GAME / START, out), end='')


def launch_arguments(x, network, extra):
    """fusion is the original Xbox mode; mediaId only ends up in the emulator's log."""
    media = f'00000000-0000-0000-0000-0000{x.title_id:08x}'
    return '?' + '&'.join(['fusion', *(['noNet'] * (not network)), f'mediaId={media}', f'titleId={x.title_id:08X}',
                           f'dvd={GAME}', *extra])


def set_package(out, x, name):
    old = package_identity.set_identity(out, x.title_id)
    print(f'identity {package_identity.identity_name(x.title_id)}' + (f', was {old}' if old else ''))
    if not (name or x.title_name):                          # the logos stay the original Xbox's (copy_base)
        name = package_identity.unity_icon(x.title_id)[0]   # only the name, when the XBE has none
    for line in package_identity.set_names(out, name or x.title_name or f'{x.title_id:08X}'):
        print(line)


# --- The Windows emulator --------------------------------------------------------------------------------------
# A PC package (FuelRod-Sideload-OG-PC, made from the PC backward-compatibility package of Battlefront II) runs on
# Windows: Emu.exe is started from its folder, without registering a package. What differs from the Xbox One:
#  - the game goes to Game as loose files: the PC emulator has no dvd option, and its DVD root is the Game folder
#  - xefu.xex is another build (PC_XEFU_DLL), with the same section check (PC_DIGEST_JUMP); the PC DLLs have no
#    security directory to clear
#  - the game's DLL is built with reactor xbe --pc (version 51, KERNEL32.dll, rdtsc counts QueryPerformanceCounter)
#    and --fixed-hardware: the PC emulator does not map the hardware pages, so a plain read of the audio registers
#    (FEC0012Ch) ends the process; routed, it works. Microsoft's PC DLLs route a per-game list instead.
#  - LaunchArguments.txt has one option per line; noCS keeps saves on the local emulated hard disk, so that no
#    Xbox Live sign-in is needed (MicrosoftGame.config has a zero MSAAppId and AdvancedUserModel true)
#  - the Xbox One options (--widescreen, --texture-check, the startup DLL) are not done: they are made for the 2019
#    Xbox One binaries
#  - the debug-XBE changes (stand_ins, unkeyed) are the same. The PC kernel's XBE loader has the same code as the
#    One's, 44h further on (PC_KERNEL_CHANGES); its DLL is changed only for the dashboard or a debug or beta XBE,
#    so that retail games keep Microsoft's file
#  - the dashboard (xboxdash.xbe) gets its own identity, FuelRodOGPCDash, so that its drive C: is not on the games'
#    hard disk, where the kernel would start C:\xboxdash.xbe after a game. Nothing on the PC copies the package's
#    HDD folder to the emulated hard disk, so the package has Start.cmd, which copies it and starts Emu.exe
PC_XEFU_DLL = 'xeo3_622eab6a_5b1542b1_84643e2b_20c2465f_5bbc0c7a'
PC_DIGEST_JUMP = 0xf32a, b'\x75\x59', b'\x90\x90'
PC_KERNEL_DLL = 'xefu_69c41281_00027bcf'
PC_KERNEL_CHANGES = [(rva + 0x44, was, now, why) for rva, was, now, why in KERNEL_CHANGES]
PC_GAME = 'Game'
PC_CONFIG = 'MicrosoftGame.config'
PC_LEAVE_OUT = {'launcharguments.txt', 'launcharguments.old.txt', 'hdd', 'start.cmd'}
PC_IDENTITY = 'FuelRodOGPC'
PC_DASH_IDENTITY = 'FuelRodOGPCDash'
PC_START = 'Start.cmd'
# The XDK dashboard's D3D (guest b90c0-b9237) saves the GPU's FIFO state to its instance memory and loads the next
# channel's from FD711000h+, with eax = FD000000h throughout. Reads there fault on the PC and end the process, where
# the Xbox One's fault handler emulated them; these 13 always read the hardware, so they are routed.
PC_DASH_READS = (0xb91a7, 0xb91af, 0xb91b8, 0xb91c1, 0xb91ca, 0xb91d3, 0xb91dc, 0xb91e8, 0xb91f1, 0xb91fa, 0xb9203,
                 0xb920c, 0xb9215)
PC_START_TEXT = r'''@echo off
rem The dashboard's drive C: is the package's HDD folder, on the emulated hard disk of {identity}.
rem The Windows emulator does not copy it there itself: this does, and then starts the emulator.
robocopy "%~dp0HDD" "%LOCALAPPDATA%\{identity}\VirtualDrive\Harddisk\Partition1" /E /NFL /NDL /NJH /NJS /NP >nul
if errorlevel 8 (echo Could not copy HDD to the emulated hard disk & pause & exit /b 1)
start "" /D "%~dp0" "%~dp0Emu.exe"
'''


def is_pc(base):
    """Whether the package is for the Windows emulator: it has a MicrosoftGame.config and the D3D12 GPU DLL."""
    return (base / PC_CONFIG).is_file() and (base / 'VGPUDX12.dll').is_file()


def check_pc(game, base, start=START):
    """What can stop a PC package, before the translator is built. Returns the XBE."""
    xbe = game / start
    if not xbe.is_file():
        raise SystemExit(f'--og {game}: there is no {start} in it; give the XBE itself if it has another name')
    x = Xbe(xbe)
    path = base / COMPATIBILITY / 'xefu.xex'
    if not path.is_file():
        raise SystemExit(f'{base}: no {COMPATIBILITY / "xefu.xex"}, the 360\'s original Xbox emulator')
    if Xex(path).dll_name != PC_XEFU_DLL:
        raise SystemExit(f'{base}: xefu.xex is not the PC one that the digest change is known for ({PC_XEFU_DLL})')
    missing = [n for n in (f'{PC_XEFU_DLL}.dll', f'{PC_XEFU_DLL}_no.dll', f'{PC_KERNEL_DLL}.dll')
               if not (base / n).is_file()]
    if missing:
        raise SystemExit(f'{base}: the original Xbox mode needs {", ".join(missing)}')
    pc_digest_jump(base / f'{PC_XEFU_DLL}.dll')             # stops if the bytes are not the known ones
    return x


def pc_digest_jump(path):
    d = path.read_bytes()
    at = rva_offset(d, PC_DIGEST_JUMP[0])
    if d[at:at + 2] not in PC_DIGEST_JUMP[1:]:
        raise SystemExit(f'{path.name}: {d[at:at + 2].hex()} at RVA {PC_DIGEST_JUMP[0]:x}, not the section check that '
                         'the original Xbox mode changes')
    return at


def copy_pc_base(base, out):
    """The PC package without another game's files and DLLs. The game's folder in out stays, to be synced."""
    if out.exists() and any(out.iterdir()) and not (out / 'Emu.exe').exists():
        raise SystemExit(f'--og-package {out}: that folder is not a package, and everything in it would be replaced')
    out.mkdir(exist_ok=True)
    for item in out.iterdir():
        if item.name.lower() != PC_GAME.lower():
            remove(item)
    for item in base.iterdir():
        name = item.name.lower()
        if name in PC_LEAVE_OUT or name == PC_GAME.lower():
            continue
        if name.startswith('xefu_') and not name.startswith(PC_KERNEL_DLL):
            continue                                        # the DLLs of other original Xbox games
        if item.is_dir():
            shutil.copytree(item, out / item.name)
        else:
            shutil.copy2(item, out / item.name)


def make_pc(game, base, out, reactor, start=START):
    """Writes the PC package for the game in folder `game` to out, from the PC package base."""
    from reactor import build_xefu
    copy_pc_base(base, out)
    path = out / f'{PC_XEFU_DLL}.dll'
    d = bytearray(path.read_bytes())
    at = pc_digest_jump(path)
    d[at:at + 2] = PC_DIGEST_JUMP[2]
    path.write_bytes(d)
    print(f'{path.name}: xefu.xex loads XBEs whose sections no longer match their SHA-1')
    dashboard = start.lower() == DASHBOARD
    if dashboard:                   # its files go to its own drive, C:; Game only has the XBE to start
        copied, kept = sync(game, out / DASH)
        print(f'{out / DASH}: the dashboard\'s drive C:, {copied} files')
        if (out / PC_GAME).exists():
            remove(out / PC_GAME)
        (out / PC_GAME).mkdir()
        shutil.copy2(game / start, out / PC_GAME / START)
        writable(out / PC_GAME / START)
        print(f'{start} is copied to {PC_GAME}\\{START}, which the emulator starts')
    else:
        copied, kept = sync(game, out / PC_GAME)
        print(f'{out / PC_GAME}: the game, {copied} files copied' + (f', {kept} were there already' if kept else ''))
        if start != START:
            shutil.copy2(out / PC_GAME / start, out / PC_GAME / START)
            writable(out / PC_GAME / START)
            print(f'{start} is copied to {START}, which the emulator starts')
    changed, missing = stand_ins(out / PC_GAME / START)
    for what in changed:
        print(f'{START}: a debug kernel import in its place, {what}')
    if missing:
        print(f'WARNING: {START} imports kernel functions that the emulator\'s kernel does not have: ordinals '
              f'{", ".join(map(str, missing))}; it will not start')
    keys = unkeyed(out / PC_GAME / START)
    if keys:
        print(f'{START} was made with the {keys} keys; the package\'s copy has its entry point and kernel '
              'import table without a key')
    if keys or dashboard:
        change_kernel(out, PC_KERNEL_DLL, PC_KERNEL_CHANGES)
        print(f'{PC_KERNEL_DLL}.dll: the kernel takes XBEs that a retail Xbox would refuse')
    identity = PC_IDENTITY
    if dashboard:                   # the same XBE where the kernel starts the dashboard again, after a game
        shutil.copy2(out / PC_GAME / START, out / DASH / start)
        identity = PC_DASH_IDENTITY
        for name in (PC_CONFIG, 'appxmanifest.xml'):
            path = out / name
            text = path.read_text(encoding='utf-8-sig')
            old = f'Identity Name="{PC_IDENTITY}"'
            if text.count(old) != 1:
                raise SystemExit(f'{path}: no {old}')
            path.write_text(text.replace(old, f'Identity Name="{identity}"'), encoding='utf-8')
        (out / PC_START).write_text(PC_START_TEXT.format(identity=identity).replace('\n', '\r\n'), encoding='ascii',
                                    newline='')
        print(f'{PC_START}: copies HDD to %LOCALAPPDATA%\\{identity}\\VirtualDrive and starts Emu.exe')
    route = []
    if dashboard:                   # reads the PC's fault handler leaves alone, so they go to the host's callback
        import tempfile
        with tempfile.NamedTemporaryFile('w', suffix='.txt', delete=False) as f:
            f.write(''.join(f'{va:x}\n' for va in PC_DASH_READS))
        route = ['--route', f.name]
    try:
        print(build_xefu(reactor, out / PC_GAME / START, out, ['--pc', '--fixed-hardware', *route]), end='')
    finally:
        if route:
            os.unlink(route[1])
    return identity


def pc_launch_arguments(x, network, extra):
    """One option per line, as the PC emulator reads them."""
    media = f'00000000-0000-0000-0000-0000{x.title_id:08x}'
    return '\n'.join(['fusion', *(['noNet'] * (not network)), 'noCS', f'mediaId={media}', f'titleId={x.title_id:08X}',
                      *extra]) + '\n'


def set_pc_names(out, name):
    """The window's and menu's name: "FuelRod <game>". The identity stays the template's, so that every PC package
    shares one emulated hard disk, in %LOCALAPPDATA%\\<identity>\\VirtualDrive."""
    shown = package_identity.display_name(name)
    xml = lambda s: s.replace('&', '&amp;').replace('"', '&quot;').replace('<', '&lt;')
    config = out / PC_CONFIG
    text = config.read_text(encoding='utf-8-sig')
    text, n = re.subn(r'DefaultDisplayName="[^"]*"', lambda m: f'DefaultDisplayName="{xml(shown)}"', text)
    if n != 1:
        raise SystemExit(f'{config}: no DefaultDisplayName to set')
    config.write_text(text, encoding='utf-8')
    manifest = out / 'appxmanifest.xml'
    if manifest.is_file():
        text = re.sub(r'<DisplayName>[^<]*</DisplayName>', lambda m: f'<DisplayName>{xml(shown)}</DisplayName>',
                      manifest.read_text(encoding='utf-8'), count=1)
        manifest.write_text(text, encoding='utf-8')
    menu = out / 'EmuMenu' / 'EmuMenuLaunchArguments.txt'
    if menu.is_file():
        lines = [f'titlename={shown}' if l.startswith('titlename=') else l
                 for l in menu.read_text(encoding='utf-8').splitlines()]
        menu.write_text('\n'.join(lines) + '\n', encoding='utf-8')
    return shown
