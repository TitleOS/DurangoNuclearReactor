"""Names a FuelRod package after its game: identity FuelRod<title ID>-GAM0, the name "FuelRod <game>" that
the kit shows, publisher TitleOS, and the game's icon.

The identity is the package's name on the Xbox One. A new one makes the kit see a new app: the old one
stays installed, with its own copy of the emulated hard disk and the saves on it.

The icon comes from Xbox Unity (xboxunity.net), looked up by title ID; only the title ID is sent. It is
64x64 pixels there, enlarged to the size of each logo it replaces. Titles that Xbox Unity does not know
keep the FuelRod logos.

The game's name comes from its own SPA (see Xex.title_name), else from Xbox Unity, else it is the title ID.
Homebrew has no SPA. Any name can be given instead, with --name in make_game.py."""
import io, json, os, re, subprocess, urllib.request
from xml.sax.saxutils import escape
from pathlib import Path

# makepkg.exe: the one MAKEPKG names, else the one in the GDK (GameDK is the folder its installer sets)
MAKEPKG = Path(os.environ.get('MAKEPKG') or
               Path(os.environ.get('GameDK') or r'C:\Program Files (x86)\Microsoft GDK') / 'bin' / 'makepkg.exe')
UNITY = 'https://xboxunity.net/Resources/Lib'
AGENT = 'Mozilla/5.0'                 # a generic client name, nothing that says who asks
IDENTITY = re.compile(r'(<Identity\s+Name=")([^"]*)(")')
PREFIX = 'FuelRod'
PUBLISHER = 'TitleOS'
# The name is in two places: <Properties> and the application's <VisualElements>.
DISPLAY_ELEMENT = re.compile(r'(<DisplayName>)([^<]*)(</DisplayName>)')
DISPLAY_ATTRIBUTE = re.compile(r'(<VisualElements\b[^>]*?\sDisplayName=")([^"]*)(")')
PUBLISHER_ELEMENT = re.compile(r'(<PublisherDisplayName>)([^<]*)(</PublisherDisplayName>)')
# The three square icons the manifest names: the store logo, the tile and the small one. WideLogo is left alone.
LOGOS = re.compile(r'<Logo>([^<]+)</Logo>|\sLogo="([^"]+)"|\sSmallLogo="([^"]+)"')


def identity_name(title_id):
    return f'FuelRod{title_id:08X}-GAM0'


def display_name(name):
    """The name the kit shows: the game's name after the FuelRod prefix, which is not added twice."""
    name = ' '.join(name.split())
    if not name:
        raise SystemExit('the name is empty')
    if name.lower() == PREFIX.lower() or name.lower().startswith(PREFIX.lower() + ' '):
        return PREFIX + name[len(PREFIX):]
    return f'{PREFIX} {name}'


def write_manifest(package, text, makepkg=MAKEPKG):
    """Writes AppxManifest.xml and makes appdata.bin again from it: the two have to match, or the launch
    fails with 0x80070490."""
    if not makepkg.exists():
        raise SystemExit(f'{makepkg} is missing; it is needed to make appdata.bin for the changed manifest. '
                         'Install the GDK')
    (package / 'AppxManifest.xml').write_text(text, encoding='utf-8')
    # a list, not a shell line: Git Bash would turn /f into a path
    subprocess.run([makepkg, 'appdata', '/f', 'AppxManifest.xml'], cwd=package, check=True,
                   stdout=subprocess.DEVNULL)


def set_names(package, name=None, makepkg=MAKEPKG):
    """Sets the publisher's name to TitleOS and, if `name` is given, the shown name to display_name(name).
    Returns what changed, as a list of lines; empty if nothing did."""
    manifest = package / 'AppxManifest.xml'
    text = new = manifest.read_text(encoding='utf-8')
    changed = []
    if name is not None:
        shown = display_name(name)
        old = {m.group(2) for p in (DISPLAY_ELEMENT, DISPLAY_ATTRIBUTE) for m in p.finditer(text)}
        if not old:
            raise SystemExit(f'{manifest} has no DisplayName')
        new = DISPLAY_ELEMENT.sub(lambda m: m.group(1) + escape(shown) + m.group(3), new)
        new = DISPLAY_ATTRIBUTE.sub(lambda m: m.group(1) + escape(shown, {'"': '&quot;'}) + m.group(3), new)
        if new != text:
            changed.append(f'name {shown}, was {", ".join(sorted(old))}')
    publisher = {m.group(2) for m in PUBLISHER_ELEMENT.finditer(new)}
    if not publisher:
        raise SystemExit(f'{manifest} has no PublisherDisplayName')
    if publisher != {PUBLISHER}:
        new = PUBLISHER_ELEMENT.sub(lambda m: m.group(1) + PUBLISHER + m.group(3), new)
        changed.append(f'publisher {PUBLISHER}, was {", ".join(sorted(publisher))}')
    if changed:
        write_manifest(package, new, makepkg)
    return changed


def set_identity(package, title_id, makepkg=MAKEPKG):
    """Gives the package the identity of this title. Returns the old name, or None if it had it already.
    appdata.bin has to match the manifest, or the launch fails with 0x80070490, so it is made again."""
    manifest = package / 'AppxManifest.xml'
    text = manifest.read_text(encoding='utf-8')
    names = {m.group(2) for m in IDENTITY.finditer(text)}
    new = identity_name(title_id)
    if not names:
        raise SystemExit(f'{manifest} has no <Identity Name="...">')
    if names == {new}:
        return None
    write_manifest(package, IDENTITY.sub(lambda m: m.group(1) + new + m.group(3), text), makepkg)
    return ', '.join(sorted(names))


def logo_files(manifest_text):
    """The icon files the manifest names, each once, in the order it names them."""
    found = [next(g for g in m.groups() if g) for m in LOGOS.finditer(manifest_text)]
    return list(dict.fromkeys(found))


def get(url, timeout=20):
    request = urllib.request.Request(url, headers={'User-Agent': AGENT})
    with urllib.request.urlopen(request, timeout=timeout) as reply:
        return reply.read()


def unity_icon(title_id, fetch=get):
    """The title's icon from Xbox Unity as (name, image bytes), or (None, reason). For a title it does not
    know, Icon.php still answers with a grey picture, so the title list is asked first."""
    tid = f'{title_id:08X}'
    try:
        items = json.loads(fetch(f'{UNITY}/TitleList.php?search={tid}')).get('Items') or []
        title = next((i for i in items if (i.get('TitleID') or '').upper() == tid), None)
        if title is None:
            return None, f'Xbox Unity does not know title {tid}'
        return title.get('Name') or tid, fetch(f'{UNITY}/Icon.php?tid={tid}')
    except (OSError, ValueError) as error:        # no network, a timeout, or an answer that is not JSON
        return None, f'Xbox Unity could not be reached ({error})'


def set_icons(package, title_id, fetch=get):
    """Puts the title's icon in place of the package's logos. Returns a line saying what happened, and the
    title's name on Xbox Unity, or None."""
    try:
        from PIL import Image
    except ImportError:
        return 'logos kept: this Python has no PIL (pip install pillow)', None
    name, data = unity_icon(title_id, fetch)
    if name is None:
        return f'logos kept: {data}', None
    try:
        icon = Image.open(io.BytesIO(data)).convert('RGBA')
    except OSError:
        return 'logos kept: Xbox Unity sent something that is not a picture', name
    files = logo_files((package / 'AppxManifest.xml').read_text(encoding='utf-8'))
    for file in files:
        target = package / file
        size = Image.open(target).size if target.exists() else (208, 208)    # Microsoft's packages use 208
        icon.resize(size, Image.LANCZOS).save(target)
    return f'logos {", ".join(files)}: the icon of {name} from Xbox Unity, {icon.width}x{icon.height} enlarged', name
