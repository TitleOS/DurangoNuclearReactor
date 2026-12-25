/* Part of startup.c: goes between Emu.exe and the driver that passes the 360's Ethernet frames, in two
   entries of Emu.exe's import table.

   - The bridge (Enrichment, tools/bridge.py). From the local network only UDP 3074 reaches the
     360, and the 360's network stack keeps that port for itself. So bridge datagrams
     come to UDP 3074 starting with "FRB1", and get port BRIDGE_PORT here before the 360 sees them; what
     the 360 sends from BRIDGE_PORT leaves from 3074. Other traffic on 3074, such as system link, is not
     changed.
   - With --verbose, logger.h's show_frame reports the frames. */
#define BRIDGE_PORT 37300
#define OUTSIDE_PORT 3074

typedef int(__stdcall *overlapped_result)(handle, u8 *, u32 *, int);
typedef int(__stdcall *write_file)(handle, const u8 *, u32, u32 *, void *);
static overlapped_result real_result;
static write_file real_write;

/* The UDP header of an IPv4 frame, or 0. */
static u8 *udp_of(u8 *f, u32 size)
{
    u8 *ip = f + 14, *udp;
    if (size < 14 + 20 + 8 || f[12] != 8 || f[13] || (ip[0] >> 4) != 4 || ip[9] != 17) return 0;
    if ((ip[6] & 0x3f) || ip[7]) return 0;                      /* a fragment */
    udp = ip + (ip[0] & 15) * 4;
    return udp + 8 <= f + size ? udp : 0;
}

/* Sets a port of a UDP header (at[0..1]) and corrects the checksum, as RFC 1624 says. 0 means "none". */
static void set_port(u8 *udp, u8 *at, u16 port)
{
    u32 sum = (u32)udp[6] << 8 | udp[7], old = (u32)at[0] << 8 | at[1];
    at[0] = (u8)(port >> 8);
    at[1] = (u8)port;
    if (!sum) return;
    sum = (~sum & 0xffff) + (~old & 0xffff) + port;
    sum = (sum & 0xffff) + (sum >> 16);
    sum = (sum & 0xffff) + (sum >> 16);
    sum = ~sum & 0xffff;
    if (!sum) sum = 0xffff;                                     /* 0 would mean "no checksum" */
    udp[6] = (u8)(sum >> 8);
    udp[7] = (u8)sum;
}

static void bridge_in(u8 *f, u32 size)
{
    u8 *udp = udp_of(f, size);
    if (udp && udp[2] == OUTSIDE_PORT >> 8 && udp[3] == (OUTSIDE_PORT & 255) && udp + 12 <= f + size &&
        udp[8] == 'F' && udp[9] == 'R' && udp[10] == 'B' && udp[11] == '1')
        set_port(udp, udp + 2, BRIDGE_PORT);
}

static void bridge_out(u8 *f, u32 size)
{
    u8 *udp = udp_of(f, size);
    if (udp && udp[0] == BRIDGE_PORT >> 8 && udp[1] == (BRIDGE_PORT & 255)) set_port(udp, udp, OUTSIDE_PORT);
}

void *_ReturnAddress(void);
#pragma intrinsic(_ReturnAddress)
static int __stdcall our_result(handle file, u8 *overlapped, u32 *size, int wait)
{
    u64 from = (u64)_ReturnAddress() - (u64)emu;
    int ok = real_result(file, overlapped, size, wait);
    if (ok && from == 0xaddfa) {                                /* the frame and the OVERLAPPED are in one object */
        u8 *f = overlapped - 0x6d0 + 0x26;
#ifdef VERBOSE
        show_frame("in", f, *size);
#endif
        bridge_in(f, *size);
    }
    return ok;
}

static int __stdcall our_write(handle file, const u8 *data, u32 size, u32 *written, void *overlapped)
{
    if ((u64)_ReturnAddress() - (u64)emu == 0xadf54) {
#ifdef VERBOSE
        show_frame("out", data, size);
#endif
        bridge_out((u8 *)data, size);                           /* Emu.exe's own buffer, not used after this */
    }
    return real_write(file, data, size, written, overlapped);
}

static void start_network(void)
{
    typedef int(__stdcall *protect)(void *, u64, u32, u32 *);
    handle k = LoadLibraryW(SYSTEM);
    protect change = k ? (protect)GetProcAddress(k, "VirtualProtect") : 0;
    void **result, **write;
    u32 old;
    if (!emu || !change) {
        OutputDebugStringA("FUELROD: network frames are not seen: no bridge\n");
        return;
    }
    result = (void **)(emu + 0xc37e0);
    write = (void **)(emu + 0xc3758);
    real_result = (overlapped_result)GetProcAddress(k, "GetOverlappedResult");
    real_write = (write_file)GetProcAddress(k, "WriteFile");
    if (*result != (void *)real_result || *write != (void *)real_write || !change(write, 0x90, 4, &old)) {
        OutputDebugStringA("FUELROD: network frames are not seen: no bridge\n");
        return;
    }
    *result = (void *)our_result;
    *write = (void *)our_write;
    change(write, 0x90, old, &old);
    OutputDebugStringA("FUELROD: network frames are seen: the bridge is on\n");
}
