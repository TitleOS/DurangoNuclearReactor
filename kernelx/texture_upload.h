/* VGPUDX12 uploads most textures with a compute shader, but DXN, 16_16 and 24_8 float ones with the CPU
   (RVA fcbc8): it copies the texture out of guest memory with its bytes swapped, then checksums it. That path
   leaves the pages unprotected (tracker state 0), which counts as "always changed", so the copy and the checksum
   run again at every bind: 75% of the GPU thread in MUA2's first level. This runs in its place and write-protects
   the pages first (state 1, with a version), as the compute path does, so that the next bind finds them unchanged
   until the game writes to them. The two calls in fcbc8 that take the protection off again are patched out. Those
   also read back what the GPU owns (state 2), but only after the copy; here that comes first. */
#define GPU_UPLOAD 0xfcbc8          /* upload(uploader, context) */
#define GPU_UPLOAD_CALL 0x68ca9     /* its only call */
#define GPU_RELEASE 0x611b4         /* release(tracker, address, size): read back, unprotect, state 0 */
#define GPU_RELEASE_CALL1 0xfce05
#define GPU_RELEASE_CALL2 0xfce1c
#define GPU_PROTECT 0x61758         /* protect(tracker, address, size): state 0 to 1 */
#define GPU_TRACKER 0x7e87b0
typedef void (*UPLOAD)(unsigned char *uploader, void *context);
typedef void (*PAGES)(unsigned char *tracker, DWORD at, DWORD size);

static void own_pages(DWORD at, DWORD size) {
    unsigned char *tracker = *(unsigned char **)(gpu + GPU_TRACKER);
    DWORD page, last;
    if (!size)
        return;
    last = (at + size - 1) >> 12;
    for (page = at >> 12; page <= last; page++)
        if (*(DWORD *)(tracker + 0x290 + (u64)page * 0x28) == 2) {
            ((PAGES)(gpu + GPU_RELEASE))(tracker, at, size);
#ifdef STATE
            STATE[3]++;
#endif
            break;
        }
    ((PAGES)(gpu + GPU_PROTECT))(tracker, at, size);
}

static void texture_upload(unsigned char *uploader, void *context) {
    DWORD *key = (DWORD *)(*(unsigned char **)(uploader + 8) + 0x10);       /* +4 address, size, mips, their size */
    if (key[1] < 0x20000000 && key[2] < 0x20000000) {
        own_pages(key[1], key[2]);
        if (key[3] && key[3] < 0x20000000)
            own_pages(key[3], key[4]);
    }
#ifdef STATE
    STATE[1]++;
#endif
    ((UPLOAD)(gpu + GPU_UPLOAD))(uploader, context);
}
