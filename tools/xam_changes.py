"""Small changes to the two DLLs with XAM's translated code, for make_game.py.

--skip-profile  When a game starts, XAM looks for a 360 profile for every user signed in on the Xbox
                One. If one is missing, it runs Title.BackCompatDash.xex ("Getting your Xbox 360
                info") before the game, which downloads it. The change: nothing is ever missing.
--profile       XAM also signs in the 360 profiles of those users. It asks the emulator for the users
                and compares their XUIDs with the online XUID of each 360 profile. The changes: the
                answer is always one user, with the XUID of the given profile, and XAM compares with
                the profile's own XUID, which an offline profile has too.

--enhanced_xam  The changes in tools/enrichment.py, freeBOOT's patches, starting with the system link ping limit.

plugins.ini     At startup XAM can load a module named XamUIAutomation.xex, but skips that in the emulator
                (hardware type 7), and it does so after it has started the game. The changes: it does not
                skip it, and starts the game after it.

The package's Catalog000.bin has a hash for each code page of Microsoft's files, and the console
refuses a changed page (C0350006). It takes a DLL that does not point to the catalog, like our own,
so the pointer to it is cleared as well."""
import json, struct
from bisect import bisect_right
from xeo3 import TranslatedDll
from xex import Xex

SAVED = 'xam_changes.json'           # in the package: what the changed bytes were
SECURITY = 24 + 112 + 4 * 8          # PE header to the security directory, the pointer to the catalog

# Guest code to look for
LOOP = struct.pack('>4I', 0x3b9c0001, 0x3bde07d8, 0x2b1c0004, 0x4198ff84)   # the next of 4 records of 7D8h bytes
MFLR_R12 = struct.pack('>I', 0x7d8802a6)                                    # first instruction of a function
COMPARE = struct.pack('>3I', 0xe9610200, 0x7f2bd040, 0x419a0024)            # ld r11, 200h(r1) / cmpld r11, r26 / beq
USERS_CALL = -0x78                   # from COMPARE to the call that asks for the users
ONLINE, OWN = 0x200, 0x1d0           # where XAM has the profile's two XUIDs, from r1

TEST_SWITCH = struct.pack('>3I', 0x3d608e04, 0x3b600000, 0xe96b8630)         # in the function that loads the module
SKIP = struct.pack('>I', 0x419a0008)                                        # beq cr6: leave out the next instruction
REASON = struct.pack('>I', 0x7f83e378)                                      # mr r3, r28
SET_REASON = bytes.fromhex('488b4b60 48890b')                               # the same: mov rcx, [rbx+60h] / mov [rbx], rcx

# return 0: mov qword [rbx], 0 / mov ecx, [rbx-20h] / mov rdx, [rbx-10h] / ret
RETURN_0 = bytes.fromhex('48c70300000000 8b4be0 488b53f0 c3')


def find(image, code):
    at = image.find(code)
    if at < 0 or image.find(code, at + 1) >= 0:
        raise SystemExit('this xam.xex is not one that I know how to change')
    return at


class Code:
    """The translated code of one of XAM's DLLs, by offset in XAM's image."""
    def __init__(self, path):
        self.dll = TranslatedDll(path)
        self.data = open(path, 'rb').read()
        self.table = dict(self.dll.table)
        self.starts = sorted(set(self.table.values()))

    def piece(self, guest):
        """(offset in the file, size) of the code that starts with this guest instruction."""
        rva = self.table[guest]
        return self.dll.off(rva), self.starts[bisect_right(self.starts, rva)] - rva


def skip_check(code, image):
    at, room = code.piece(image.rindex(MFLR_R12, 0, find(image, LOOP)))
    assert room >= len(RETURN_0)
    return [(at, RETURN_0)]


def sign_in(code, image, xuid):
    compare = find(image, COMPARE)
    call, = struct.unpack_from('>I', image, compare + USERS_CALL)
    assert call >> 26 == 18 and call & 3 == 1, 'no call'
    users = compare + USERS_CALL + ((call & 0x3fffffc) ^ 0x2000000) - 0x2000000
    # mov eax, [rbx] (r3: the caller's list, all zero) / mov rdx, XUID / mov [r15+rax], rdx; then the
    # return that is already there, after the jump to the emulator
    new = b'\x8b\x03' + b'\x48\xba' + xuid + b'\x49\x89\x14\x07'
    at, room = code.piece(users)
    old = code.data[at:at + room + 32]
    end = old.index(b'\xff\x25') + 6                        # jmp [rip+x], and what follows is the return
    assert len(new) <= end and b'\x8b\x4b\xe0' in old[end:] and b'\xc3' in old[end:]
    changes = [(at, new + b'\x90' * (end - len(new)))]

    # the translation of COMPARE's load has the offset as it is, once
    start = max(g for g in code.table if g <= compare)
    found = []
    for guest in sorted(g for g in code.table if start <= g <= compare + 0x24):
        at, room = code.piece(guest)
        piece, where = code.data[at:at + room], -1
        while (where := piece.find(struct.pack('<I', ONLINE), where + 1)) >= 0:
            found.append(at + where)
    assert len(set(found)) == 1, f'the compare is in {len(set(found))} places'
    return changes + [(found[0], struct.pack('<I', OWN))]


def open_slot(code, image, base):
    """Makes XAM load XamUIAutomation.xex, and before the game.

    It has: launch the game (r3: the reason, from r28) / skip the next call in the emulator / load
    XamUIAutomation.xex. The launch runs in a thread of its own, so a game that imports a plugin came too
    early for it. The change: the two calls trade places, the second one gets the reason again, and
    nothing is skipped."""
    loads = image.rindex(MFLR_R12, 0, find(image, TEST_SWITCH))

    def target(at):
        call, = struct.unpack_from('>I', image, at)
        return at + (((call & 0x3fffffc) ^ 0x2000000) - 0x2000000) if call >> 26 == 18 and call & 3 == 1 else None

    skips = [at for at in range(0x18, len(image) - 8, 4) if image[at:at + 4] == SKIP and target(at + 4) == loads]
    assert len(skips) == 1, f'{len(skips)} calls'
    skip, = skips
    launch = skip - 0x14                        # the call before it, with five instructions for the skip's test between
    launches = target(launch)
    assert image[launch - 4:launch] == REASON and launches is not None
    if skip not in code.table:
        return swap_direct(code, launch, launches, skip + 4, loads, base)
    assert launch in code.table and skip + 4 in code.table
    changes = []
    for at, old, new in (launch, launches, loads), (skip + 4, loads, launches):
        start, room = code.piece(at)
        was, now = (b'\xb9' + struct.pack('<I', base + t) for t in (old, new))        # mov ecx, address; twice
        piece = code.data[start:start + room]
        assert piece.count(was) == 2
        changes.append((start, piece.replace(was, now)))
    start, room = code.piece(skip)              # je past the call; the call's code comes right behind it
    assert start + room == code.piece(skip + 4)[0]
    return changes + [(start, SET_REASON.ljust(room, b'\x90'))]


def swap_direct(code, launch, launches, load, loads, base):
    """The same in the DLL where one piece of code can be more than one instruction."""
    changes, entry = [], {g: code.table[g] for g in (launches, loads)}
    for call, old, new in (launch, launches, loads), (load, loads, launches):
        guest = max(g for g in code.table if g <= call)
        start, room = code.piece(guest)
        piece, rva = code.data[start:start + room], code.table[guest]
        assert piece[-5] == 0xe8, 'no call at the end'
        assert rva + room + struct.unpack('<i', piece[-4:])[0] == entry[old]
        changes.append((start + room - 4, struct.pack('<i', entry[new] - rva - room)))
    # the second piece only has the test for the skip before its call
    body = piece.index(b'\xb9' + struct.pack('<I', base + load + 4) + bytes.fromhex('48894be0'))
    assert guest == launch + 4 and body + 14 == room
    return changes + [(start, SET_REASON.ljust(body, b'\x90'))]


def change_xam(package, skip, xuid=None, plugins=False, enhanced=False):
    """Undoes earlier changes and makes these. xuid: 8 bytes, the profile to sign in."""
    import enrichment
    saved = package / SAVED
    if saved.exists():
        for name, changes in json.loads(saved.read_text()).items():
            for at, was in changes:
                write(package / name, at, bytes.fromhex(was))
        saved.unlink()
    if not skip and not xuid and not plugins and not enhanced:
        return
    x = Xex(package / 'Flash/xam.xex')
    image = x.unpack()
    old, new = {}, {}
    for name in (f'{x.dll_name}.dll', f'{x.dll_name}_no.dll'):
        code = Code(package / name)
        security = struct.unpack_from('<I', code.data, 0x3c)[0] + SECURITY
        new[name] = [(security, bytes(8))] + (skip_check(code, image) if skip else [])
        new[name] += (sign_in(code, image, xuid) if xuid else []) + (open_slot(code, image, x.base) if plugins else [])
        new[name] += enrichment.changes(code, image) if enhanced else []
        old[name] = [(at, code.data[at:at + len(b)].hex()) for at, b in new[name]]
    saved.write_text(json.dumps(old, indent=1))             # first, so that a crash loses nothing
    for name, changes in new.items():
        for at, b in changes:
            write(package / name, at, b)


def write(path, at, data):
    with open(path, 'r+b') as f:
        f.seek(at)
        f.write(data)
