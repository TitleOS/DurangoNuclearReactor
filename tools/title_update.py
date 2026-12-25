"""make_game.py --include_tu: the newest title update for the game from Xbox Unity, in the package.

Xbox Unity is asked for the title's updates by title ID (only the title ID is sent). Its list is per media
ID: the update has to be for the XEX's media ID and its version (an update patches one version of the XEX
only). The newest of those is downloaded and checked: a 360 content package (STFS) of type 000B0000 for the
same title ID, media ID and base version.

Where it goes: <game folder>\\$TitleUpdate\\<title ID>\\tu<XEX version>_00000000, as in Microsoft's own
back-compat packages (Halo Reach's has Game\\$TitleUpdate\\4d53085b\\tu0000000b_00000000). XAM looks there
before the hard disk, and applies it when the game starts. On the emulated hard disk under
Content\\0000000000000000\\<title ID>\\000B0000 XAM reads it as well, but the game then hangs before its
code is loaded (MUA2, December 2026), and a file there cannot be taken out again.

The game then runs as the patched XEX, which needs a DLL pair of its own, named after the header that XAM
makes. The update's default.xexp holds that header as an LZX delta of the old one (lzx.py undoes it). The
patched image comes from xextool -p, whose own header is laid out differently but whose page hashes are
the same as the real one's; both are checked. Patches for the game's other modules (.dllp, .xexp) are
handled the same way, when the module is in the game folder."""
import hashlib, json, struct, subprocess, tempfile
from pathlib import Path
import lzx, package_identity
from stfs import Stfs
from xex import Xex

TITLE_UPDATE = 0x000B0000                 # content type


def version_text(v):
    return f'{v >> 28}.{v >> 24 & 15}.{v >> 8 & 0xffff}.{v & 0xff}'


def xex_version(x):
    return struct.unpack_from('>I', x.d, x.opt[0x40006] + 4)[0]


def newest(title_id, media_id, version, fetch=package_identity.get):
    """The newest update on Xbox Unity for this media ID and XEX version, as its list entry, or
    (None, why)."""
    try:
        info = json.loads(fetch(f'{package_identity.UNITY}/TitleUpdateInfo.php?titleid={title_id:08X}'))
    except (OSError, ValueError) as error:
        return None, f'Xbox Unity could not be reached ({error})'
    medias = info.get('MediaIDS') or []
    media = next((m for m in medias if int(m.get('MediaID') or '0', 16) == media_id), None)
    if media is None:
        others = ', '.join(m.get('MediaID', '?') for m in medias)
        return None, (f'Xbox Unity has no title update for {title_id:08X}' if not medias else
                      f'Xbox Unity has title updates for media ID {others}, not for this XEX\'s {media_id:08X}')
    fitting = [u for u in media.get('Updates') or [] if int(u.get('BaseVersion') or '0', 16) == version]
    if not fitting:
        return None, f'Xbox Unity has no title update for version {version_text(version)} of this XEX'
    return max(fitting, key=lambda u: int(u.get('Version') or 0)), None


def patched_header(base, patch):
    """The new XEX header that a .xexp makes of the old one, as XAM makes it."""
    p = Xex(patch)
    o = p.opt[0x5ff]
    size, = struct.unpack_from('>I', p.d, o)
    target_size, source_offset, source_size, target_offset = struct.unpack_from('>4I', p.d, o + 0x30)
    window, = struct.unpack_from('>I', p.d, p.opt[0x3ff] + 8)
    old = Path(base).read_bytes()
    new = bytearray(max(target_size, target_offset + source_size))
    new[target_offset:target_offset + source_size] = old[source_offset:source_offset + source_size]
    q, end = o + 0x4c, o + size
    while q + 12 <= end:
        old_at, new_at, length, packed = struct.unpack_from('>IIHH', p.d, q)
        if not (old_at or new_at or length or packed):
            break
        if packed == 0:
            new[new_at:new_at + length] = bytes(length)
        elif packed == 1:
            new[new_at:new_at + length] = new[old_at:old_at + length]
        else:
            new[new_at:new_at + length] = lzx.decompress(p.d[q + 12:q + 12 + packed], length, window,
                                                         bytes(new[old_at:old_at + length]))
        q += 12 + (packed if packed > 1 else 0)
    header = bytes(new[:target_size])
    data, sec = struct.unpack_from('>I', header, 8)[0], struct.unpack_from('>I', header, 16)[0]
    stored = header[sec + 0x164:sec + 0x178]
    if header[:4] != b'XEX2' or hashlib.sha1(header[sec + 0x17c:data] + header[:sec + 8]).digest() != stored:
        raise SystemExit(f'{Path(patch).name}: the patched header does not check out')
    return header


def header_version(header):
    """The version in a XEX header's execution ID."""
    count, = struct.unpack_from('>I', header, 20)
    for i in range(count):
        key, value = struct.unpack_from('>II', header, 24 + 8 * i)
        if key == 0x40006:
            return struct.unpack_from('>I', header, value + 4)[0]
    raise SystemExit('the patched header has no execution ID')


def dll_name(header):
    sec, = struct.unpack_from('>I', header, 16)
    return 'xeo3_' + '_'.join('%08x' % v for v in struct.unpack('<5I', header[sec + 0x164:sec + 0x178]))


def page_hashes(header):
    sec, = struct.unpack_from('>I', header, 16)
    count, = struct.unpack_from('>I', header, sec + 0x180)
    return header[sec + 0x184:sec + 0x184 + count * 24]


def base_module(game, path):
    """The game's file that a patch in the update is for: default.xexp is for default.xex."""
    stem = Path(path).with_suffix('')
    for suffix in ('.xex', '.dll') if path.lower().endswith('.xexp') else ('.dll', '.xex'):
        for f in (game / stem.parent).glob('*') if (game / stem.parent).is_dir() else []:
            if f.name.lower() == stem.name.lower() + suffix:
                return f
    return None


def include(x, xex, package, dvd, reactor, translate, xextool, fetch=package_identity.get):
    """Adds the newest title update to the package and translates what it patches. Returns a line to print."""
    version = xex_version(x)
    entry, why = newest(x.title_id, x.media_id, version, fetch)
    if entry is None:
        return f'no title update: {why}'
    name = entry.get('Name') or f'{x.title_id:08X}'
    try:
        data = fetch(f'{package_identity.UNITY}/TitleUpdate.php?tuid={int(entry["TitleUpdateID"])}', timeout=120)
    except OSError as error:
        return f'no title update: the download from Xbox Unity failed ({error})'
    game = package / dvd
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        (folder / 'tu').write_bytes(data)
        try:
            tu = Stfs(folder / 'tu')
        except (ValueError, IndexError, struct.error) as error:
            return f'no title update: Xbox Unity sent something that is not a title update ({error})'
        wrong = [what for what, ok in (('type', tu.content_type == TITLE_UPDATE),
                                       ('title ID', tu.title_id == x.title_id),
                                       ('media ID', tu.media_id == x.media_id),
                                       ('base version', tu.base_version == version)) if not ok]
        if wrong:
            return f'no title update: the one from Xbox Unity has another {", ".join(wrong)}'
        patches = [f['path'] for f in tu.files if not f['directory'] and f['path'].lower().endswith(('.xexp', '.dllp'))]
        if not any(p.lower() == 'default.xexp' for p in patches):
            return 'no title update: the one from Xbox Unity has no default.xexp'
        new_version = None
        for path in patches:
            module = base_module(game, path)
            if module is None:
                print(f'  {path}: the game has no module it is for, so it stays as it is')
                continue
            patch = folder / Path(path).name
            patch.write_bytes(tu.read(path))
            header = patched_header(module, patch)
            patched = folder / (module.stem + '.patched' + module.suffix)
            subprocess.run([xextool, '-p', patch, '-o', patched, module], check=True, stdout=subprocess.DEVNULL)
            p = Xex(patched)
            if page_hashes(p.d) != page_hashes(header):
                raise SystemExit(f'{path}: xextool\'s patched image is not the one that XAM makes')
            p.dll_name = dll_name(header)
            if path.lower() == 'default.xexp':
                new_version = header_version(header)
            print(f'{module.name} with {path}:')
            translate(p, patched, package, reactor)
        target = game / '$TitleUpdate' / f'{x.title_id:08x}' / f'tu{version:08x}_00000000'
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    where = target.relative_to(package)
    return (f'title update: {name}, version {entry.get("Version")} on Xbox Unity; the game is now version '
            f'{version_text(new_version)} (was {version_text(version)}). In {where}')
