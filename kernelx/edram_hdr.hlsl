/* Moves an HDR render target in and out of VGPUDX12's EDRAM buffer. The 360's 2_10_10_10_FLOAT has 32 bits a pixel;
   kernelx.c draws it as R16G16B16A16_FLOAT, which these see as two 32-bit words (R32G32_UINT). edram_shaders.py
   compiles this for 1x, 2x and 4x (SAMPLES), once as a compute shader that saves and once as a pixel shader that loads.
   EDRAM is 2048 tiles of 80 by 16 words. With 2x and 4x the samples of a pixel are side by side or on top of each
   other, and every other pair is mirrored. */
cbuffer constants : register(b0) {
    int4 area;                      /* z, w: size in pixels */
    int4 unused[2];
    int scale, first_tile, sample_index, pitch;     /* pitch in tiles */
};
RWStructuredBuffer<uint> edram : register(u0);
#define COPY 2621440                /* words of EDRAM; with a scale above 1 there is a copy for each part of a pixel */

/* 7e3: 7 bits of mantissa and 3 of exponent, 1/4 is 80h. Below that it is linear, in steps of 1/512. */
uint to_7e3(float v) {
    v = min(max(v, 0), 31.875);     /* max() turns a NaN into 0 */
    return v < 0.25 ? (uint)round(v * 512) : (asuint(v) - 0x3e000000 + 0x7fff) >> 16;
}
float from_7e3(uint v) {
    return v < 0x80 ? v / 512.0 : asfloat((v << 16) + 0x3e000000);
}
uint pack(uint2 p) {
    float4 c = f16tof32(uint4(p.x & 0xffff, p.x >> 16, p.y & 0xffff, p.y >> 16));
    return to_7e3(c.r) | to_7e3(c.g) << 10 | to_7e3(c.b) << 20 | (uint)round(saturate(c.a) * 3) << 30;
}
uint2 unpack(uint v) {
    uint4 c = f32tof16(float4(from_7e3(v & 0x3ff), from_7e3(v >> 10 & 0x3ff), from_7e3(v >> 20 & 0x3ff), (v >> 30) / 3.0));
    return uint2(c.r | c.g << 16, c.b | c.a << 16);
}
uint mirror(uint v) { return v == 1 || v == 2 ? v ^ 3 : v; }            /* 0 1 2 3 -> 0 2 1 3 */
uint mirror2(uint v) { return v - 2 < 4 ? v ^ 6 : v; }                  /* 2 3 4 5 -> 4 5 2 3 */

#ifdef SAVE
#if SAMPLES > 1
Texture2DMS<uint2> surface : register(t0);
#define READ(at, s) surface.Load(at, s)
#else
Texture2D<uint2> surface : register(t0);
#define READ(at, s) surface.Load(int3(at, 0))
#endif
[RootSignature("CBV(b0), DescriptorTable(SRV(t0, numDescriptors = 2)), DescriptorTable(UAV(u0, numDescriptors = 2))")]
[numthreads(640, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {                             /* x: word in the tile, y: tile */
    uint x = id.x % 80, y = id.x / 80, s = 0;
    int2 tile = int2(id.y % (uint)pitch, id.y / (uint)pitch), at;
#if SAMPLES == 1
    at = tile * int2(80, 16) + int2(x, y);
#elif SAMPLES == 2
    uint m = mirror2((y & 3) << 1 | x & 1);
    s = x >> 1 & 1;
    at = tile * int2(80, 8) + int2((x & ~3) + (m & 3), (y >> 1 & ~1) + (m >> 2));
#else
    uint a = mirror(x & 3), b = mirror(y & 3);
    s = b & 1 | (a & 1) << 1;
    at = tile * int2(40, 8) + int2((x >> 2) * 2 + (a >> 1), (y >> 1 & ~1) + (b >> 1));
#endif
    if (any(at >= area.zw)) return;
    for (int j = 0; j < scale; j++)
        for (int i = 0; i < scale; i++)
            edram[(j * scale + i) * COPY + (first_tile + id.y & 2047) * 1280 + id.x] = pack(READ(at * scale + int2(i, j), s));
}
#else
[RootSignature("RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT), DescriptorTable(UAV(u0, numDescriptors = 2)), CBV(b0)")]
uint2 main(float4 position : SV_Position) : SV_Target {
    uint2 full = (uint2)position.xy, at = full / (uint)scale, part = full % (uint)scale;
    uint x = at.x, y = at.y, s = sample_index, word, tile;
#if SAMPLES == 1
    word = (y & 15) * 80 + x % 80;
    tile = (y >> 4) * pitch + x / 80;
#elif SAMPLES == 2
    uint m = mirror2((y & 1) << 2 | x & 3);
    word = (m >> 1 | y << 1 & 12) * 80 + (x & ~3) % 80 + (m & 1 | s << 1);
    tile = (y >> 3) * pitch + x / 80;
#else
    uint a = mirror((x & 1) << 1 | s >> 1), b = mirror((y & 1) << 1 | s & 1);
    word = (b | y << 1 & 12) * 80 + (x & ~1) % 40 * 2 + a;
    tile = (y >> 3) * pitch + x / 40;
#endif
    return unpack(edram[(part.y * scale + part.x) * COPY + (first_tile + tile & 2047) * 1280 + word]);
}
#endif
