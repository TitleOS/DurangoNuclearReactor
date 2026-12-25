"""The PC side of Enrichment's network bridge: reach xbdm in the emulated 360, although only
UDP 3074 gets to the console from the local network.

  python tools/bridge.py --console-ip <kit IP> [--listen 127.0.0.1] [--tcp 730] [--udp 730]

Listens on this PC and passes everything to the same port in the 360: by default TCP and UDP 730 (xbdm). Then point
a tool at 127.0.0.1 instead of the console, for example xbdm.dll (DmSetXboxName("127.0.0.1")). --tcp and --udp can
be given more than once, also as LOCAL:360 (--tcp 7300:730). Only xbdm is supported: XeXMenu's FTP server drops
128 bytes now and then from what it sends in the emulator, so its downloads are not whole.

The package needs --enhanced_xam (Enrichment), whose Enrichment.ini lists the bridge. --drop P throws away that
share of the datagrams this sends, to test that lost ones are sent again."""
import argparse, random, re, socket, struct, sys, threading, time

MAGIC = b'FRB1'
HEAD = struct.Struct('>4sBBHII')            # magic, type, channel, 360 port, seq, ack
SEGMENT = 1200
WINDOW = 16 * SEGMENT
BUFFER = 1 << 20                            # bytes from a client not yet acknowledged, at most
RESEND, GIVE_UP, OPEN_WAIT = 0.3, 30.0, 5.0
OPEN, OPENED, DATA, ACK, CLOSE, CLOSED, UDP, HELLO, HELLO_BACK = b'OoDACcUHh'
OPEN_ERRORS = {1: 'the bridge in the 360 has no free channel', 2: 'nothing listens on that port in the 360'}


def after(a, b):
    """a comes after b, for offsets that wrap round at 2**32."""
    return 0 < (a - b) & 0xffffffff < 0x80000000


class Bridge:
    def __init__(self, console, listen, drop=0.0):
        self.console, self.listen, self.drop = console, listen, drop
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.connect((console, 3074))
        self.channels, self.lock, self.last_id = {}, threading.Lock(), 0
        self.udp = {}                         # 360 port -> [local socket, last client address]
        self.hello = threading.Event()
        self.version = self.address = None

    def send(self, kind, channel, port, seq=0, ack=0, data=b''):
        if self.drop and kind in (DATA, ACK) and random.random() < self.drop:
            return
        self.sock.send(HEAD.pack(MAGIC, kind, channel, port, seq & 0xffffffff, ack & 0xffffffff) + data)

    def check(self):
        """Asks the 360 whether the bridge is there. Returns its address, or None."""
        for _ in range(3):
            self.send(HELLO, 0, 0)
            if self.hello.wait(1):
                return self.address
        return None

    def receive(self):
        while True:
            try:
                data = self.sock.recv(4096)
            except OSError:                   # ICMP "port unreachable" from an earlier datagram
                time.sleep(0.05)
                continue
            if len(data) < HEAD.size or data[:4] != MAGIC:
                continue
            _, kind, channel, port, seq, ack = HEAD.unpack_from(data)
            body = data[HEAD.size:]
            if kind == HELLO_BACK:
                self.version, self.address = seq, socket.inet_ntoa(struct.pack('>I', ack))
                self.hello.set()
            elif kind == UDP:
                entry = self.udp.get(port)
                if entry and entry[1]:
                    entry[0].sendto(body, entry[1])
            else:
                with self.lock:
                    c = self.channels.get(channel)
                if c:
                    c.incoming(kind, seq, ack, body)
                elif kind in (DATA, CLOSE):   # gone here already: the 360 can stop too
                    self.send(CLOSED, channel, port)

    def tick(self):
        while True:
            time.sleep(0.02)
            with self.lock:
                active = list(self.channels.values())
            for c in active:
                c.pump()

    def new_channel(self, client, port):
        with self.lock:
            for _ in range(255):
                self.last_id = self.last_id % 255 + 1          # 1..255, the oldest number is taken again last
                if self.last_id not in self.channels:
                    c = Channel(self, self.last_id, port, client)
                    self.channels[c.id] = c
                    return c
        return None

    def forget(self, c):
        with self.lock:
            if self.channels.get(c.id) is c:
                del self.channels[c.id]

    # --- what this PC listens on ---
    def serve_tcp(self, local, port):
        """Listens on `local` and connects each client to `port` in the 360. Returns the local port."""
        listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind((self.listen, local))
        listener.listen(8)

        def accept():
            while True:
                try:
                    client, peer = listener.accept()
                except OSError:
                    break
                threading.Thread(target=self.connect, args=(client, port), daemon=True).start()
            listener.close()
        threading.Thread(target=accept, daemon=True).start()
        return listener.getsockname()[1]

    def connect(self, client, port):
        client.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        c = self.new_channel(client, port)
        if not c:
            client.close()
            return
        problem = c.open()
        if problem:
            print(f'port {port}: {problem}')
            self.forget(c)
            client.close()
            return
        c.read_client()

    def serve_udp(self, local, port):
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.bind((self.listen, local))
        entry = self.udp[port] = [s, None]

        def run():
            while True:
                try:
                    data, peer = s.recvfrom(1400)
                except OSError:
                    continue
                entry[1] = peer
                self.send(UDP, 0, port, data=data)
        threading.Thread(target=run, daemon=True).start()


class Channel:
    def __init__(self, bridge, id, port, client):
        self.bridge, self.id, self.port, self.client = bridge, id, port, client
        self.out = bytearray()                # from the client, from offset `acked`
        self.acked = self.sent = self.end = 0
        self.next = 0                         # the offset that the 360 is to send next
        self.client_done = self.closing = self.finished = False
        self.close_acked = self.peer_done = False     # our CLOSE was answered; the 360's stream has ended
        self.progress = self.close_time = 0.0
        self.opened = threading.Event()
        self.result = None
        self.room = threading.Condition()

    def open(self):
        deadline = time.monotonic() + OPEN_WAIT
        while time.monotonic() < deadline:
            self.bridge.send(OPEN, self.id, self.port)
            if self.opened.wait(RESEND):
                return OPEN_ERRORS.get(self.result, f'error {self.result}') if self.result else None
        return 'no answer from the bridge in the 360'

    def read_client(self):
        while True:
            try:
                data = self.client.recv(65536)
            except OSError:
                data = b''
            with self.room:
                if not data:
                    self.client_done = True
                    return
                while len(self.out) > BUFFER and not self.finished:
                    self.room.wait(1)
                if self.finished:
                    return
                self.out += data
                self.end = (self.end + len(data)) & 0xffffffff

    def incoming(self, kind, seq, ack, body):
        if kind == OPENED:
            self.result = ack
            self.opened.set()
        elif kind == DATA:
            if seq == self.next and body:
                self.next = (self.next + len(body)) & 0xffffffff
                self.deliver(body)
            self.bridge.send(ACK, self.id, self.port, ack=self.next)
        elif kind == ACK:
            with self.room:
                if after(ack, self.acked) and not after(ack, self.sent):
                    del self.out[:(ack - self.acked) & 0xffffffff]
                    self.acked = ack
                    self.progress = time.monotonic()
                    self.room.notify_all()
        elif kind == CLOSE:                   # the server in the 360 sends no more; it may still read
            if seq == self.next:
                if not self.peer_done:
                    self.peer_done = True
                    try:
                        self.client.shutdown(socket.SHUT_WR)
                    except OSError:
                        pass
                self.bridge.send(CLOSED, self.id, self.port)
                self.done_yet()
            else:
                self.bridge.send(ACK, self.id, self.port, ack=self.next)
        elif kind == CLOSED:                  # answer to our CLOSE, or the 360 does not know the channel
            if self.closing:
                self.close_acked = True
                self.done_yet()
            else:
                self.finish()

    def done_yet(self):
        if self.close_acked and self.peer_done:
            self.finish()

    def client_send(self, data):
        try:
            self.client.sendall(data)
        except OSError:
            pass

    def deliver(self, data):
        self.client_send(data)

    def pump(self):
        with self.room:
            if self.finished:
                return
            t = time.monotonic()
            if after(self.sent, self.acked) and t - self.progress > RESEND:
                if t - self.progress > GIVE_UP:
                    print(f'channel {self.id} to port {self.port}: the 360 stopped answering')
                    self.finish(locked=True)
                    return
                self.sent = self.acked
            while after(self.end, self.sent) and (self.sent - self.acked) & 0xffffffff < WINDOW:
                at = (self.sent - self.acked) & 0xffffffff
                chunk = bytes(self.out[at:at + SEGMENT])
                if self.sent == self.acked:
                    self.progress = t
                self.bridge.send(DATA, self.id, self.port, seq=self.sent, ack=self.next, data=chunk)
                self.sent = (self.sent + len(chunk)) & 0xffffffff
            if self.client_done and self.acked == self.end and not self.close_acked and t - self.close_time > RESEND:
                if not self.closing:
                    self.closing, self.progress = True, t
                elif t - self.progress > GIVE_UP:
                    self.finish(locked=True)
                    return
                self.close_time = t
                self.bridge.send(CLOSE, self.id, self.port, seq=self.end, ack=self.next)

    def finish(self, locked=False):
        if not locked:
            with self.room:
                return self.finish(locked=True)
        if self.finished:
            return
        self.finished = True
        self.room.notify_all()
        try:
            self.client.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.client.close()
        self.bridge.forget(self)


def ports(values):
    out = []
    for v in values:
        local, _, remote = v.partition(':')
        out.append((int(local), int(remote or local)))
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('--console-ip', required=True, help="the devkit's IP address")
    p.add_argument('--listen', default='127.0.0.1', help='where this PC listens; 0.0.0.0 for the whole network')
    p.add_argument('--tcp', action='append')
    p.add_argument('--udp', action='append')
    p.add_argument('--drop', type=float, default=0.0)
    a = p.parse_args()
    tcp = ports(a.tcp or ['730'])
    udp = ports(a.udp or ['730'])
    b = Bridge(a.console_ip, a.listen, a.drop)
    threading.Thread(target=b.receive, daemon=True).start()
    address = b.check()
    if not address:
        sys.exit(f'no answer from {a.console}: is a FuelRod package with --enhanced_xam running there?')
    print(f'bridge {b.version} in the 360 at {address}')
    threading.Thread(target=b.tick, daemon=True).start()
    for local, remote in tcp:
        b.serve_tcp(local, remote)
        print(f'TCP {a.listen}:{local} -> 360 port {remote}')
    for local, remote in udp:
        b.serve_udp(local, remote)
        print(f'UDP {a.listen}:{local} -> 360 port {remote}')
    try:
        while True:
            time.sleep(3600)
    except KeyboardInterrupt:
        pass


if __name__ == '__main__':
    main()
