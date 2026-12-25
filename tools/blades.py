"""make_game.py --blades: a package that boots the 360's first dashboard, 2.0.1888.0 ("Blades"), with no game.

The 1888 system files go to the package's Flash folder in place of the emulator's, next to the emulator's own
kernel. They come from the 1888 system update, extracted: a folder with xam.xex, dash.xex, the other system
XEXs and the .xtt fonts. The package has no DVD and no plugins, since those would need XAM's addresses, and
1888's are not the emulator's. Its title ID is the dashboard's, FFFE07D1, and the kit shows it as
"FuelRod Blades 1888".

What it takes, besides translating each XEX:
  - every XEX decrypted and signed with the devkit key: the emulator's kernel drops encrypted ones
  - xam.xex says it is 2.0.17003.0, the oldest XAM that the emulator's kernel loads
  - an almost empty Game folder: the emulator needs one, it is the 360's DVD drive
  - for XEXs without code (huduiskin, ximedic), a copy of the emulator's stub DLL pair
  - three changes to the code that only the translation sees (GUEST_PATCHES); the XEXs stay as they are

make_pc does the same for the Windows emulator, from FuelRod-Sideload-PC (see tools/pc360.py): the DLLs get the
PC version, and dash.xex is also copied to Game\\default.xex, because the Windows Emu.exe stops when Game has no
default.xex, default.xbe or DefaultPackage ("Could not find launchable content in DVDRoot", Emu.exe 0x140049390).
The dashboard then shows that disc as "Unrecognized Disc". The package has an identity of its own, FuelRodPCBlades,
so that 1888 gets an emulated hard disk of its own too."""
import shutil, struct, subprocess, tempfile
from pathlib import Path
import package_identity, pc360
from reactor import build_dll
from xeo3 import FUELROD, KERNEL_DLL
from xex import Xex
from xex_signature import public_keys, signer

VERSION = 0x20076000                     # 2.0.1888.0
MIN_XAM_VERSION = 0x20426B00             # 2.0.17003.0
TITLE = 0xFFFE07D1                       # dash.xex's title ID
NAME = 'Blades 1888'
PC_IDENTITY = 'FuelRodPCBlades'
NEEDED = ('xam.xex', 'dash.xex', 'xenonjklatin.xtt')
# what stays of the FuelRod package: the emulator's kernel and its font, and the DLLs of the two kernels
# and of the original Xbox
KEEP_FLASH = ('xboxkrnlce.bin', 'xboxkrnlce.hvdata', 'segoexbox-light.xtt')
KEEP_DLLS = ('xeo3_5d12c3b3_00175344', 'xeo3_5d12c3b4_001777ed', 'xefu_')
LEAVE_OUT = {'dvd', 'game', 'games', 'hdd', 'plugins', 'plugins.ini', 'xamuiautomation.xex', 'launch.xex',
             'enrichment.xex', 'launcharguments.txt', 'launcharguments.old.txt', 'scorpiolauncharguments.txt',
             'scorpiolauncharguments.old.txt'}
LOGOS = ('Logo.png', 'SmallLogo.png', 'StoreLogo.png', 'WideLogo.png', 'SplashScreen.png')

# Changes to the guest code that only the translation sees: the emulator runs the DLL, not the guest
# instructions, so the XEX stays as it is. {module: {address: (words before, words after)}}
GUEST_PATCHES = {
    'xam.xex': {
        # XInputdGetDeviceStats (xboxkrnl 492) took (handle r3, stats r4) in 1888. The emulator's (a trap,
        # 07FF701C, at the kernel export) reads handle r3, stats r5 and a pointer r7, and writes 0 to *r7
        # first (Emu.exe 0x14009f940). The error path now sets r3 before its branch, which leaves room for
        # r7 = the handle's stack slot (r5 still points there) and r5 = the stats.
        0x818eafcc: ((0x4080000C, 0x3860048F, 0x48000028, 0x7FE4FB78, 0x80610050),
                     (0x3860048F,      # li   r3,1167        the error code, as before
                      0x4180002C,      # blt  818eaffc       to the error exit, as before
                      0x7CA72B78,      # mr   r7,r5          r1+50h, free once r3 is loaded
                      0x7FE5FB78,      # mr   r5,r31         the stats
                      0x80610050)),    # lwz  r3,50h(r1)     the handle, as before
        # XUI's font loader checks each .xtt's RSA signature with key 0x39 from XeKeysGetKey, which the
        # emulator does not supply, so no font loads. The fonts are Microsoft's own, unchanged; the check
        # now reports success. (XAM reopens XenonJKLatin.xtt every frame either way: its font cache is
        # off, so fonts that nobody holds are dropped and made again. That is harmless.)
        0x819462d0: ((0x7D8802A6, 0x9181FFF8),
                     (0x38600001,      # li   r3,1
                      0x4E800020)),    # blr
    },
    'dash.xex': {
        # dash.xex links its own copy of XUI, so the dashboard's text goes through its own font loader,
        # with the same signature check. The same change as XAM's.
        0x92103b98: ((0x7D8802A6, 0x9181FFF8),
                     (0x38600001,      # li   r3,1
                      0x4E800020)),    # blr
    },
}


def check(folder):
    """Stops unless the folder holds the 1888 system files. Returns the files to use."""
    if not folder.is_dir():
        raise SystemExit(f'--blades {folder}: give the folder with the files of the 1888 system update')
    files = {f.name.lower(): f for f in folder.iterdir() if f.suffix.lower() in ('.xex', '.xtt')}
    missing = [n for n in NEEDED if n not in files]
    if missing:
        raise SystemExit(f'--blades {folder}: {", ".join(missing)} missing; give the folder with the files '
                         'of the 1888 system update')
    for name in ('xam.xex', 'dash.xex'):
        x = Xex(files[name])
        version, = struct.unpack_from('>I', x.d, x.opt[0x40006] + 4)
        if version != VERSION:
            raise SystemExit(f'--blades: {name} is version {version >> 28}.{version >> 24 & 15}.'
                             f'{version >> 8 & 0xffff}.{version & 0xff}, not 2.0.1888.0')
    return sorted(files.values())


def copy_base(base, out):
    """The FuelRod package without its games, plugins and the emulator's system files."""
    if out.exists():
        shutil.rmtree(out)
    out.mkdir()
    for item in base.iterdir():
        name = item.name.lower()
        if name in LEAVE_OUT or name.endswith('.original.xex') or name == 'xam_changes.json':
            continue
        if name.startswith(('xeo3_', 'xefu_')) and not name.startswith(KEEP_DLLS):
            continue
        if name == 'flash':
            (out / 'Flash').mkdir()
            for f in item.iterdir():
                if f.name.lower() in KEEP_FLASH or f.suffix.lower() not in ('.xex', '.xtt', '.exe'):
                    shutil.copy2(f, out / 'Flash' / f.name)
        elif item.is_dir():
            shutil.copytree(item, out / item.name)
        else:
            shutil.copy2(item, out / item.name)
    real = out / 'fuelrod_kernel.dll'               # the startup DLL is set again by make_game.set_startup
    if real.exists():
        real.replace(out / f'{KERNEL_DLL}.dll')


def add_system_files(files, out, xextool):
    keys = list(public_keys())
    for f in files:
        target = out / 'Flash' / f.name
        if f.suffix.lower() == '.xtt':
            shutil.copy2(f, target)
            continue
        subprocess.run([xextool, '-e', 'u', '-m', 'd', '-o', target, f], check=True, stdout=subprocess.DEVNULL)
        if f.name.lower() == 'xam.xex':
            raise_version(target, xextool)
        if not signer(target.read_bytes(), keys):
            raise SystemExit(f'xextool did not sign {target}')


def raise_version(path, xextool):
    """The emulator's kernel loads xam.xex with a minimum version of 2.0.17003.0 and stops with fatal error
    0x1224F if it is older (kernel 0x8005736c and 0x80051318). So the 1888 XAM says it is 2.0.17003.0:
    version and base version in its execution ID, then signed again with the devkit key."""
    d = bytearray(path.read_bytes())
    struct.pack_into('>II', d, Xex(path).opt[0x40006] + 4, MIN_XAM_VERSION, MIN_XAM_VERSION)
    plain = path.with_suffix('.unsigned')
    plain.write_bytes(d)
    subprocess.run([xextool, '-m', 'd', '-o', path, plain], check=True, stdout=subprocess.DEVNULL)
    plain.unlink()
    x = Xex(path)
    if struct.unpack_from('>II', x.d, x.opt[0x40006] + 4) != (MIN_XAM_VERSION, MIN_XAM_VERSION) or not x.header_ok:
        raise SystemExit('xextool did not keep the version of xam.xex')


def translate(x, path, out, reactor, unpacked, dll_pair):
    image = bytearray(unpacked(x, path))
    for address, (before, after) in GUEST_PATCHES.get(path.name.lower(), {}).items():
        o = address - x.base
        if struct.unpack_from('>%dI' % len(before), image, o) != before:
            raise SystemExit(f'{path.name}: not the 1888 code at {address:08x}')
        struct.pack_into('>%dI' % len(after), image, o, *after)
        print(f'  changed {len(after)} instructions at {address:08x}')
    main_dll, no_dll = dll_pair(x, out)
    with tempfile.TemporaryDirectory() as folder:
        pe, dll = Path(folder) / 'game.pe', Path(folder) / main_dll.name
        pe.write_bytes(bytes(image))
        print(build_dll(reactor, pe, dll, x.base, x.code_ranges(), x.import_thunks(bytes(image))), end='')
        shutil.copyfile(dll, main_dll)
        shutil.copyfile(dll, no_dll)


def resource_stub(base, dll_pair):
    """The DLL pair that the emulator has for its huduiskin.xex, which has no code. It is the same for
    every XEX without code, only its name follows the XEX."""
    skin = base / 'Flash/huduiskin.xex'
    if skin.exists() and not Xex(skin).imports:
        pair = dll_pair(Xex(skin), base)
        if all(dll.exists() for dll in pair):
            return pair
    raise SystemExit(f'{base}: no DLL pair for Flash\\huduiskin.xex, which --blades copies for XEXs without code')


def make(folder, base, out, reactor, xextool, unpacked, dll_pair):
    """Writes the Blades package to out, from the FuelRod package base."""
    files = check(folder)
    stub = resource_stub(base, dll_pair)
    copy_base(base, out)
    add_system_files(files, out, xextool)
    (out / 'Game').mkdir(exist_ok=True)               # a deploy leaves out empty folders
    (out / 'Game/README.txt').write_text('No disc: the emulator needs this folder to exist (it is the 360 '
                                         'DVD drive), so Blades boots without a game.\n')
    images = FUELROD / 'Images'
    for name in LOGOS:
        if (images / name).exists():
            shutil.copy2(images / name, out / name)
    translate_all(out, stub, reactor, unpacked, dll_pair)


def translate_all(out, stub, reactor, unpacked, dll_pair):
    for f in sorted((out / 'Flash').glob('*.xex')):
        x = Xex(f)
        print(f'{f.name}:')
        if not x.imports:                     # resources only, no code: the emulator's stub, as for huduiskin
            for source, target in zip(stub, dll_pair(x, out)):
                shutil.copy2(source, target)
            print(f'  no code; {x.dll_name} is a copy of the emulator\'s stub')
            continue
        translate(x, f, out, reactor, unpacked, dll_pair)


def make_pc(folder, base, out, reactor, xextool, unpacked, dll_pair, extra):
    """Writes the Blades package for the Windows emulator to out, from the PC package base."""
    files = check(folder)
    stub = resource_stub(base, dll_pair)
    pc360.copy_template(base, out)
    for f in out.iterdir():                    # the template's DLLs are for its own XAM; the kernels' stay
        if f.is_file() and f.name.lower().startswith('xeo3_') and not f.name.lower().startswith(KEEP_DLLS):
            f.unlink()
    for f in (out / 'Flash').iterdir():
        if f.name.lower() not in KEEP_FLASH and f.suffix.lower() in ('.xex', '.xtt', '.exe'):
            f.unlink()
    add_system_files(files, out, xextool)
    translate_all(out, stub, reactor, unpacked, dll_pair)
    for dll in out.glob('xeo3_*.dll'):
        dll.write_bytes(pc360.pc_version(dll.read_bytes(), dll.name))
    game = out / 'Game'
    if game.exists():
        shutil.rmtree(game)
    game.mkdir()
    shutil.copy2(out / 'Flash/dash.xex', game / 'default.xex')
    (out / 'LaunchArguments.txt').write_text('\n'.join([*pc360.LAUNCH, f'mediaId=00000000-0000-0000-0000-0000{TITLE:08x}',
                                                        f'titleId={TITLE:08X}', *extra]) + '\n')
    for name in ('MicrosoftGame.config', 'appxmanifest.xml'):
        path = out / name
        text = path.read_text(encoding='utf-8-sig')
        old = f'Identity Name="{pc360.IDENTITY}"'
        if text.count(old) != 1:
            raise SystemExit(f'{path}: no {old}')
        path.write_text(text.replace(old, f'Identity Name="{PC_IDENTITY}"'), encoding='utf-8')


def launch_arguments(defaults, extra):
    media = f'00000000-0000-0000-0000-0000{TITLE:08x}'
    return '?' + '&'.join([*defaults, f'mediaId={media}', f'titleId={TITLE:08X}', *extra])


def set_package(out, name):
    old = package_identity.set_identity(out, TITLE)
    print(f'identity {package_identity.identity_name(TITLE)}' + (f', was {old}' if old else ''))
    for line in package_identity.set_names(out, name or NAME):
        print(line)
