# kernelx.dll for the Windows emulator

The Xbox One's translated 360 DLLs import 55 functions from `kernelx.dll`, which Windows does not have. This one
forwards them to `kernel32.dll` and `ntdll.dll`. It also patches the emulator in memory when it loads:

- `Emu.exe`: the time base, so that guest time runs at the right speed, and the software XMA decoder, which it wakes
  every millisecond, hands one XMA packet at a time and keeps at its place when a game enables a running sound
  again (360 sound also needs the launch option `xma`, which `make_game.py --pc` sets)
- `VGPUDX12.dll`: tiled frames, 16-bit indices, half-pixel offsets, texture uploads, the byte order of frame copies,
  resolves into 16-bit integer textures and the filtering of those textures, the filters that shaders ask for
  themselves, and three crashes when a scene needs more graphics memory than it set aside or reads a texture back

Before the 360 starts, it copies the package's `HDD` folder, with your profile, to the emulated hard disk. With
`--plugin` or `--enhanced_xam`, `make_game.py` puts the plugins, `plugins.ini` and the loader in `HDD` too.
The comments in `kernelx.c` have the reasons for each patch.

The patches are for one build of each file: `Emu.exe` with time stamp 6b011ac5 and `VGPUDX12.dll` with 6b011a9d. The DLL
compares the time stamps and the bytes it replaces, and leaves anything else alone.

## Building

FuelRod-Sideload-PC comes with the built DLL. To build it yourself you need:

- MSVC 14.29 for x64. Set `VCBIN` to the folder with `cl.exe` if yours is not where `poc\vcbin.cmd` looks.
- the Windows SDK, for `dxc.exe`, `dxcompiler.dll` and `dxil.dll`. I used 10.0.26100; the scripts take the newest one
  below `C:\Program Files (x86)\Windows Kits\10\bin`. Set `DXC` to a `dxc.exe` to use the SDK it is in.
- Python 3.12 or later, as `py -3`
- FuelRod-Sideload-OG-PC next to this repository, or in the folder that `FUELROD_DIR` names. The build takes
  `VGPUDX12.dll` from it.

Then run this in the repository's folder:

    kernelx\build.cmd

It writes `work\kernelx\kernelx.dll`, and its last line should say `55 forwarded exports`. Copy the DLL next to `Emu.exe`
in FuelRod-Sideload-PC and in the packages you have. `make_game.py --pc` and `--blades --pc` put the newest build into each package they make, but packages made
before keep their own copy.

The first build also makes `shaders.h`: `patch_shaders.py` takes 16 shaders out of `VGPUDX12.dll` and adds the byte swap
that they lack, and fixes 12 EDRAM depth saves that mix the depth's bits into its stencil. Delete the file after a
change to that script, and rename the shader cache (`GPU_CACHE_NAME` in `kernelx.c`). Git ignores it, because most of it is Microsoft's shader
code. Don't publish it.

## Shader caches

`VGPUDX12.dll` keeps the shaders it compiled in `%LOCALAPPDATA%\<package identity>\ShaderCache` and does not notice
when their text changes. A stale cache shows old or unpatched shaders, for example after a `FUELROD_KX_SKIP` run
wrote one. To clear it, close `Emu.exe` and delete that `ShaderCache` folder. The identity is `FuelRodPC` for 360 games
and `FuelRodPCBlades` for the Blades dashboard. Leave the precompiled caches that come with a package
(`XeO3_ShaderCache\*.pak` next to `Emu.exe`).

## Files

- `kernelx.c`: the patches, and the copy of the `HDD` folder
- `texture_upload.h`: the patch for the texture uploads
- `xma_packets.h`: the patches for the XMA decoder: packet by packet, and the calls that games make to it
- `patch_shaders.py`: makes `shaders.h`
- `edram_hdr.hlsl`: moves HDR render targets in and out of EDRAM; `edram_shaders.py` compiles it
- `kernelx.def`, `add_forwarders.py`: the 55 forwarded functions, and the script that adds them to the DLL. `link` will
  not write forwarders to `KERNEL32` while the code imports from it.
- `system.def`: the functions that `kernelx.c` itself calls

## Debugging

The DLL reports each patch as a debug string that starts with `kernelx:`, which a debugger or Sysinternals
DebugView shows. These environment variables change what it does:

| Variable | Effect |
|---|---|
| `FUELROD_EMU_LOG=1` to `5` | Sets the emulator's log level; 5 logs everything to `stdout.txt` |
| `FUELROD_KX_DEBUG=1` | Counts the viewports it moved, in the debug strings |
| `FUELROD_KX_SKIP=<names>` | Leaves out the VGPUDX12 fixes named, separated by commas, to compare a picture without them: `copies`, `viewport`, `firstsample`, `uploads`, `packets`, `swizzle`, `heap`, `extents`, `indices`, `integer`, `normalized`, `halves`, `strips`, `jumps`, `samples`, `vertex`, `hdr`, `hdredram`, `wide`, `resolves`, `evictions`, `readback`, `filters`, `smooth`, `overlay`. For `Emu.exe`, `xma` leaves out the decoder's shorter waits and `xmapackets` the rest of the sound patches |
| `FUELROD_DRED=1` | Writes `kernelx-dred.txt` to the current folder. At the first access violation in `VGPUDX12.dll` it gets the fault offset, the registers, the stack and D3D12's reason if the device was removed. It also lists render targets that were kept or deleted, and allocations or readbacks that failed. The next run overwrites it |
| `FUELROD_PIX=<folder>` | Takes a PIX capture of one frame each time a file named `capture` appears in that folder. It loads `WinPixGpuCapturer.dll` from the newest PIX in `C:\Program Files\Microsoft PIX`; `FUELROD_PIX_DLL=<file>` names another one |
