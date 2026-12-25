"""Builds and runs the translator in reactor/."""
import subprocess
from pathlib import Path
from xeo3 import REPO


def build_reactor(crate=REPO / 'reactor'):
    """Compiles the translator and returns the program."""
    subprocess.run(['cargo', 'build', '--release', '-q'], cwd=crate, check=True)
    return Path(crate) / 'target/release/reactor.exe'


def build_dll(exe, image, out, base, code, thunks):
    """Translates an unpacked image. `code` is a list of (start, end), `thunks` the import thunks,
    all guest addresses. Returns what the translator reports."""
    imports = Path(out).with_suffix('.imports')
    imports.write_text('\n'.join(f'{a:08x}' for a in thunks))
    ranges = [a for start, end in code for a in ('--code', f'{start:x}-{end:x}')]
    try:
        r = subprocess.run([exe, 'build', image, out, '--base', f'{base:x}', '--imports', imports, *ranges],
                           capture_output=True, text=True)
    finally:
        imports.unlink()
    if r.returncode:
        raise SystemExit(r.stderr or f'the translator stopped with {r.returncode:#x}')
    return r.stdout


def build_xefu(exe, xbe, folder, options=()):
    """Translates an original Xbox game: writes xefu_<signature>.dll for default.xbe into the folder. options go to
    reactor xbe, such as --pc. Returns what the translator reports."""
    r = subprocess.run([exe, 'xbe', xbe, folder, *options], capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(r.stderr or f'the translator stopped with {r.returncode:#x}')
    return r.stdout
