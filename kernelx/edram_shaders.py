"""edram_shaders.py <out.h>: compiles edram_hdr.hlsl with the Windows SDK's dxc, for kernelx.c."""
import glob
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
# dxc.exe: the one DXC names, else the newest Windows SDK's
DXC = os.environ.get('DXC') or sorted(glob.glob(r'C:\Program Files (x86)\Windows Kits\10\bin\10.*\x64\dxc.exe'))[-1]
with open(sys.argv[1], 'w') as out, tempfile.TemporaryDirectory() as folder:
    out.write('/* made by edram_shaders.py from edram_hdr.hlsl */\n')
    for kind, profile, define in (('save', 'cs_6_0', ['-D', 'SAVE']), ('load', 'ps_6_0', [])):
        for i, samples in enumerate((1, 2, 4)):
            path = os.path.join(folder, 'x.dxil')
            subprocess.run([DXC, '-nologo', '-T', profile, '-E', 'main', '-O3', '-Qstrip_debug', '-Wno-bitwise-op-parentheses', '-D', 'SAMPLES=%d' % samples,
                            *define, '-Fo', path, os.path.join(HERE, 'edram_hdr.hlsl')], check=True, stdout=subprocess.DEVNULL)
            code = open(path, 'rb').read()
            if code[4:20] == bytes(16):
                raise SystemExit('dxc did not sign the shader; is dxil.dll next to it?')
            out.write('static const __declspec(align(8)) unsigned char hdr_%s%d[%d] = {\n' % (kind, i, len(code)))
            out.writelines('    ' + ','.join(map(str, code[k:k + 32])) + ',\n' for k in range(0, len(code), 32))
            out.write('};\n')
    for kind in ('save', 'load'):
        out.write('static const struct { const void *code; u64 size; } hdr_%s[3] = {%s};\n' % (
            kind, ', '.join('{hdr_%s%d, sizeof hdr_%s%d}' % (kind, i, kind, i) for i in range(3))))
