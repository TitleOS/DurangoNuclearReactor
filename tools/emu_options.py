"""Lists the launch options that Emu.exe registers (the names it accepts in LaunchArguments.txt), and checks
options before they are written: at a wrong name or value the emulator ends without a word.
Works on Black's and Halo Reach's Emu.exe; the option setup code is at 0x14000b000-0x14000ffff.

  python tools/emu_options.py [Emu.exe]"""
import re, subprocess, sys
from pathlib import Path
from xeo3 import PE, SIDELOAD, objdump

# What the emulator does with a value, by option. An option that is not here takes a text that we do not check.
NUMBER, HEX, EITHER = 'a whole number', 'a hexadecimal number', 'a whole number, or a hexadecimal one with 0x'
DECIMAL, TRUE_FALSE = 'a number such as 0.5', ('true', 'false')
VALUES = {
    'resolution': ('720', '1080'), 'presentInterval': ('0', '1', '2'), 'resumeActionIfUserNotSignedIn': ('0', '1', '2'),
    'hostLatencyDetection': ('0', '1'), 'falsifyVizQuery': ('large', 'small', 'fail'),
    'xopageshadowmode': ('overwritewithmask', 'trackdirtypages'), 'xopagedirtymask': ('alldirty', 'nodirty'),
    'xopageflush': ('partial', 'full'), 'xosemaphoremode': ('idlecallbackalways', 'idlecallbackoncepercycle', 'thread'),
    **dict.fromkeys(('audioVolume', 'useHdr'), DECIMAL),
    **dict.fromkeys(('titleId', 'quirkTitleId', 'titleFlags', 'modifiedNexusPressMask'), HEX),
    **dict.fromkeys(('anisoThunderAdd', '4kDualResolveFormats', '4kUnscaledGuestSrvPitch', 'mirrorSaveFormats',
                     'mirrorLoadFormats', 'shaderCompilerTexValuePatchMode'), EITHER),
    **dict.fromkeys(('scaling', 'scalingMaxAgeFrames', 'aaBoostTargetMsaa', 'aaBoostMinPitch', 'blockedGeoId',
                     'zMirrorExtraBitsForceMode', 'heuristicKickoff', 'upscaledSurfacesHostTiledMinPitch',
                     'disableAudioAfterResumeMsec', 'mftbTicksPerSecond', 'xuidOfJoiner', 'xuidToJoin',
                     'sessionId'), NUMBER),
    **dict.fromkeys(('xopagemapcache', 'xoedramdeferredflush', 'xoforcefrontbuffershadow', 'xoshaderaccuratehilo1',
                     'xoshaderaccuratecubemap', 'xonopillarbox', 'xoresolvedirtygso', 'xovisqueryincompute',
                     'xosubrangecopyrect', 'xoallowtitletoskipresolves', 'xoCropOverscan', 'xofastpagetableflush',
                     'xoBorderColorAlwaysBlackOrWhite', 'xoDisablePrimitiveMerge', 'xonocopybacks',
                     'usecalibratedgamepadrumble'), TRUE_FALSE),
}
PATTERNS = {NUMBER: r'\d+', HEX: r'(0x)?[0-9A-Fa-f]{1,8}', DECIMAL: r'\d+(\.\d+)?', EITHER: r'\d+|0x[0-9A-Fa-f]+'}
REFUSED = {'mu0': 'this emulator has no memory units and stops', 'mu1': 'this emulator has no memory units and stops'}


def options(path=SIDELOAD / 'Emu.exe'):
    """{name: whether it takes a value}. The setup code loads each name into rdx and then calls one of two
    functions: one for options with a value, such as titleId, and one for switches, such as noNet."""
    pe = PE(path)
    text = subprocess.run([objdump(), '-d', '-M', 'intel', '--no-show-raw-insn', '--start-address=0x14000b000',
                           '--stop-address=0x140010000', pe.path], capture_output=True, text=True, check=True).stdout
    calls, name = {}, None              # name: the function called next
    for m in re.finditer(r'lea\s+rdx,.*# 0x([0-9a-f]+)|call\s+0x([0-9a-f]+)', text):
        if m[2]:
            if name:
                calls.setdefault(name, m[2])
            name = None
            continue
        try:
            name = pe.cstr(int(m[1], 16) - pe.base)
        except ValueError:              # not in the file, or not text
            name = None
    try:
        value, switch = calls['titleId'], calls['noNet']
    except KeyError:
        raise SystemExit(f'{path}: found no launch options; is this a back-compat Emu.exe?')
    return {n: f == value for n, f in calls.items() if f in (value, switch)}


def check(option, known, argument='--option'):
    """Stops with an explanation if the emulator would not accept this NAME or NAME=VALUE."""
    def no(why):
        raise SystemExit(f'{argument} {option}: {why}')
    name, equals, value = option.partition('=')
    if '&' in option or '?' in option:
        no('give one option at a time')
    if name not in known:
        close = [n for n in known if n.lower() == name.lower()]
        no('this Emu.exe has no such option' + (f'; did you mean {close[0]}?' if close else ''))
    if name in REFUSED:
        no(REFUSED[name])
    if not known[name]:
        if equals:
            no(f'{name} is a switch and takes no value')
        return
    if not value:
        no(f'{name} needs a value: {name}=...')
    allowed = VALUES.get(name)
    if isinstance(allowed, tuple) and value not in allowed:
        no('the value must be ' + ' or '.join(allowed))
    if isinstance(allowed, str) and not re.fullmatch(PATTERNS[allowed], value):
        no(f'the value must be {allowed}')


def describe(name, takes_value):
    allowed = VALUES.get(name, 'text')
    return name + (f'=   {allowed if isinstance(allowed, str) else " or ".join(allowed)}' if takes_value else '')


if __name__ == '__main__':
    if {'-h', '--help'} & set(sys.argv[1:]):
        sys.exit(__doc__)
    known = options(*map(Path, sys.argv[1:2]))
    print(f'{len(known)} options, {sum(known.values())} of them with a value')
    print('\n'.join(describe(n, known[n]) for n in sorted(known, key=str.lower)))
