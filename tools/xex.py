"""Xbox 360 XEX2 files: show the header, the xeo3 DLL name it needs and its imports, or unpack it.

  python xex.py info game.xex ...
  python xex.py unpack game.xex out.pe     (unencrypted files only)
"""
import hashlib, os, struct, sys


class Xex:
    def __init__(self, path):
        d = self.d = open(path, 'rb').read()
        if d[:4] != b'XEX2':
            raise SystemExit('%s: not a XEX2 file' % path)
        self.module_flags, self.data, _, sec, n = struct.unpack_from('>5I', d, 4)
        self.opt = dict(struct.unpack_from('>II', d, 24 + 8 * i) for i in range(n))
        stored = d[sec + 0x164:sec + 0x178]
        self.header_ok = hashlib.sha1(d[sec + 0x17c:self.data] + d[:sec + 8]).digest() == stored
        self.image_size, = struct.unpack_from('>I', d, sec + 4)
        self.load_address, = struct.unpack_from('>I', d, sec + 0x110)
        self.dll_name = 'xeo3_' + '_'.join('%08x' % x for x in struct.unpack('<5I', stored))
        self.base = self.opt.get(0x10201, self.load_address)
        self.entry = self.opt.get(0x10100, 0)
        self.media_id = self.title_id = None
        if 0x40006 in self.opt:
            self.media_id, _, _, self.title_id = struct.unpack_from('>4I', d, self.opt[0x40006])
        f = self.opt[0x3ff]
        self.format_size, self.encryption, self.compression = struct.unpack_from('>IHH', d, f)
        self.imports = []
        if 0x103ff in self.opt:
            o = self.opt[0x103ff]
            _, size, _ = struct.unpack_from('>3I', d, o)
            # early system XEXs (1888) pad the string table with CDh, the debug heap's fill, instead of zeros,
            # and xefu.xex has a stray byte (84h) in its padding
            self.imports = [x.decode() for x in d[o + 12:o + 12 + size].split(b'\0')
                            if x.strip(b'\xcd') and x.isascii()]

    def code_ranges(self):
        """Guest address ranges of the pages marked as code."""
        sec, = struct.unpack_from('>I', self.d, 0x10)
        flags, = struct.unpack_from('>I', self.d, sec + 0x10c)
        page = 0x1000 if flags & 0x10000000 else 0x10000
        at, ranges = self.base, []
        for i in range(struct.unpack_from('>I', self.d, sec + 0x180)[0]):
            word, = struct.unpack_from('>I', self.d, sec + 0x184 + 24 * i)
            end = at + (word >> 4) * page
            if word & 15 == 1:
                if ranges and ranges[-1][1] == at:
                    ranges[-1][1] = end
                else:
                    ranges.append([at, end])
            at = end
        return ranges

    def resources(self):
        """The resources the header lists: {name: (guest address, size)}."""
        if 0x2ff not in self.opt:
            return {}
        o = self.opt[0x2ff]
        size, = struct.unpack_from('>I', self.d, o)
        found = {}
        for i in range((size - 4) // 16):
            name, address, length = struct.unpack_from('>8sII', self.d, o + 4 + 16 * i)
            found[name.rstrip(b'\0').decode('ascii', 'replace')] = address, length
        return found

    def title_name(self, image):
        """The game's name from its SPA (the XDBF resource named after the title ID), in the language the
        SPA calls its default, else English. None if there is no SPA or no name in it."""
        spa = self.resources().get('%08X' % self.title_id) if self.title_id is not None else None
        if spa is None:
            return None
        data = image[spa[0] - self.base:spa[0] - self.base + spa[1]]
        if data[:4] != b'XDBF':
            return None
        _, entry_max, entry_count, free_max, _ = struct.unpack_from('>5I', data, 4)
        start = 0x18 + entry_max * 18 + free_max * 8
        entries = {}
        for i in range(entry_count):
            space, ident, offset, length = struct.unpack_from('>HQII', data, 0x18 + 18 * i)
            entries[space, ident] = data[start + offset:start + offset + length]
        language = 1                                     # English
        xstc = entries.get((1, 0x58535443))              # 'XSTC': the default language
        if xstc and xstc[:4] == b'XSTC':
            language, = struct.unpack_from('>I', xstc, 12)
        for lang in (language, 1):
            table = entries.get((3, lang))               # a string table, 'XSTR'
            if not table or table[:4] != b'XSTR':
                continue
            count, = struct.unpack_from('>H', table, 12)
            at = 14
            for _ in range(count):
                ident, length = struct.unpack_from('>HH', table, at)
                if ident == 0x8000:                      # the title's name
                    return table[at + 4:at + 4 + length].decode('utf-8', 'replace').strip() or None
                at += 4 + length
        return None

    def import_thunks(self, image):
        """Guest addresses of the import thunks: four words, the first one 01mmoooo."""
        if 0x103ff not in self.opt:
            return []
        o, thunks = self.opt[0x103ff], []
        _, names, libraries = struct.unpack_from('>3I', self.d, o)
        o += 12 + names
        for _ in range(libraries):
            size, = struct.unpack_from('>I', self.d, o)
            count, = struct.unpack_from('>H', self.d, o + 0x26)
            for a in struct.unpack_from('>%dI' % count, self.d, o + 0x28):
                if image[a - self.base] == 1:          # 0 is an imported variable
                    thunks.append(a)
            o += size
        return sorted(thunks)

    def unpack(self):
        if self.encryption:
            raise SystemExit('this XEX is encrypted; a decrypted copy is needed')
        d, f = self.d, self.opt[0x3ff]
        if self.compression == 0:
            return d[self.data:self.data + self.image_size]
        if self.compression == 1:                       # runs of data, each followed by zeros
            out, p = bytearray(), self.data
            for i in range((self.format_size - 8) // 8):
                n, z = struct.unpack_from('>II', d, f + 8 + 8 * i)
                out += d[p:p + n] + bytes(z)
                p += n
            return bytes(out)
        if self.compression != 2:
            raise SystemExit('compression type %d is not supported' % self.compression)
        window, size = struct.unpack_from('>II', d, f + 8)
        p, chunks = self.data, []
        while size:
            block = d[p:p + size]
            following, = struct.unpack_from('>I', block)
            q = 24
            while (n := struct.unpack_from('>H', block, q)[0]):
                chunks.append(block[q + 2:q + 2 + n])
                q += 2 + n
            p += size
            size = following
        return lzx(chunks, window.bit_length() - 1, self.image_size)


# --- LZX, as XEX files use it: 32 KB of output per chunk, bits realigned at each chunk ---
class Bits:
    def __init__(s,d): s.d=d;s.p=0;s.b=0;s.n=0
    def fill(s,k):
        while s.n<k:
            w=s.d[s.p]|(s.d[s.p+1]<<8) if s.p+1<len(s.d) else 0
            s.p+=2; s.b=((s.b<<16)|w); s.n+=16
    def peek(s,k):
        s.fill(k); return (s.b>>(s.n-k))&((1<<k)-1)
    def skip(s,k): s.n-=k; s.b&=(1<<s.n)-1
    def get(s,k):
        if k==0:return 0
        if k>16:
            h=s.get(k-16); return (h<<16)|s.get(16)
        v=s.peek(k); s.skip(k); return v
def table(lens,maxb):
    t=[(0,0)]*(1<<maxb); code=0
    for l in range(1,maxb+1):
        for sy,x in enumerate(lens):
            if x==l:
                st=code<<(maxb-l); n=1<<(maxb-l)
                t[st:st+n]=[(sy,l)]*n; code+=1
        code<<=1
    return t
def rdlens(b,lens,a,z):
    pt=table([b.get(4) for _ in range(20)],15)
    i=a
    def sym():
        s_,l=pt[b.peek(15)]; b.skip(l); return s_
    while i<z:
        s_=sym()
        if s_==17:
            n=b.get(4)+4
            for _ in range(n):
                if i<z: lens[i]=0;i+=1
        elif s_==18:
            n=b.get(5)+20
            for _ in range(n):
                if i<z: lens[i]=0;i+=1
        elif s_==19:
            n=b.get(1)+4; v=(lens[i]-sym())%17
            for _ in range(n):
                if i<z: lens[i]=v;i+=1
        else: lens[i]=(lens[i]-s_)%17;i+=1
def lzx(chunks,wbits,outlen):
    slots={15:30,16:32,17:34,18:36,19:38,20:42,21:50}[wbits]
    extra=[0,0,0,0]+[min(i//2-1,17) for i in range(4,slots)]
    base=[0]
    for e in extra[:-1]: base.append(base[-1]+(1<<e))
    nm=256+slots*8
    main=[0]*nm; ln=[0]*249; out=bytearray(); R=[1,1,1]
    b=Bits(b''.join(chunks))
    # bits are per-chunk aligned: every 32K of output the stream realigns
    hdr=False; left=0; typ=0
    ci=0
    for c in chunks:
        if len(out)>=outlen: break
        b=Bits(c); tgt=min(len(out)+0x8000,outlen)
        if not hdr:
            if b.get(1): b.get(32)   # e8 translation size (unused for PPC)
            hdr=True
        while len(out)<tgt:
            if left==0:
                typ=b.get(3); left=(b.get(16)<<8)|b.get(8)
                if typ==2: al=table([b.get(3) for _ in range(8)],7)
                if typ in(1,2):
                    rdlens(b,main,0,256); rdlens(b,main,256,nm); mt=table(main,16)
                    rdlens(b,ln,0,249); lt=table(ln,16)
                elif typ==3:
                    b.fill(16) if b.n==0 else None
                    b.p-= (b.n//16)*2; b.n=b.b=0
                    R=list(struct.unpack_from('<III',b.d,b.p)); b.p+=12
                else: raise Exception('block type %d at %x'%(typ,len(out)))
            if typ==3:
                n=min(left,tgt-len(out)); out+=b.d[b.p:b.p+n]; b.p+=n; left-=n; continue
            while left>0 and len(out)<tgt:
                s_,l=mt[b.peek(16)]; b.skip(l)
                if s_<256: out.append(s_); left-=1; continue
                s_-=256; L=s_&7
                if L==7:
                    x,l=lt[b.peek(16)]; b.skip(l); L+=x
                L+=2; sl=s_>>3
                if sl==0: off=R[0]
                elif sl==1: off=R[1];R[1]=R[0];R[0]=off
                elif sl==2: off=R[2];R[2]=R[0];R[0]=off
                else:
                    e=extra[sl]
                    if typ==2 and e>=3:
                        v=b.get(e-3)<<3; x,l=al[b.peek(7)]; b.skip(l); v+=x
                    else: v=b.get(e)
                    off=base[sl]+v-2; R=[off,R[0],R[1]]
                p=len(out)-off
                if p<0: raise Exception('bad offset at %x'%len(out))
                if off>=L: out+=out[p:p+L]
                else:
                    for k in range(L): out.append(out[p+k])
                left-=L
    return bytes(out)


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in ('info', 'unpack'):
        raise SystemExit(__doc__)
    if sys.argv[1] == 'unpack':
        x = Xex(sys.argv[2])
        image = x.unpack()
        if image[:2] != b'MZ':
            raise SystemExit('unpacking failed: the result is not a PE image')
        open(sys.argv[3], 'wb').write(image)
        print('base %08x, entry %08x, %d bytes' % (x.base, x.entry, len(image)))
        return
    for path in sys.argv[2:]:
        x = Xex(path)
        print(path)
        print('  needs        %s.dll (and _no.dll)' % x.dll_name)
        if x.title_id is not None:
            print('  title ID     %08X   media ID %08X' % (x.title_id, x.media_id))
        print('  base, entry  %08x, %08x   image size %#x' % (x.base, x.entry, x.image_size))
        print('  encryption   %d   compression %d   header hash %s'
              % (x.encryption, x.compression, 'ok' if x.header_ok else 'WRONG'))
        print('  imports      %s' % ', '.join(x.imports))


if __name__ == '__main__':
    main()
