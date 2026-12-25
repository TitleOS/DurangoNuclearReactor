"""Makes a 360 game ready for FuelRod: translates its XEX and writes the launch arguments.

  python tools/make_game.py <game.xex> --profile FILE [--package FOLDER] [other options below]
  python tools/make_game.py --pc <game.xex> --profile FILE [--include_tu] [--package FOLDER] [--pc-package FOLDER]
  python tools/make_game.py --blades FOLDER [--package FOLDER] [--blades-package FOLDER]
  python tools/make_game.py --blades FOLDER --pc [--package FOLDER] [--blades-package FOLDER]
  python tools/make_game.py --og FOLDER [--package FOLDER] [--og-package FOLDER] [--allow_og_net] [--widescreen]
                                            [--texture-check]

Writes to the package folder (default: FuelRod-Sideload next to this repository):
  xeo3_<hash>.dll and xeo3_<hash>_no.dll   the translated code; the emulator finds them by name. Other XEXs
                                           in the game's folder, modules that the game loads, get a pair too
  LaunchArguments.txt                      starts this game; the previous one becomes LaunchArguments.old.txt
  AppxManifest.xml, appdata.bin            the package's identity becomes FuelRod<title ID>-GAM0, the name the
                                           kit shows "FuelRod <game>", and the publisher TitleOS
  Logo.png, SmallLogo.png, StoreLogo.png   the game's icon from Xbox Unity, if it knows the title

  --package FOLDER   the FuelRod package to write to
  --dvd PATH         the game's folder inside the package, for example Games\\XeXMenu. Not needed if the
                     XEX is already in the package.
  --scale N          the GPU draws N times as wide and as high (2, 3 or 4). May cost speed.
  --resolution N     the screen size that the game is told about: 720 or 1080. Normally 1080.
  --option O         adds a launch option, for example --option fxaa or --option audioVolume=0.5. Can be given
                     more than once. tools/emu_options.py lists them.
  --one-x-option O   the same, only for the Xbox One X, where it comes after the others and wins. These
                     go to ScorpioLaunchArguments.txt. For a higher resolution there:
                     --one-x-option scaling=2 --one-x-option scalingResolutions=0x0
  --arguments-only   only write LaunchArguments.txt, to switch to a game that was translated before. Keeps
                     the package's identity, name and logos, since one package can hold many games.
  --keep-identity    keeps the package's identity, name and logos. A new identity makes the kit install the
                     package as a new app, next to the old one. Saves are not lost: all packages share
                     the emulated hard disk.
  --name NAME        the name the kit shows, after "FuelRod": --name "Ultimate Alliance 2" gives
                     "FuelRod Ultimate Alliance 2". Without it the game's own name is used, from its XEX,
                     else from Xbox Unity, else the title ID. Also works with the two options above.
  --profile FILE     needed for a 360 game: signs in this 360 profile when the game starts. Games cannot save
                     without one, and the emulator has none of its own unless Xbox Live supplies it. FILE is the
                     profile as copied from a 360: Content\\<XUID>\\FFFE07D1\\00010000\\<XUID>. It goes to the
                     package's HDD folder, see below. Later runs use the one that is there, if it is the only one.
                     Also skips "Getting your Xbox 360 info".
  --skip-profile     makes the package without a profile, for programs that do not save, such as XeXMenu. Skips
                     "Getting your Xbox 360 info" too. With an original Xbox game (--og) it does only that:
                     those need no 360 profile.
  --include_tu       asks Xbox Unity for the game's newest title update (by title ID, nothing else is sent), for
                     the XEX's media ID and version, and puts it in the game's folder, under
                     $TitleUpdate\\<title ID>, where XAM finds it. The patched game needs DLLs of its own;
                     they are made too. tools/title_update.py has the details. Without this option an
                     update that is already there stays.
  --delete_from_hdd PATH
                     deletes this file from the package's emulated hard disk when the package starts, before
                     the HDD folder is copied: for a file that the 360 itself cannot remove, such as a title
                     update below Content. PATH starts at the top of that disk, for
                     example Content\\0000000000000000\\4156082F\\000B0000\\tu00000001_00000000. It is added
                     to the package's HDD-delete.txt, which keeps it until that file is edited or deleted.
                     Can be given more than once.
  --plugin FILE      a 360 plugin to load before the game. It goes to the package and into its plugins.ini,
                     see below. Can be given more than once.
  --enhanced_xam     adds Enrichment, FuelRod's own plugin, and the freeBOOT/RGH changes to XAM that come with
                     it: for now system link without the 30 ms ping limit, a network bridge over UDP 3074
                     for xbdm (tools/bridge.py on the PC), a Console Configuration tab in the guide, and no
                     Xbox Live buttons on its Home tab.
                     Without this option they are taken out again.
  --pc               makes a package for the Windows emulator from a 360 game: a new one, from FuelRod-Sideload-PC (or
                     the PC package given with --package), which stays as it is. The game's folder, the one with
                     the XEX in it, is copied to the package's Game folder, and the profile to its HDD folder. For an
                     Xbox Live Arcade game, give its package (type 000D0000) instead of a XEX. Start
                     the package's Emu.exe. Saves stay on the PC, in %LOCALAPPDATA%\\FuelRodPC, and there is no Xbox
                     Live. LaunchArguments.txt has noNet, noCS and xma, which turns on the game's XMA sound. Only
                     --profile, --skip-profile, --include_tu, --name, --option, --plugin, --enhanced_xam and --pc-package
                     go with it. With --enhanced_xam, Enrichment is the first plugin.
  --pc-package FOLDER  where the PC package goes; normally FuelRod-Sideload-PC-<title ID> next to the template.
                     Whatever is there is replaced, except its profile and the game, which is brought up to date.
  --blades FOLDER    instead of a game: a new package that boots the 360's first dashboard, 2.0.1888.0
                     ("Blades"), shown on the kit as "FuelRod Blades 1888". FOLDER holds the files of the
                     1888 system update, extracted: xam.xex, dash.xex, the other system XEXs and the .xtt
                     fonts. The package is made from the FuelRod package (--package), which stays as it is,
                     without its games and plugins: 1888's XAM has other addresses. tools/blades.py says
                     what else it takes. --scale, --resolution, --option, --one-x-option, --name and
                     --verbose work with it too.
                     With --pc, the package is for the Windows emulator, from FuelRod-Sideload-PC; then only
                     --name and --option go with it.
  --blades-package FOLDER  where the Blades package goes; normally FuelRod-Sideload-Blades next to the
                     FuelRod package, or FuelRod-Sideload-PC-Blades with --pc. Whatever is there is replaced.
  --og FOLDER        instead of a 360 game: a new package for an original Xbox game, run by the emulator's
                     original Xbox mode (fusion). FOLDER is the game, extracted, with default.xbe in it; it is
                     copied to the package's DVD folder. For an XBE with another name, give the XBE: its
                     folder is copied, and the XBE is also copied to default.xbe, which the emulator starts. Its code is translated by reactor xbe. The package is
                     made from FuelRod-Sideload-OG (or the package given with --package), which stays as it is,
                     without its 360 games, plugins, Enrichment and XAM changes. It gets the original Xbox kernel
                     from that package's Flash folder (or --og-kernel), a
                     change to xefu.xex's DLL so that patched XBEs load, and the identity FuelRod<title ID>-GAM0.
                     The network is off (noNet). tools/og.py has the details. --scale, --resolution, --option,
                     --one-x-option, --name, --skip-profile, --delete_from_hdd and --verbose can be given too;
                     of those only --verbose has been tried on the kit with an original Xbox game.
                     With a PC package as --package (FuelRod-Sideload-OG-PC), it makes a package for the
                     Windows emulator instead, in FuelRod-Sideload-OG-PC-<title ID>: the game goes to its Game
                     folder, the DLL is built with reactor xbe --pc --fixed-hardware, and LaunchArguments.txt has
                     fusion, noNet and noCS (saves stay on the PC, no Xbox Live). Start its Emu.exe. Only --name,
                     --option, --allow_og_net (not tried on PC) and --og-package go
                     with it. The dashboard (xboxdash.xbe) gets the identity FuelRodOGPCDash and Start.cmd,
                     which copies its drive C: to the emulated hard disk: start that instead of Emu.exe.
  --og-package FOLDER  where the original Xbox package goes; normally FuelRod-Sideload-OG-<title ID> next to the
                     FuelRod package. Whatever is there is replaced, except the game in its DVD folder, which is
                     only brought up to date.
  --og-kernel FOLDER the Flash folder of a Microsoft backward-compatible original Xbox package, for its
                     xboxkrnlce.bin and .hvdata. Normally the package's own Flash folder, which has that kernel
                     in FuelRod-Sideload-OG. A PC package has its own kernel and takes no --og-kernel.
  --allow_og_net     leaves the network on for an original Xbox game (no noNet), for system link.
  --widescreen       with --og: the game's picture fills a widescreen display. Without it, the emulator shows a
                     standard-definition picture (480 lines) at 4:3 with bars at the sides; games that run
                     in HD (720p, 1080i) fill it anyway. Right for games that have a widescreen setting of
                     their own; a game made only for 4:3 is stretched. Without this option it is taken out.
  --texture-check    with --og: fixes pictures that show the wrong image (noise, scrambled text, parts of other
                     pictures), as in The Simpsons Hit & Run's menus. The emulator keeps converted copies of the
                     game's textures and misses it when the game loads a new picture where an old one was; with
                     this option it checks every texture's contents again. Without this option it is taken out.
  --fps-counter      shows the frames per second in the top left of the picture, for 360 and original Xbox
                     games: startup/fps.h counts the emulator's presents. Without this option it is taken out.
  --memory-dump      for finding out what a game left in memory: tools/memory_dump.py asks the package for a
                     copy of the guest's memory while it runs. Without this option it is turned off.
  --verbose          for finding out why a game does not run: the emulator writes its own log, its faults,
                     what its threads do and network frames to the console's debug output. Slower. tools/read_log.py
                     explains the addresses. Without --verbose the package is set back to normal.

The emulator starts default.xex in the dvd folder. One package can hold many games, each in a folder of
its own with its DLL pair next to Emu.exe; LaunchArguments.txt says which one starts.

If the package has a folder HDD, its contents are copied to the emulated hard disk whenever a game
starts, for example HDD\\Content\\0000000000000000\\<title ID>\\... for add-ons. A file below Content that
is already on the hard disk is left alone, so saves and the profile's progress stay.

plugins.ini in the package lists the 360 modules to load before a game, one per line, as
"Plugins\\name.xex" or "anything = Plugins\\name.xex". A line that starts with ; is off. Run this tool again after
adding a line: a listed plugin without its DLL pair stops the emulator. Plugins that only load from
the 360's system flash are in Flash instead of Plugins; --plugin sees to that."""
import argparse, shutil, struct, subprocess, sys, tempfile
from pathlib import Path, PureWindowsPath
import blades, emu_options, enrichment, og, package_identity, pc360, title_update, vgpu
from reactor import build_dll, build_reactor
from xam_changes import change_xam
from xbdm_id import set_microsoft_id
from xeo3 import KERNEL_DLL, REPO, SIDELOAD, WORK
from xex import Xex
from xex_signature import public_keys, signer

LOADER = REPO / 'loader/XamUIAutomation.xex', REPO / 'loader/launch.xex'
ENRICHMENT = REPO / 'enrichment/Enrichment.xex'
FLASH_ONLY = 0x20                     # allowed media types in the XEX: system flash
DEFAULT_OPTIONS = ('disableAudioOnConstrained', 'insecureUtilityDrive')     # as in Halo Reach's package
ALL_SIZES = 'scalingResolutions=0x0'      # what --scale enlarges; the emulator itself uses 0x0 for original Xbox games


def xextool():
    tool = SIDELOAD / 'Flash/xextool.exe'               # not part of this repository
    if not tool.exists():
        raise SystemExit(f'{tool} is needed and not there')
    return tool


def unpacked(x, path):
    """The image inside a XEX. xextool undoes the encryption."""
    if not x.encryption:
        return x.unpack()
    with tempfile.TemporaryDirectory() as folder:
        plain = Path(folder) / 'plain.xex'
        subprocess.run([xextool(), '-e', 'u', '-o', plain, path], check=True, stdout=subprocess.DEVNULL)
        copy = Xex(plain)
        if copy.encryption:
            raise SystemExit(f'xextool did not decrypt {path}')
        return copy.unpack()


def dvd_folder(xex, package, given):
    """The value for dvd=: the game's folder relative to the package."""
    if xex.parent.is_relative_to(package) and xex.parent != package:
        inside = PureWindowsPath(xex.parent.relative_to(package))
        if given and PureWindowsPath(given) != inside:
            raise SystemExit(f'--dvd {given}: the XEX is in {inside}')
        return str(inside)
    if not given:
        raise SystemExit('the XEX is not inside a folder of the package, so --dvd has to say where the game will be')
    path = PureWindowsPath(given)
    if path.is_absolute() or path.drive or '..' in path.parts:
        raise SystemExit(f'--dvd {given}: give a folder relative to the package')
    if not (package / path / 'default.xex').exists():
        print(f'note: copy the game to {package / path}; there is no default.xex there yet')
    return str(path)


def read_profile(path):
    """A 360 profile's bytes, or SystemExit."""
    if not path.is_file():
        raise SystemExit(f'--profile {path}: there is no such file')
    data = path.read_bytes()
    if data[:4] != b'CON ' or data[0x344:0x348].hex() != '00010000' or data[0x360:0x364].hex() != 'fffe07d1':
        raise SystemExit(f'--profile {path}: this is not a 360 profile')
    return data


def game_profile(a, package):
    """The profile that a 360 game is signed in with: --profile, else the one in the package. None only with
    --skip-profile. A game cannot save without a profile, so there has to be one."""
    if a.profile:
        return read_profile(a.profile)
    if a.skip_profile:
        return None
    found = sorted(f for f in (package / 'HDD/Content').glob('*/FFFE07D1/00010000/*') if f.is_file())
    if len(found) == 1:
        return read_profile(found[0])
    if found:
        raise SystemExit('the package has more than one 360 profile; say which one to sign in:\n' +
                         '\n'.join(f'  --profile "{f}"' for f in found))
    raise SystemExit('a 360 game needs a 360 profile: without one it cannot save, and the package has none. Copy '
                     'yours from a 360\'s hard disk or USB stick, Content\\<XUID>\\FFFE07D1\\00010000\\<XUID>, and '
                     'give it with --profile FILE. For a program that does not save, give --skip-profile')


def add_profile(data, package):
    """Puts a 360 profile where the 360 looks for it on its hard disk. Returns its XUID."""
    xuid = data[0x371:0x379]
    name = xuid.hex().upper()
    target = package / 'HDD/Content' / name / 'FFFE07D1/00010000' / name
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(data)
    return xuid


def add_plugin(plugin, package):
    """Copies a plugin to the package and lists it in plugins.ini, unless it is there already."""
    x = Xex(plugin)
    media, = struct.unpack_from('>I', x.d, struct.unpack_from('>I', x.d, 0x10)[0] + 0x17c)
    folder = 'Flash' if media == FLASH_ONLY else 'Plugins'
    target = package / folder / plugin.name
    if folder == 'Flash' and target.exists() and target not in listed_plugins(package):
        raise SystemExit(f'--plugin {plugin}: the package has a {target} of its own')
    target.parent.mkdir(exist_ok=True)
    target.write_bytes(x.d)
    if target not in listed_plugins(package):
        ini = package / 'plugins.ini'
        text = ini.read_text() if ini.exists() else '; 360 modules to load before the game. Run make_game.py after adding one.\n[plugins]\n'
        ini.write_text(text.rstrip('\n') + f'\n{plugin.stem} = {folder}\\{plugin.name}\n')


def set_enrichment(package, on):
    """Adds Enrichment.xex and the list of changes that it reports, or takes them out again."""
    plugin, ini = package / 'Plugins' / ENRICHMENT.name, package / 'Plugins/Enrichment.ini'
    if on:
        if plugin.exists() and plugin.read_bytes() != ENRICHMENT.read_bytes():         # an older build
            for dll in dll_pair(Xex(plugin), package):
                dll.unlink(missing_ok=True)
        add_plugin(ENRICHMENT, package)
        ini.unlink(missing_ok=True)     # written after XAM is changed: without it Enrichment reports a failure
        enrichment.set_skin(package, True, xextool())
        (package / enrichment.GUIDE_FILE).write_bytes(enrichment.guide_file(package / 'Flash/hud.xex'))
        return
    enrichment.set_skin(package, False, None)
    (package / enrichment.GUIDE_FILE).unlink(missing_ok=True)
    listing = package / 'plugins.ini'
    if listing.exists():
        lines = listing.read_text().splitlines()
        kept = [l for l in lines if l.strip()[:1] in (';', '#', '[') or
                PureWindowsPath(l.split('=', 1)[-1].strip()).name.lower() != plugin.name.lower()]
        if kept != lines:
            listing.write_text('\n'.join(kept) + '\n')
    if plugin.exists():
        for dll in dll_pair(Xex(plugin), package):
            dll.unlink(missing_ok=True)
        plugin.unlink()
    ini.unlink(missing_ok=True)


def listed_plugins(package):
    """The plugins in plugins.ini, read as the loader does."""
    ini, found = package / 'plugins.ini', []
    for line in ini.read_text().splitlines() if ini.exists() else []:
        line = line.strip()
        if line and line[0] not in ';#[' and (path := line.split('=', 1)[-1].strip()):
            found.append(package / PureWindowsPath(path))
    return found


def set_plugins(package, reactor, translate_one=None):
    """Translates the listed plugins and the loader, with translate() or translate_one. Returns whether there are
    any."""
    translate_one = translate_one or translate
    plugins = listed_plugins(package)
    for path in plugins:
        if not path.is_file():
            raise SystemExit(f'plugins.ini: there is no {path}')
        if path.name.lower() == 'xbdm.xex' and set_microsoft_id(path, xextool()):
            print(f"{path.name}: the package's copy now has the ID of Microsoft's, so that games can use it")
    for ours in LOADER:
        copy = package / ours.name
        if copy.exists() and not (plugins and copy.read_bytes() == ours.read_bytes()):      # gone or a new version
            for dll in dll_pair(Xex(copy), package):
                dll.unlink(missing_ok=True)
            copy.unlink()
        if plugins:
            shutil.copyfile(ours, copy)
    if not plugins:
        return False
    for path in [package / ours.name for ours in LOADER] + plugins:
        x = Xex(path)
        if not signer(x.d, list(public_keys())):
            raise SystemExit(f'{path} is not signed with the devkit or retail key, so the emulator will refuse it')
        if not all(dll.exists() for dll in dll_pair(x, package)):
            print(f'{path.name}:')
            translate_one(x, path, package, reactor)
    print('plugins: ' + ', '.join(p.name for p in plugins))
    return True


def launch_arguments(x, dvd, extra):
    """The emulator reads titleId as the 360's title ID. mediaId only ends up in its log, as a text of
    up to 39 characters; this one is the XEX's media ID and title ID in the usual GUID form."""
    media = f'{x.media_id:08x}-0000-0000-0000-0000{x.title_id:08x}'
    return '?' + '&'.join([*DEFAULT_OPTIONS, f'mediaId={media}', f'titleId={x.title_id:08X}', f'dvd={dvd}', *extra])


def extra_options(a, emu):
    """The launch options that the user asks for, checked: for every console, and for the One X only."""
    known = emu_options.options(emu)
    named = [f'resolution={a.resolution}'] if a.resolution else []
    if a.scale:
        named.append(f'scaling={a.scale}')
        if not any(o.startswith('scalingResolutions=') for o in a.option):
            named.append(ALL_SIZES)
    everywhere, one_x = named + a.option, a.one_x_option
    for argument, options in ('--option', everywhere), ('--one-x-option', one_x):
        names = [o.split('=')[0] for o in options]
        for o, name in zip(options, names):
            emu_options.check(o, known, argument)
            if name in ('dvd', 'titleId', 'mediaId'):
                raise SystemExit(f'{argument} {o}: this tool sets {name} itself')
            if names.count(name) > 1:
                raise SystemExit(f'{name} is given more than once')
        if argument == '--one-x-option':            # the One X gets both lists
            names += [o.split('=')[0] for o in everywhere]
        if 'scaling' in names and not {'scalingResolutions', 'fusion'} & set(names):
            raise SystemExit(f'{argument} scaling alone gives a black screen; add {argument} {ALL_SIZES}')
    return [o for o in everywhere if o not in DEFAULT_OPTIONS], one_x


def write_arguments(target, arguments):
    """Writes the file, or takes it away if there are no arguments. The one before is kept as .old.txt."""
    if target.exists() and target.read_text() != arguments:
        target.replace(target.with_suffix('.old.txt'))
    if arguments:
        target.write_text(arguments)
        print(f'{target}:\n  {arguments}')


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('xex', type=Path, nargs='?')
    p.add_argument('--package', type=Path)
    p.add_argument('--pc', action='store_true')
    p.add_argument('--pc-package', '--pc_package', type=Path)
    p.add_argument('--dvd')
    p.add_argument('--scale', type=int, choices=(2, 3, 4))
    p.add_argument('--resolution', type=int, choices=(720, 1080))
    p.add_argument('--option', action='append', default=[])
    p.add_argument('--one-x-option', action='append', default=[])
    p.add_argument('--arguments-only', action='store_true')
    p.add_argument('--keep-identity', action='store_true')
    p.add_argument('--name')
    p.add_argument('--skip-profile', action='store_true')
    p.add_argument('--profile', type=Path)
    p.add_argument('--plugin', type=Path, action='append', default=[])
    p.add_argument('--include_tu', '--include-tu', action='store_true')
    p.add_argument('--delete_from_hdd', '--delete-from-hdd', action='append', default=[], metavar='PATH')
    p.add_argument('--enhanced_xam', '--enhanced-xam', action='store_true')
    p.add_argument('--blades', type=Path)
    p.add_argument('--blades-package', type=Path)
    p.add_argument('--og', type=Path)
    p.add_argument('--og-package', '--og_package', type=Path)
    p.add_argument('--og-kernel', '--og_kernel', type=Path)
    p.add_argument('--allow_og_net', '--allow-og-net', action='store_true')
    p.add_argument('--widescreen', action='store_true')
    p.add_argument('--texture-check', '--texture_check', action='store_true')
    p.add_argument('--verbose', action='store_true')
    p.add_argument('--memory-dump', '--memory_dump', action='store_true')
    p.add_argument('--fps-counter', '--fps_counter', action='store_true')
    a = p.parse_args()
    package = (a.package or (pc360.OUT if a.pc else og.TEMPLATE if a.og else SIDELOAD)).resolve()
    emu = package / 'Emu.exe'
    if not emu.exists():
        raise SystemExit(f'{package}: not a FuelRod package, there is no Emu.exe')
    if a.blades and a.og:
        raise SystemExit('--blades and --og each make a package of their own: give one')
    if a.widescreen and not a.og:
        raise SystemExit('--widescreen is for original Xbox games: it goes with --og')
    if a.texture_check and not a.og:
        raise SystemExit('--texture-check is for original Xbox games: it goes with --og')
    if a.pc_package and not a.pc:
        raise SystemExit('--pc-package goes with --pc')
    if a.pc and a.blades:
        return make_blades_pc(a, package)
    if a.pc:
        return make_pc(a, package, emu)
    if og.is_pc(package) and not a.og:
        raise SystemExit(f'{package} is a PC package: give --pc for a 360 game, or --og for an original Xbox game')
    if a.blades:
        return make_blades(a, package, emu)
    if a.og:
        return make_og(a, package, emu)
    if a.blades_package:
        raise SystemExit('--blades-package goes with --blades')
    if a.og_package or a.allow_og_net:
        raise SystemExit('--og-package and --allow_og_net go with --og')
    if a.xex is None:
        raise SystemExit('give the game\'s XEX, or --blades')
    xex = a.xex.resolve()

    # check everything first: the translation takes a while
    x = Xex(xex)
    if x.title_id is None:
        raise SystemExit(f'{xex} has no title ID, so it is not a game')
    profile = game_profile(a, package)
    dvd = dvd_folder(xex, package, a.dvd)
    extra, one_x = extra_options(a, emu)
    if xex.name.lower() != 'default.xex':
        print(f'note: the emulator starts default.xex, so {xex.name} needs that name in the package')
    key = signer(xex.read_bytes(), list(public_keys()))
    print(f'title ID {x.title_id:08X}, media ID {x.media_id:08X}, signed with the {key} key' if key else
          'WARNING: not signed with the devkit or retail key, so the emulator will refuse this XEX')

    if a.include_tu and a.arguments_only:
        raise SystemExit('--include_tu translates the patched game, which --arguments-only leaves out')
    rename = not (a.arguments_only or a.keep_identity)
    if a.name is not None:
        package_identity.display_name(a.name)                 # stops here if it is empty
    if (rename or a.name) and not package_identity.MAKEPKG.exists():
        raise SystemExit(f'{package_identity.MAKEPKG} is missing; it makes appdata.bin for the new identity '
                         'or name. Install the GDK, or keep both with --keep-identity and no --name')

    reactor = build_reactor()
    if not a.arguments_only:
        translate(x, xex, package, reactor)
        translate_modules(xex, package, reactor, translate)
    updates = package / dvd / '$TitleUpdate' / f'{x.title_id:08x}'
    if a.include_tu:
        print(title_update.include(x, xex, package, dvd, reactor, translate, xextool()))
    elif updates.is_dir() and any(updates.iterdir()):
        print(f'note: {updates.relative_to(package)} has a title update, which XAM applies; delete it to play '
              'the game without it')
    for plugin in a.plugin:
        add_plugin(plugin.resolve(), package)
    set_enrichment(package, a.enhanced_xam)
    plugins = set_plugins(package, reactor)
    xuid = add_profile(profile, package) if profile else None
    change_xam(package, True, xuid, plugins, a.enhanced_xam)
    if a.enhanced_xam:
        (package / 'Plugins/Enrichment.ini').write_text(enrichment.ini_text())
        print('Enrichment: ' + ', '.join(enrichment.DESCRIPTIONS[c].lower() for c in enrichment.CHANGES) +
              '; a Console Configuration tab in the guide (View + Menu), '
              'and no Xbox Live buttons on its Home tab')
    else:
        print('tip: --enhanced_xam adds Enrichment, our plugin with freeBOOT/RGH patches: '
              'system link without the 30 ms ping limit, a network bridge for xbdm, '
              'a Console Configuration tab in the guide, '
              'and no Xbox Live buttons on its Home tab')
    if xuid:
        print(f'profile {xuid.hex().upper()} will be signed in')
    else:
        print('no 360 profile is signed in (--skip-profile), so games cannot save')
    add_deletions(package, a.delete_from_hdd)
    set_startup(package, a.verbose, plugins, dump=a.memory_dump, fps=a.fps_counter)
    fix_reader(package)
    write_arguments(package / 'LaunchArguments.txt', launch_arguments(x, dvd, extra))
    write_arguments(package / 'ScorpioLaunchArguments.txt', one_x and '?' + '&'.join(one_x))
    name = a.name
    if rename:
        old = package_identity.set_identity(package, x.title_id)
        new = package_identity.identity_name(x.title_id)
        print(f'identity {new}' + (f', was {old}: the kit will install this as a new app' if old else ''))
        line, unity_name = package_identity.set_icons(package, x.title_id)
        print(line)
        if name is None:
            name = x.title_name(unpacked(x, xex)) or unity_name
            if name is None:
                name = f'{x.title_id:08X}'
                print(f'note: {xex.name} does not say its name and Xbox Unity does not know it; '
                      'give one with --name')
    if name is not None or package_identity.MAKEPKG.exists():
        for line in package_identity.set_names(package, name):
            print(line)
    else:
        print(f'publisher name not checked: {package_identity.MAKEPKG} is missing')


def make_pc(a, base, emu):
    """--pc: a 360 game in a package of its own for the Windows emulator, see tools/pc360.py."""
    if a.og:
        raise SystemExit('--pc is for 360 games. For an original Xbox game, give --og with --package '
                         '..\\FuelRod-Sideload-OG-PC')
    xbox_one_only = {'--dvd': a.dvd, '--arguments-only': a.arguments_only, '--keep-identity': a.keep_identity,
                     '--delete_from_hdd': a.delete_from_hdd, '--verbose': a.verbose, '--memory-dump': a.memory_dump,
                     '--fps-counter': a.fps_counter, '--scale': a.scale, '--resolution': a.resolution,
                     '--one-x-option': a.one_x_option, '--blades-package': a.blades_package, '--og-package': a.og_package,
                     '--og-kernel': a.og_kernel, '--allow_og_net': a.allow_og_net}
    given = [name for name, value in xbox_one_only.items() if value]
    if given:
        raise SystemExit(f'--pc: these are only for the Xbox One so far: leave out {", ".join(given)}')
    if not pc360.is_template(base):
        raise SystemExit(f'{base} is not a PC package for 360 games; tools/pc360.py makes FuelRod-Sideload-PC')
    if a.xex is None:
        raise SystemExit("--pc: give the game's XEX")
    xex = a.xex.resolve()
    if not xex.is_file():
        raise SystemExit(f'{xex}: there is no such file')
    arcade = pc360.arcade_package(xex)
    if arcade is None:
        return make_pc_game(a, base, emu, xex)
    with tempfile.TemporaryDirectory() as folder:
        print(f'Arcade package: {arcade.display_name}')
        make_pc_game(a, base, emu, pc360.extract(arcade, Path(folder)), arcade.d, xex)


def make_pc_game(a, base, emu, xex, arcade=None, given=None):
    """The rest of --pc. For an Arcade game, xex is a copy from its package; the package's data and path come too."""
    x = Xex(xex)
    if x.title_id is None:
        raise SystemExit(f'{xex} has no title ID, so it is not a game')
    out = (a.pc_package or base.parent / f'FuelRod-Sideload-PC-{x.title_id:08X}').resolve()
    if out == base or base.is_relative_to(out) or out.is_relative_to(base):
        raise SystemExit(f'--pc-package {out}: that is the PC package, or in it; it has to stay as it is')
    if arcade is None and not pc360.disc_allowed(x):
        raise SystemExit(f'{xex} does not start from a disc, as Arcade games do not: give the game\'s package '
                         '(Content\\0000000000000000\\<title ID>\\000D0000\\...) instead of the XEX')
    if given and given.is_relative_to(out) or xex.is_relative_to(out) and xex.parent != out / 'Game':
        raise SystemExit(f'{given or xex} is in the package that is replaced; move the game out first')
    profile = game_profile(a, out)
    extra, _ = extra_options(a, emu)
    for o in extra:
        if o.split('=')[0] in ('fusion', *pc360.LAUNCH):
            raise SystemExit(f'--option {o}: --pc sets {", ".join(pc360.LAUNCH)} itself, and fusion is for original Xbox games')
    if a.name is not None:
        package_identity.display_name(a.name)
    key = signer(xex.read_bytes(), list(public_keys()))
    print(f'title ID {x.title_id:08X}, media ID {x.media_id:08X}, signed with the {key} key' if key else
          'WARNING: not signed with the devkit or retail key, so the emulator will refuse this XEX')
    reactor = build_reactor()
    pc360.copy_template(base, out)
    start = pc360.copy_game(xex, out)
    translate_pc(x, start, out, reactor)
    translate_modules(start, out, reactor, translate_pc)
    if a.include_tu:                                     # in Game\$TitleUpdate, where XAM looks first
        print(title_update.include(x, start, out, 'Game', reactor, translate_pc, xextool()))
    set_enrichment(out, a.enhanced_xam)                 # first, so that Enrichment is plugin 1
    for plugin in a.plugin:
        add_plugin(plugin.resolve(), out)
    plugins = set_plugins(out, reactor, translate_pc)
    xuid = add_profile(profile, out) if profile else None
    change_xam(out, True, xuid, plugins, a.enhanced_xam)
    if a.enhanced_xam:
        (out / 'Plugins/Enrichment.ini').write_text(enrichment.ini_text())
        print('Enrichment: ' + ', '.join(enrichment.DESCRIPTIONS[c].lower() for c in enrichment.CHANGES) +
              '; a Console Configuration tab in the guide, and no Xbox Live buttons on its Home tab')
    pc360.stage_plugins(out, plugins)
    print(f'profile {xuid.hex().upper()} will be signed in' if xuid else
          'no 360 profile is signed in (--skip-profile), so games cannot save')
    write_arguments(out / 'LaunchArguments.txt', pc360.launch_arguments(x, extra))
    title = a.name or x.title_name(unpacked(x, start)) or f"{x.title_id:08X}"
    if arcade:
        pc360.use_package(arcade, out)
    print(f'name: {og.set_pc_names(out, title)}')
    print(f'PC package: {out}; start Emu.exe in it. Saves go to %LOCALAPPDATA%\\FuelRodPC\\VirtualDrive')


def translate_pc(x, xex, package, reactor):
    """translate(), with the DLLs given the version number the Windows emulator takes, its own."""
    translate(x, xex, package, reactor)
    for dll in dll_pair(x, package):
        dll.write_bytes(pc360.pc_version(dll.read_bytes(), dll.name))


def translate_modules(xex, package, reactor, translate_one):
    """Translates the other XEXs in the game's folder: modules that the game loads itself, such as
    Data\\GameLogic.dll in Spider-Man: Edge of Time. Without their DLL pairs the emulator stops when the
    game loads one ("Failed to load precompiled dll"). Title updates are left to --include_tu."""
    for f in sorted(xex.parent.rglob('*')):
        if f == xex or not f.is_file() or '$TitleUpdate' in f.relative_to(xex.parent).parts:
            continue
        with open(f, 'rb') as s:
            if s.read(4) != b'XEX2':
                continue
        print(f'module {f.relative_to(xex.parent)}:')
        translate_one(Xex(f), f, package, reactor)


def make_blades(a, base, emu):
    """--blades: the 1888 dashboard in a package of its own, see tools/blades.py."""
    games_only = {'the XEX': a.xex, '--dvd': a.dvd, '--arguments-only': a.arguments_only,
                  '--keep-identity': a.keep_identity, '--skip-profile': a.skip_profile, '--profile': a.profile,
                  '--plugin': a.plugin, '--enhanced_xam': a.enhanced_xam, '--include_tu': a.include_tu}
    given = [name for name, value in games_only.items() if value]
    if given:
        raise SystemExit(f'--blades makes a package without a game: leave out {", ".join(given)}')
    out = (a.blades_package or base.parent / 'FuelRod-Sideload-Blades').resolve()
    if out == base or base.is_relative_to(out):
        raise SystemExit(f'--blades-package {out}: that is the FuelRod package, which has to stay as it is')
    extra, one_x = extra_options(a, emu)
    if a.name is not None:
        package_identity.display_name(a.name)
    if not package_identity.MAKEPKG.exists():
        raise SystemExit(f'{package_identity.MAKEPKG} is missing; it makes appdata.bin for the new identity')
    blades.check(a.blades.resolve())                 # before the translator is built, which takes a while
    reactor = build_reactor()
    blades.make(a.blades.resolve(), base, out, reactor, xextool(), unpacked, dll_pair)
    add_deletions(out, a.delete_from_hdd)
    set_startup(out, a.verbose, False, dump=a.memory_dump, fps=a.fps_counter)
    fix_reader(out)
    write_arguments(out / 'LaunchArguments.txt', blades.launch_arguments(DEFAULT_OPTIONS, extra))
    write_arguments(out / 'ScorpioLaunchArguments.txt', one_x and '?' + '&'.join(one_x))
    blades.set_package(out, a.name)
    print(f'Blades package: {out}')


def make_blades_pc(a, base):
    """--blades --pc: the 1888 dashboard for the Windows emulator, see tools/blades.py."""
    given = [name for name, value in {
        'the XEX': a.xex, '--dvd': a.dvd, '--arguments-only': a.arguments_only, '--keep-identity': a.keep_identity,
        '--skip-profile': a.skip_profile, '--profile': a.profile, '--plugin': a.plugin, '--enhanced_xam': a.enhanced_xam,
        '--include_tu': a.include_tu, '--delete_from_hdd': a.delete_from_hdd, '--verbose': a.verbose,
        '--memory-dump': a.memory_dump, '--fps-counter': a.fps_counter, '--scale': a.scale, '--resolution': a.resolution,
        '--one-x-option': a.one_x_option, '--pc-package': a.pc_package}.items() if value]
    if given:
        raise SystemExit(f'--blades --pc: leave out {", ".join(given)}')
    if not pc360.is_template(base):
        raise SystemExit(f'{base} is not a PC package for 360 games; tools/pc360.py makes FuelRod-Sideload-PC')
    out = (a.blades_package or base.parent / 'FuelRod-Sideload-PC-Blades').resolve()
    if out == base or base.is_relative_to(out) or out.is_relative_to(base):
        raise SystemExit(f'--blades-package {out}: that is the PC package, or in it; it has to stay as it is')
    if out.exists() and any(out.iterdir()) and not (out / 'Emu.exe').exists():
        raise SystemExit(f'--blades-package {out}: that folder is not a package, and everything in it would be replaced')
    extra, _ = extra_options(a, base / 'Emu.exe')
    for o in extra:
        if o.split('=')[0] in ('fusion', *pc360.LAUNCH):
            raise SystemExit(f'--option {o}: --pc sets {", ".join(pc360.LAUNCH)} itself, and fusion is for original Xbox games')
    if a.name is not None:
        package_identity.display_name(a.name)
    blades.check(a.blades.resolve())                 # before the translator is built, which takes a while
    reactor = build_reactor()
    blades.make_pc(a.blades.resolve(), base, out, reactor, xextool(), unpacked, dll_pair, extra)
    print(f'name: {og.set_pc_names(out, a.name or blades.NAME)}')
    print(f'Blades package for the PC: {out}; start Emu.exe in it. Its emulated hard disk is '
          f'%LOCALAPPDATA%\\{blades.PC_IDENTITY}\\VirtualDrive')


def make_og(a, base, emu):
    """--og: an original Xbox game in a package of its own, see tools/og.py."""
    if og.is_pc(base):
        return make_og_pc(a, base, emu)
    games_only = {'the XEX': a.xex, '--dvd': a.dvd, '--arguments-only': a.arguments_only,
                  '--keep-identity': a.keep_identity, '--profile': a.profile, '--plugin': a.plugin,
                  '--enhanced_xam': a.enhanced_xam, '--include_tu': a.include_tu, '--blades-package': a.blades_package}
    given = [name for name, value in games_only.items() if value]
    if given:
        raise SystemExit(f'--og makes a package for an original Xbox game: leave out {", ".join(given)}')
    game, kernel_source, start = a.og.resolve(), (a.og_kernel or og.kernel_source(base)).resolve(), og.START
    if game.is_file():                                  # the XBE itself, when it is not default.xbe
        game, start = game.parent, game.name
    x, kernel = og.check(game, base, kernel_source, start)
    out = (a.og_package or base.parent / f'FuelRod-Sideload-OG-{x.title_id:08X}').resolve()
    if out == base or base.is_relative_to(out) or out.is_relative_to(base):
        raise SystemExit(f'--og-package {out}: that is the FuelRod package, or in it; it has to stay as it is')
    if game.is_relative_to(out) and game != out / og.GAME:
        raise SystemExit(f'--og {game}: the game is in the package that is replaced; move it out first')
    extra, one_x = extra_options(a, emu)
    for o in extra + one_x:
        if o.split('=')[0] in ('fusion', 'noNet'):
            raise SystemExit(f'--option {o}: --og sets fusion itself, and noNet unless --allow_og_net is given')
    if a.name is not None:
        package_identity.display_name(a.name)
    if not package_identity.MAKEPKG.exists():
        raise SystemExit(f'{package_identity.MAKEPKG} is missing; it makes appdata.bin for the new identity')
    print(f'{x.title_name!r}, title ID {x.title_id:08X}, {x.kind} XBE; the emulator wants {x.dll_name}.dll')
    reactor = build_reactor()
    og.make(game, base, out, kernel_source, kernel, reactor, x.title_id, start, a.widescreen, a.texture_check)
    set_enrichment(out, False)                          # undoes Enrichment's change to huduiskin, if any
    change_xam(out, a.skip_profile)                      # undoes the XAM changes copied from the base
    if a.skip_profile:
        print('"Getting your Xbox 360 info" is skipped')
    add_deletions(out, a.delete_from_hdd)
    set_startup(out, a.verbose, False, kernel, a.memory_dump, a.fps_counter)
    fix_reader(out)
    write_arguments(out / 'LaunchArguments.txt', og.launch_arguments(x, a.allow_og_net, extra))
    write_arguments(out / 'ScorpioLaunchArguments.txt', one_x and '?' + '&'.join(one_x))
    if not a.allow_og_net:
        print('the network is off (noNet); --allow_og_net leaves it on')
    og.set_package(out, x, a.name)
    print(f'original Xbox package: {out}')



def make_og_pc(a, base, emu):
    """--og with a PC package (FuelRod-Sideload-OG-PC) as --package: a package for the Windows emulator."""
    xbox_one_only = {'the XEX': a.xex, '--dvd': a.dvd, '--arguments-only': a.arguments_only,
                     '--keep-identity': a.keep_identity, '--profile': a.profile, '--plugin': a.plugin,
                     '--enhanced_xam': a.enhanced_xam, '--include_tu': a.include_tu, '--blades-package': a.blades_package,
                     '--og-kernel': a.og_kernel, '--widescreen': a.widescreen, '--texture-check': a.texture_check,
                     '--skip-profile': a.skip_profile, '--delete_from_hdd': a.delete_from_hdd, '--verbose': a.verbose,
                     '--memory-dump': a.memory_dump, '--fps-counter': a.fps_counter, '--scale': a.scale,
                     '--resolution': a.resolution, '--one-x-option': a.one_x_option}
    given = [name for name, value in xbox_one_only.items() if value]
    if given:
        raise SystemExit(f'--package {base} is a PC package; these are for the Xbox One: leave out {", ".join(given)}')
    game, start = a.og.resolve(), og.START
    if game.is_file():
        game, start = game.parent, game.name
    x = og.check_pc(game, base, start)
    out = (a.og_package or base.parent / f'FuelRod-Sideload-OG-PC-{x.title_id:08X}').resolve()
    if out == base or base.is_relative_to(out) or out.is_relative_to(base):
        raise SystemExit(f'--og-package {out}: that is the PC package, or in it; it has to stay as it is')
    if game.is_relative_to(out) and game != out / og.PC_GAME:
        raise SystemExit(f'--og {game}: the game is in the package that is replaced; move it out first')
    extra, _ = extra_options(a, emu)
    for o in extra:
        if o.split('=')[0] in ('fusion', 'noNet', 'noCS'):
            raise SystemExit(f'--option {o}: the PC package sets fusion and noCS itself, and noNet unless '
                             '--allow_og_net is given')
    if a.name is not None:
        package_identity.display_name(a.name)
    print(f'{x.title_name!r}, title ID {x.title_id:08X}, {x.kind} XBE' +
          (f'; the emulator wants {x.dll_name}.dll' if x.kind in ('retail', 'none') else ''))
    reactor = build_reactor()
    identity = og.make_pc(game, base, out, reactor, start)
    write_arguments(out / 'LaunchArguments.txt', og.pc_launch_arguments(x, a.allow_og_net, extra))
    if not a.allow_og_net:
        print('the network is off (noNet); --allow_og_net leaves it on')
    print(f'name: {og.set_pc_names(out, a.name or x.title_name or f"{x.title_id:08X}")}')
    if (out / og.PC_START).is_file():
        print(f'PC package: {out}; start {og.PC_START} in it, not Emu.exe. Its hard disk is '
              f'%LOCALAPPDATA%\\{identity}\\VirtualDrive')
    else:
        print(f'PC package: {out}; start Emu.exe in it. Saves go to %LOCALAPPDATA%\\{identity}\\VirtualDrive')

def hdd_path(text):
    """A path on the emulated hard disk, as HDD-delete.txt has it, or SystemExit."""
    path = text.strip().replace('/', '\\').strip('\\')
    if not path or ':' in path or '..' in path or not path.isascii() or not path.isprintable() or path[0] == '#':
        raise SystemExit(f'--delete_from_hdd {text!r}: give a file\'s path from the top of the emulated hard disk, '
                         'such as Content\\0000000000000000\\<title ID>\\000B0000\\<file>')
    return path


def add_deletions(package, paths):
    """--delete_from_hdd: the start-up DLL deletes what HDD-delete.txt lists at every start."""
    listing = package / 'HDD-delete.txt'
    lines = listing.read_text(encoding='utf-8-sig').splitlines() if listing.exists() else []
    known = {line.strip().replace('/', '\\').strip('\\').lower() for line in lines}
    for path in map(hdd_path, paths):
        if path.lower() not in known:
            known.add(path.lower())
            lines.append(path)
    if paths:
        listing.write_text(''.join(line + '\r\n' for line in lines), encoding='ascii', newline='')
    files = [line.strip() for line in lines if line.strip() and not line.strip().startswith('#')]
    if files:
        print(f'{listing.name}: at every start, deletes {len(files)} file{"s" * (len(files) > 1)} from the '
              f'emulated hard disk: {", ".join(files)}. Edit or delete {listing.name} to stop that')


def fix_reader(package):
    """tools/vgpu.py: the graphics DLLs end a command buffer at a packet that runs past it."""
    for name in vgpu.fix(package):
        print(f'{name}: the command reader ends a buffer at a packet that runs past it')


def set_startup(package, verbose, plugins, kernel_dll=KERNEL_DLL, dump=False, fps=False):
    """startup/ takes the place of the kernel's DLL, which loads first, and calls the real one. For the
    original Xbox mode that is the original Xbox kernel's DLL."""
    kernel, real = package / f'{kernel_dll}.dll', package / 'fuelrod_kernel.dll'
    marker = package / 'dump.txt'                       # startup/dump.h: memory dumps on request
    if dump:
        marker.write_text('Memory dumps are on: see startup/dump.h and tools/memory_dump.py.\n')
    else:
        marker.unlink(missing_ok=True)
    counter = package / 'fps.txt'                       # startup/fps.h: the frame counter
    if fps:
        counter.write_text('The frame counter is on: see startup/fps.h.\n')
    else:
        counter.unlink(missing_ok=True)
    if verbose or plugins or dump or fps or (package / 'HDD').exists() or (package / 'HDD-delete.txt').exists():
        subprocess.run([REPO / 'startup/build.cmd', *['verbose'] * verbose], check=True, stdout=subprocess.DEVNULL)
        if not real.exists():
            kernel.rename(real)
        shutil.copyfile(WORK / 'startup/kernelx/startup.dll', kernel)
    elif real.exists():
        real.replace(kernel)
    if verbose:
        print('logging is on; run without --verbose to turn it off')
    if dump:
        print('memory dumps are on (tools/memory_dump.py); run without --memory-dump to turn them off')
    if fps:
        print('the frame counter is on; run without --fps-counter to turn it off')


def dll_pair(x, package):
    return package / f'{x.dll_name}.dll', package / f'{x.dll_name}_no.dll'


def translate(x, xex, package, reactor):
    image = unpacked(x, xex)
    main_dll, no_dll = dll_pair(x, package)
    with tempfile.TemporaryDirectory() as folder:
        pe, dll = Path(folder) / 'game.pe', Path(folder) / main_dll.name
        pe.write_bytes(image)
        print(build_dll(reactor, pe, dll, x.base, x.code_ranges(), x.import_thunks(image)), end='')
        # Every instruction has an entry in both. The emulator starts from the first, and looks in
        # the second for an address that it has to look up later.
        shutil.copyfile(dll, main_dll)
        shutil.copyfile(dll, no_dll)
    print(f'wrote {main_dll}\n      {no_dll}')


if __name__ == '__main__':
    main()
