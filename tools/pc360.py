"""360 games on the Windows emulator: makes FuelRod-Sideload-PC, and the packages of make_game.py --pc from it.

  python tools/pc360.py [--out FOLDER]

The template is made from FuelRod-Sideload-OG-PC (the Windows Emu.exe, its D3D12 GPU DLL and EmuMenu) and the
360 side of FuelRod-Sideload: Flash, the system partitions and their DLLs, which are Xbox One builds. Those get
the version that the Windows loader asks for (pc_version), and kernelx.dll from kernelx/ stands in for the Xbox
One's system DLL. The Game folder holds the 360 backward-compatibility dashboard, which the template boots
when no game is in it, like FuelRod-Sideload does.

A game's package (make) is the template plus the game in Game, its DLL pair with the same version change, and the
360 profile in HDD, which kernelx.dll copies to the emulated hard disk when the emulator starts."""
import argparse, glob, os, shutil, struct, subprocess, tempfile
from pathlib import Path
from stfs import Stfs
from xeo3 import FUELROD, REPO

PC_BASE = FUELROD / 'FuelRod-Sideload-OG-PC'
ONE_BASE = FUELROD / 'FuelRod-Sideload'
OUT = FUELROD / 'FuelRod-Sideload-PC'
KERNELX = REPO / 'work/kernelx/kernelx.dll'
MAKEPRI_GLOB = r'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\makepri.exe'
SYSTEM = ('Flash', 'SystemPartition', 'SystemExtPartition', 'SystemAuxPartition')
# from the original Xbox package: its own game, kernel, xefu and launch options stay out
PC_LEAVE_OUT = {'game', 'launcharguments.txt', 'launcharguments.old.txt', 'xeo3_shadercache', *map(str.lower, SYSTEM)}
IDENTITY, NAME = 'FuelRodPC', 'FuelRod'
DESCRIPTION = 'Xbox 360 games on the Xbox backward compatibility emulator'
OG_DESCRIPTION = 'Original Xbox games on the Xbox backward compatibility emulator'    # the base package's
GAME_README = ('Until you make a game, this folder holds the 360 dashboard, so that the emulator starts.\n'
               'Keep your games outside this package. make_game.py --pc writes each one to a package of\n'
               'its own, FuelRod-Sideload-PC-<title ID>, with the game in its Game folder.\n')
LAUNCH = ['noNet', 'noCS', 'xma']    # xma: without it, the Windows Emu.exe decodes none of the game's XMA sound
VERSION = 0x33               # what InitPrecompiledDll reports; the Windows Emu.exe takes 45 to 51
XBOX_ONE_VERSION = 0x2c


def init_offset(d):
    """File offset of InitPrecompiledDll."""
    pe = struct.unpack_from('<I', d, 0x3c)[0]; opt = pe + 24
    n = struct.unpack_from('<H', d, pe + 6)[0]; so = opt + struct.unpack_from('<H', d, pe + 20)[0]
    secs = [struct.unpack_from('<IIII', d, so + 40 * i + 8) for i in range(n)]
    off = lambda r: next(raw + r - va for vs, va, rs, raw in secs if va <= r < va + max(vs, rs))
    e = off(struct.unpack_from('<I', d, opt + 112)[0])
    cnt, fa, na, oa = struct.unpack_from('<I', d, e + 24)[0], *struct.unpack_from('<III', d, e + 28)
    for i in range(cnt):
        if d[off(struct.unpack_from('<I', d, off(na) + 4 * i)[0]):].split(b'\0')[0] == b'InitPrecompiledDll':
            return off(struct.unpack_from('<I', d, off(fa) + 4 * struct.unpack_from('<H', d, off(oa) + 2 * i)[0])[0])
    raise SystemExit('no InitPrecompiledDll')


def pc_version(d, name='the DLL'):
    """An Xbox One xeo3 DLL with the PC version: InitPrecompiledDll stores it in info[1] and returns it."""
    d = bytearray(d)
    at = init_offset(d)
    code = d[at:at + 0x400]
    store = bytes([0x41, 0xc7, 0x41, 0x04]) + struct.pack('<I', XBOX_ONE_VERSION)        # mov dword [r9+4], 2Ch
    ret = bytes([0xb8]) + struct.pack('<I', XBOX_ONE_VERSION)                             # mov eax, 2Ch
    a = code.find(store)
    b = code.find(ret, a)
    if a < 0 or b < 0:
        if code.find(store[:4] + struct.pack('<I', VERSION)) >= 0:
            return bytes(d)                                  # changed already
        raise SystemExit(f'{name}: InitPrecompiledDll does not report version {XBOX_ONE_VERSION:#x} where expected')
    d[at + a + 4] = VERSION
    d[at + b + 1] = VERSION
    return bytes(d)


def is_template(package):
    """Whether this is a PC package for 360 games: the Windows emulator with the 360's kernel and kernelx.dll."""
    return all((package / f).is_file() for f in ('MicrosoftGame.config', 'VGPUDX12.dll', 'kernelx.dll',
                                                 'Flash/xboxkrnlce.bin'))


def copy_template(base, out):
    """The template without its game. Game and HDD stay in out: the first is synced, the second has the profile.
    kernelx.dll comes from the newest build in work/kernelx when there is one: the template keeps the one it was
    made with, and Blades crashed on that one (VGPUDX12 d186b, the fix for its broken packets came later)."""
    import og
    if out.exists() and any(out.iterdir()) and not (out / 'Emu.exe').exists():
        raise SystemExit(f'--pc-package {out}: that folder is not a package, and everything in it would be replaced')
    out.mkdir(parents=True, exist_ok=True)
    stay = {'game', 'hdd'}
    for item in out.iterdir():
        if item.name.lower() not in stay:
            og.remove(item)
    for item in base.iterdir():
        if item.name.lower() in stay | {'launcharguments.txt', 'launcharguments.old.txt'}:
            continue
        (shutil.copytree if item.is_dir() else shutil.copy2)(item, out / item.name)
    if KERNELX.is_file():
        shutil.copy2(KERNELX, out / 'kernelx.dll')


PLUGIN_FILES = ('Plugins', 'plugins.ini', 'XamUIAutomation.xex', 'launch.xex')     # what startup/ copies on the One


def stage_plugins(out, plugins):
    """kernelx.dll copies only the HDD folder to the emulated hard disk, where XAM and the loader look for the
    plugins. So the plugins, their list and the loader's two modules go there too, or come out again."""
    import og
    for name in PLUGIN_FILES:
        if (out / 'HDD' / name).exists():
            og.remove(out / 'HDD' / name)
        if plugins and (out / name).exists():
            (shutil.copytree if (out / name).is_dir() else shutil.copy2)(out / name, out / 'HDD' / name)


def copy_game(xex, out):
    """The folder of the XEX to Game. Returns the XEX there, which has to be default.xex for the emulator."""
    import og
    copied, kept = og.sync(xex.parent, out / 'Game')
    print(f'{out / "Game"}: the game, {copied} files copied' + (f', {kept} were there already' if kept else ''))
    start = out / 'Game/default.xex'
    if xex.name.lower() != 'default.xex':
        shutil.copy2(xex, start)
        og.writable(start)
        print(f'{xex.name} is copied to default.xex, which the emulator starts')
    return start


def arcade_package(path):
    """The package's reader if the file is an Xbox Live Arcade game (STFS, type D0000), else None."""
    with open(path, 'rb') as f:
        if f.read(4) not in (b'CON ', b'LIVE', b'PIRS'):
            return None
    try:
        s = Stfs(path)
    except ValueError as error:
        raise SystemExit(str(error))
    if s.content_type != 0xd0000:
        raise SystemExit(f'{path} is a 360 package of type {s.content_type:X}; I only know Arcade games (D0000)')
    return s


def extract(stfs, folder):
    """The files of an Arcade package. Returns its default.xex."""
    start = None
    for f in stfs.files:
        target = (folder / f['path']).resolve()
        if not target.is_relative_to(folder.resolve()):
            raise SystemExit(f'the package has a file outside its folder: {f["path"]}')
        if f['directory']:
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(stfs.read(f['path']))
        if f['path'].lower() == 'default.xex':
            start = target
    if start is None:
        raise SystemExit('the package has no default.xex')
    return start


def disc_allowed(x):
    """Whether the XEX's allowed media types include a disc, which the Game folder is to the 360."""
    sec, = struct.unpack_from('>I', x.d, 16)
    return bool(struct.unpack_from('>I', x.d, sec + 0x17c)[0] & 4)


def use_package(data, out):
    """Leaves the Arcade package in Game, as DefaultPackage, which XAM starts before default.xex, and takes the
    loose files out again: their XEX only starts from a package."""
    import og
    for f in (out / 'Game').iterdir():
        if f.name != '$TitleUpdate':
            og.remove(f)
    (out / 'Game/DefaultPackage').write_bytes(data)


def launch_arguments(x, extra):
    """One option per line, as the Windows emulator reads them."""
    return '\n'.join([*LAUNCH, f'mediaId={x.media_id:08x}-0000-0000-0000-0000{x.title_id:08x}',
                      f'titleId={x.title_id:08X}', *extra]) + '\n'


def copy_tree(src, dst):
    shutil.copytree(src, dst, dirs_exist_ok=True)


def set_config(out):
    config = out / 'MicrosoftGame.config'
    text = config.read_text(encoding='utf-8-sig')
    for old, new in [('Identity Name="FuelRodOGPC"', f'Identity Name="{IDENTITY}"'),
                     ('DefaultDisplayName="FuelRod OG"', f'DefaultDisplayName="{NAME}"'),
                     (f'Description="{OG_DESCRIPTION}"', f'Description="{DESCRIPTION}"'),
                     ]:
        if text.count(old) != 1:
            raise SystemExit(f'{config}: no {old}')
        text = text.replace(old, new)
    config.write_text(text, encoding='utf-8')
    manifest = out / 'appxmanifest.xml'
    text = manifest.read_text(encoding='utf-8')
    for old, new in [('Identity Name="FuelRodOGPC"', f'Identity Name="{IDENTITY}"'),
                     ('<DisplayName>FuelRod OG</DisplayName>', f'<DisplayName>{NAME}</DisplayName>'),
                     (f'<Description>{OG_DESCRIPTION}</Description>', f'<Description>{DESCRIPTION}</Description>'),
                     (f' Description="{OG_DESCRIPTION}"', f' Description="{DESCRIPTION}"')]:
        if text.count(old) != 1:
            raise SystemExit(f'{manifest}: no {old}')
        text = text.replace(old, new)
    manifest.write_text(text, encoding='utf-8')
    menu = out / 'EmuMenu' / 'EmuMenuLaunchArguments.txt'
    lines = [f'titlename={NAME}' if l.startswith('titlename=') else l for l in menu.read_text().splitlines()]
    menu.write_text('\n'.join(lines) + '\n')


def makepri():
    """makepri.exe: the one MAKEPRI names, else the newest Windows SDK's."""
    found = [os.environ['MAKEPRI']] if os.environ.get('MAKEPRI') else sorted(glob.glob(MAKEPRI_GLOB))
    if not found or not Path(found[-1]).is_file():
        raise SystemExit('makepri.exe is missing: install the Windows SDK, or set MAKEPRI to the file')
    return Path(found[-1])


def make_pri(out):
    """resources.pri: the shown name and the logos, for the identity FuelRodPC."""
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / 'src'
        (src / 'strings/en-US').mkdir(parents=True)
        shutil.copy2(out / 'appxmanifest.xml', src / 'appxmanifest.xml')
        for logo in ('Logo.png', 'SmallLogo.png', 'StoreLogo.png', 'SplashScreen.png'):
            shutil.copy2(out / logo, src / logo)
        (src / 'strings/en-US/Resources.resw').write_text(
            '<?xml version="1.0" encoding="utf-8"?>\n<root>\n'
            '  <resheader name="resmimetype"><value>text/microsoft-resx</value></resheader>\n'
            '  <resheader name="version"><value>2.0</value></resheader>\n'
            f'  <data name="DisplayName" xml:space="preserve"><value>{NAME}</value></data>\n</root>\n',
            encoding='utf-8')
        config = Path(tmp) / 'priconfig.xml'
        tool = makepri()
        subprocess.run([tool, 'createconfig', '/cf', config, '/dq', 'en-US', '/o'], check=True, capture_output=True)
        r = subprocess.run([tool, 'new', '/pr', src, '/cf', config, '/mn', src / 'appxmanifest.xml',
                            '/of', out / 'resources.pri', '/o'], capture_output=True, text=True)
        if r.returncode:
            raise SystemExit(r.stdout + r.stderr)


def build(out=OUT):
    if not KERNELX.is_file():
        raise SystemExit(f'{KERNELX} is missing: run kernelx\\build.cmd first')
    if out.exists():
        raise SystemExit(f'{out} is there already')
    out.mkdir()
    for item in PC_BASE.iterdir():
        name = item.name.lower()
        if name in PC_LEAVE_OUT or name.startswith(('xeo3_', 'xefu_')):
            continue
        (copy_tree if item.is_dir() else shutil.copy2)(item, out / item.name)
    for top in SYSTEM:
        copy_tree(ONE_BASE / top, out / top)
    dlls = sorted(ONE_BASE.glob('xeo3_*.dll'))
    for f in dlls:
        (out / f.name).write_bytes(pc_version(f.read_bytes(), f.name))
    shutil.copy2(KERNELX, out / 'kernelx.dll')
    for art in ('Logo.png', 'SmallLogo.png', 'StoreLogo.png', 'WideLogo.png', 'SplashScreen.png', 'BootAnim.mp4'):
        shutil.copy2(ONE_BASE / art, out / art)
    shutil.copy2(FUELROD / 'Images/Default.ico', out / 'Default.ico')   # the window's icon: the logo with the 360 banner
    (out / 'Game').mkdir()
    shutil.copy2(ONE_BASE / 'DVD/default.xex', out / 'Game/default.xex')   # the 360 dashboard
    (out / 'Game/README.txt').write_text(GAME_README)
    (out / 'LaunchArguments.txt').write_bytes(''.join(f'{o}\r\n' for o in LAUNCH).encode())
    set_config(out)
    make_pri(out)
    print(f'{out}: {len(dlls)} DLLs with version {VERSION:#x}, kernelx.dll, the 360 dashboard in Game')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--out', type=Path, default=OUT)
    build(p.parse_args().out.resolve())
