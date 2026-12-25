"""The changes to XAM's code that make_game.py --enhanced_xam makes, next to the Enrichment plugin.

XAM runs from its translation, two DLLs made ahead of time, so its code is changed there. Each change finds
the guest instructions it is about in xam.xex, then the code that the DLLs have for them.
set_skin also changes huduiskin.xex, so that Enrichment's pop-up can
have the memory unit icon.

ping   System link: XAM drops a key exchange from another 360 that took more than 30 ms (CXnIp::
       IpRecvKeyExXbToXb), so system link only works on a local network. freeBOOT, DashLaunch's pingpatch
       and FreeMyXe take out the compare, so that cr6 keeps the "equal" of the test before it and the
       branch to the drop is never taken. XAM 2.0.17003, the emulator's: 81755448."""
import re
import shutil
import subprocess
import tempfile
from pathlib import Path
from xam_changes import find
from xex import Xex

# lwz r10, C4h(r24) / lwz r11, 46Ch(r11) / lwz r11, 10h(r11) / subf r11, r10, r11 / cmplwi cr6, r11, 30 / bgt cr6
PING = bytes.fromhex('815800c4 816b046c 816b0010 7d6a5850 2b0b001e 4199')
PING_COMPARE = 16                       # from PING to the cmplwi
# Microsoft's main DLL joins the compare and the branch: cmp e?x, 1Eh / setb, sete, seta into cr6 /
# cmp e?x, 1Fh / jae to the drop. It is the only compare with 30 after a load of the time at 815F046Ch.
MAIN = re.compile(rb'\x6c\x04\x5f\x81.{0,40}?(\x83[\xf8-\xff]\x1e\x0f\x92\x43\xd8\x0f\x94\x43\xda\x0f\x97\x43\xd9'
                  rb'\x83[\xf8-\xff]\x1f\x0f\x83....)', re.S)
NOP = b'\x90'

DESCRIPTIONS = {'ping': 'System link without the 30 ms ping limit',
                'bridge': 'Network bridge over UDP 3074 for xbdm'}


def ping_limit(code, image):
    compare = find(image, PING) + PING_COMPARE
    if compare in code.table:
        # the DLL with one piece per instruction: three cmp/setcc pairs into cr6, a copy of XER's SO bit, jmp
        at, room = code.piece(compare)
        piece = code.data[at:at + room]
        assert piece.count(b'\x1e\x0f') == 3 and piece[-5] == 0xe9, 'not the compare I know'
        return [(at, NOP * (room - 5))]
    found = list(MAIN.finditer(code.data))
    assert len(found) == 1, f'the ping check is in {len(found)} places'
    return [(found[0].start(1), NOP * len(found[0].group(1)))]


def bridge(code, image):
    """No change to XAM's code: Enrichment and startup/network.h do it, when Enrichment.ini
    lists it. tools/bridge.py is the PC side."""
    return []


CHANGES = {'ping': ping_limit, 'bridge': bridge}


def changes(code, image):
    return [c for change in CHANGES.values() for c in change(code, image)]


# Enrichment's pop-up uses type 18, the memory unit icon, whose text is string 147 of the pop-up strings in
# huduiskin.xex: "Please reinsert memory unit", with no place for a text of its own. It becomes "%s".
SKIN = 'Flash/huduiskin.xex'
SKIN_BACKUP = 'huduiskin.original.xex'          # in the package's root, so that the 360 does not see it
TABLE = re.compile(rb'XUIS\x02\x02(....)(..)', re.S)
SKIN_STRING, SKIN_OLD, SKIN_NEW = 147, b'Please reinsert memory unit', b'%s'


def skin_text(data, new=None):
    """String 147 of the pop-up strings in a huduiskin.xex; with new, the data with it changed (the table
    keeps its size: the bytes it frees go to its end)."""
    for m in TABLE.finditer(data):
        start, size, count = m.start(), int.from_bytes(m[1], 'big'), int.from_bytes(m[2], 'big')
        strings = data[start + 12:start + size].split(b'\0')
        if count == 297 and len(strings) > SKIN_STRING and strings[SKIN_STRING] in (SKIN_OLD, SKIN_NEW):
            if new is None:
                return strings[SKIN_STRING]
            strings[SKIN_STRING] = new
            body = b'\0'.join(strings[:count]) + b'\0'
            assert len(body) <= size - 12
            return data[:start + 12] + body.ljust(size - 12, b'\0') + data[start + size:]
    raise SystemExit('this huduiskin.xex is not one that I know how to change')


def set_skin(package, on, xextool):
    """With on, makes huduiskin.xex take the text of pop-up type 18, keeping the original in the package's
    root; without, puts the original back. The changed file is uncompressed, as the emulator takes it: its
    header, and so the name of its DLL pair, changes; the pair is a copy of the original's."""
    skin, backup = package / SKIN, package / SKIN_BACKUP
    pair = lambda x: [package / f'{x.dll_name}{end}' for end in ('.dll', '_no.dll')]
    if not on:
        if backup.exists():
            for dll in pair(Xex(skin)):
                dll.unlink(missing_ok=True)
            shutil.move(backup, skin)
        return
    if not backup.exists():
        shutil.copy2(skin, backup)
    with tempfile.TemporaryDirectory() as folder:
        plain = Path(folder) / 'huduiskin.xex'
        subprocess.run([xextool, '-c', 'u', '-o', plain, backup], check=True, capture_output=True)
        data = plain.read_bytes()
    skin.write_bytes(skin_text(data, SKIN_NEW))
    for old, new in zip(pair(Xex(backup)), pair(Xex(skin))):
        if not old.exists():
            raise SystemExit(f'{old.name} is needed and not there')
        shutil.copy2(old, new)


# The guide: the emulator's has three tabs (GuideMainEmulator.xur). Enrichment shows the full guide's scene,
# GuideMain.xur (four tabs), with some of its strings renamed, so that the tabs are Games, Home, Settings and
# Console Configuration. Tab 3 and 4 get Enrichment's own XUI classes: EnSettings (based on SettingsTabScene)
# takes out the Media buttons, EnConsole fills in the values. The scene keeps its size, so it can go where
# GuideMain.xur is in hud.xex's memory; the plugin checks the original before it writes.
GUIDE_FILE = 'Plugins/EnrichmentGuide.bin'
GUIDE_RENAMES = [(b'Games & Apps', b'Games'), (b'Media', b'Settings'), (b'Settings', b'Console Configuration'),
                 (b'MediaTabScene', b'EnSettings'), (b'SettingsTabScene', b'EnConsole'),
                 (b'Xbox Home', b'Leave Game')]


def xzp_files(image, start):
    """The files of the XUI package at start in an image: name -> (offset in the image, size)."""
    if image[start:start + 4] != b'XUIZ':
        raise SystemExit('hud.xex: no XUI package where I expect it')
    count = int.from_bytes(image[start + 0x14:start + 0x16], 'big')
    at, files = start + 0x16, {}
    for _ in range(count):
        size, offset, n = int.from_bytes(image[at:at + 4], 'big'), int.from_bytes(image[at + 4:at + 8], 'big'), image[at + 8]
        files[image[at + 9:at + 9 + n].decode('latin1')] = (offset, size)
        at += 9 + n
    return {name: (at + offset, size) for name, (offset, size) in files.items()}


# The Home tab: the emulator's guide has no Marketplace, but its Home tab offers "Connect to Xbox Live" (signed
# in) and "Download Profile" (signed out), which need Xbox Live. Its scenes get Enrichment's class EnHome,
# based on HomeTabScene, which takes those two buttons out. The emulator's own HomeTabEmulatorSignedInLocal.xur
# shows that HomeTabScene works without them.
HOME_SCENES = ['HomeTabEmulatorSignedIn.xur', 'HomeTabEmulatorSignedOut.xur']
HOME_RENAMES = [(b'HomeTabScene', b'EnHomeScene0')]


def renamed_scene(scene, renames=GUIDE_RENAMES):
    """A scene with renames in its string table (STRN: size, count, strings), same length."""
    at = scene.index(b'STRN')
    offset, size = int.from_bytes(scene[at + 4:at + 8], 'big'), int.from_bytes(scene[at + 8:at + 12], 'big')
    count = int.from_bytes(scene[offset + 4:offset + 6], 'big')
    strings = scene[offset + 6:offset + size].split(b'\0')[:count]
    assert all(strings.count(old) == 1 for old, _ in renames), 'not a scene I know'
    places = [strings.index(old) for old, _ in renames]
    for at, (_, new) in zip(places, renames):
        strings[at] = new
    body = b'\0'.join(strings) + b'\0'
    assert len(body) == size - 6, 'the renamed strings must keep the size of the table'
    return scene[:offset + 6] + body + scene[offset + size:]


def guide_file(hud):
    """Plugins/EnrichmentGuide.bin for a hud.xex: 'ENG2', where the name of the scene that the emulator's guide
    loads is, the number of scenes, then for each scene where it is in memory and its size, then for each the
    original and ours: GuideMain.xur, then the Home tab's."""
    x = Xex(hud)
    image = x.unpack()
    files = xzp_files(image, image.index(b'XUIZ\0\0\0\x03'))
    name = 'GuideMainEmulator.xur\0'.encode('utf-16be')
    if image.count(name) != 1:
        raise SystemExit('hud.xex: the name of the guide scene is not where I expect it')
    scenes = [('GuideMain.xur', GUIDE_RENAMES)] + [(s, HOME_RENAMES) for s in HOME_SCENES]
    head, body = [x.load_address + image.index(name), len(scenes)], b''
    for scene, renames in scenes:
        offset, size = files[scene]
        old = image[offset:offset + size]
        head += [x.load_address + offset, size]
        body += old + renamed_scene(old, renames)
    return b'ENG2' + b''.join(v.to_bytes(4, 'big') for v in head) + body


def ini_text():
    lines = '\n'.join(f'{name} = {DESCRIPTIONS[name]}' for name in CHANGES)
    return f'; written by make_game.py --enhanced_xam: its changes to XAM, which Enrichment.xex reports\n[enrichment]\n{lines}\n'
