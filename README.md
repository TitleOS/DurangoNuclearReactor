# DurangoNuclearReactor

A static PowerPC-to-x64 translator for running Xbox 360 XEX code under `Emu.exe` (xeo3), the
Xbox One's back-compat emulator, plus the tools that make packages with it. It is part of
the FuelRod project.

xeo3 has no JIT and no interpreter. It runs guest code only from DLLs made ahead of time, one pair
per XEX. Microsoft ships those for its back-compat titles; this project makes them for other games.

## Status

| Part | State |
|---|---|
| DLL interface and function table | Worked out; a home-built DLL loads and runs on a devkit |
| First hand-written guest function (`wcslen`) | Runs on the devkit in the 360 dashboard |
| Automatic translator | All instructions the 360's system modules use, checked against Microsoft's DLLs on a PC |
| Writing complete DLL pairs for a XEX | Works; a devkit loads and runs them |
| 360 dashboard 2.0.1888.0 ("Blades") | Runs on the devkit as FuelRod Blades 1888 (`--blades`), and on a PC (`--blades --pc`) |
| Original Xbox games (fusion) | Run on the devkit on my own translation of the XBE (`reactor xbe`, `--og`). Occasional graphics problems are present |
| Original Xbox games on Windows | Run on a PC with the Windows build of the emulator (`--og` with FuelRod-Sideload-OG-PC). No Xbox Live sign-in |
| 360 games on Windows | Run on a PC (`--pc`), with my fixes to the emulator's D3D12 renderer. They show more graphics problems than on the Xbox One |
| Plugins | Work on the devkit and on a PC (`--pc`), tried with `xbdm.xex` for retail consoles. Games can import from it. On the devkit a PC reaches xbdm through Enrichment's bridge (`--enhanced_xam`, `tools/bridge.py`) |

Which games run, and how far each gets, is in [FuelRod-Compatibility](https://github.com/TitleOS/FuelRod-Compatibility).

## Getting started

For the Xbox One you need a devkit, and on the PC:

- Python 3.12 or newer, with no extra packages
- Rust (`cargo`), which builds the translator the first time a tool needs it
- an x86-64 GNU `objdump`, on PATH or named by `OBJDUMP`
- `makepkg.exe` from the Microsoft GDK, which writes the package's `appdata.bin`. The tools look in
  `C:\Program Files (x86)\Microsoft GDK\bin`, or in the GDK that `GameDK` names; `MAKEPKG` names the file itself.
  I specifically used version 19401.6078 for myself, development & testing. You can obtain this, or any other version thanks to [rg-adguard](https://files.rg-adguard.net/files/201d9012-cee0-b88c-e66e-4a9d98bc9acd)
- MSVC 14.29, only for the startup DLL (and to build `kernelx.dll` yourself). The startup DLL is built when a package has an `HDD` folder, plugins or
  `--verbose`: for example with `--profile` or the original Xbox dashboard. Set `VCBIN` to the folder with
  `cl.exe` if yours is not where `poc\vcbin.cmd` looks

Games on Windows need no devkit, `makepkg` or MSVC. Python, Rust and `objdump` are enough, plus the Gaming Services
app that the Xbox app installs. See "Original Xbox games on Windows" and "360 games on Windows".

Put this repository and the FuelRod package side by side in one folder. The tools look for the package there; set
`FUELROD_DIR` for another place. Run the commands below in this repository's folder. No Microsoft or game files
are in this repository: the emulator comes with the FuelRod packages, and the games are yours.

    FuelRod\
      DurangoNuclearReactor\     this repository
      FuelRod-Sideload\          for 360 games
      FuelRod-Sideload-OG\       for original Xbox games
      FuelRod-Sideload-OG-PC\    for original Xbox games on Windows (no devkit needed)
      FuelRod-Sideload-PC\       for 360 games on Windows

For the Xbox One, deploy the package's folder to the devkit as a loose app, for example with the GDK's
`xbapp deploy`, and start it from the kit's home screen as "FuelRod <game>". If the kit shows "Something went wrong"
with 0x80832003, choose Use offline.

### 360 games

1. Download FuelRod-Sideload from [FuelRod-Sideload](https://github.com/TitleOS/FuelRod/releases) and unpack it to
   `FuelRod\FuelRod-Sideload`.
2. Copy the game into the package, each game in a folder of its own, for example
   `FuelRod-Sideload\Games\MyGame\default.xex` with the rest of its files next to it.
3. Translate it, add your 360 profile and make the package start the game:

       python tools\make_game.py ..\FuelRod-Sideload\Games\MyGame\default.xex --profile <file>

   The tool stops if there is no profile, because the game cannot save without one. "Profiles and saves" below says
   where to find yours. Once it is in the package, you can leave `--profile` out, as the examples below do. The other
   options are under "Making a game ready".
4. Deploy `FuelRod-Sideload`.

For the best picture, the GPU draws the game larger and shrinks it to the screen:

- On an Xbox One, twice as wide and as high. Ultimate Alliance 2 looks sharper with it and runs no slower on my
  devkit, a One:

      python tools\make_game.py ..\FuelRod-Sideload\Games\MyGame\default.xex --scale 2

- On an Xbox One X, four times as wide and as high. These options go to `ScorpioLaunchArguments.txt`, which only the
  One X reads, after `LaunchArguments.txt`:

      python tools\make_game.py ..\FuelRod-Sideload\Games\MyGame\default.xex --one-x-option scaling=4 --one-x-option scalingResolutions=0x0

  The emulator itself draws original Xbox games 4 times as large on a One X, and twice as large on a One. I have not
  tried this on a One X: my devkit is a One, and it ignores the One X file. I have not tried `--scale 2` with these
  options either, since the One X would then get `scaling` twice.

`--include_tu` adds the game's newest title update from Xbox Unity and translates the updated game too. The request
sends only the title ID. I tried it with Ultimate Alliance 2 and its Title Update #2. See "Title updates" below.

    python tools\make_game.py ..\FuelRod-Sideload\Games\MyGame\default.xex --include_tu

`--blades` makes a package of its own, `FuelRod-Sideload-Blades` next to `FuelRod-Sideload`, that boots the 360's
first dashboard, 2.0.1888.0, with no game. Give it a folder with the extracted files of the 1888 system update:
`xam.xex`, `dash.xex`, the other system XEXs and the `.xtt` fonts. `FuelRod-Sideload` stays as it is. Deploy
`FuelRod-Sideload-Blades`; the kit shows it as "FuelRod Blades 1888". See "The Blades dashboard" below.

    python tools\make_game.py --blades ..\Blades1888

### Original Xbox games

1. Download FuelRod-Sideload-OG from [FuelRod-Sideload-OG](https://github.com/TitleOS/FuelRod/releases) and unpack it to
   `FuelRod\FuelRod-Sideload-OG`. It has the original Xbox kernel in its `Flash` folder.
2. Extract the game to a folder anywhere outside the package, with `default.xbe` in it. `tools\god.py` extracts the
   disc of a Games on Demand package.
3. Translate it into a package of its own:

       python tools\make_game.py --og ..\OG\MyGame --package ..\FuelRod-Sideload-OG

   This writes `FuelRod-Sideload-OG-<title ID>` next to `FuelRod-Sideload-OG`, which stays as it is. The game is
   copied to its `DVD` folder. The network is off; `--allow_og_net` leaves it on, for system link.
4. Deploy `FuelRod-Sideload-OG-<title ID>`.

For the original Xbox dashboard, give its XBE. Its folder is the dashboard from a recovery disc (XDASH):

    python tools\make_game.py --og ..\original_xbox_dash\xboxdash.xbe --package ..\FuelRod-Sideload-OG --name "Xbox Dashboard"

The emulator already draws original Xbox games larger: twice as wide and as high on a One, four times on a One X.
For the best picture, add the extra edge smoothing that Microsoft's own package of Black, an original Xbox game,
turns on. It works on both consoles:

    python tools\make_game.py --og ..\OG\MyGame --package ..\FuelRod-Sideload-OG --option aaBoostOn --option aaBoostTargetMsaa=1

Star Trek: Shattered Universe starts with these options and its menu works; I have not looked at the effect in a
mission yet. A larger `--scale` (3 or 4) would replace the 2 on a One. I have not tried it with an original Xbox
game.

On a widescreen TV the emulator shows a standard-definition game (480 lines) at 4:3, with bars at the sides.
`--widescreen` makes it fill the screen, for any game: right for games with a widescreen setting of their own,
stretched for a game made only for 4:3. Games that run in HD (720p, 1080i) fill the screen anyway.

    python tools\make_game.py --og ..\OG\MyGame --package ..\FuelRod-Sideload-OG --widescreen

Star Trek: Shattered Universe fills the screen with it in a mission; its videos still leave a strip on the right.

Some games show the wrong picture in places: noise, scrambled text or pieces of other pictures. The Simpsons Hit & Run
did, in its title screen's PRESS START and all over its main menu. The emulator keeps converted copies of a game's
textures and only looks at a texture's contents again when it learns that the memory under it was written. It does not
learn that for memory my translated code writes, so when a game loads a new picture where an old one was, the old copy
is still drawn. `--texture-check` changes `xefu.xex`'s DLL so that it checks every texture's contents each time:

    python tools\make_game.py --og ..\OG\MyGame --package ..\FuelRod-Sideload-OG --texture-check

With it, The Simpsons Hit & Run's title screen and menus are right, and its gameplay runs without lag.

### Original Xbox games on Windows

This needs no devkit: Windows has its own build of the emulator, the one behind Microsoft's backward-compatible
original Xbox games on PC. FuelRod-Sideload-OG-PC is made from one of those, with its game taken out. You need the
Gaming Services app, which the Xbox app installs.

1. Download FuelRod-Sideload-OG-PC from [FuelRod-Sideload-OG-PC](https://github.com/TitleOS/FuelRod/releases) and
   unpack it to `FuelRod\FuelRod-Sideload-OG-PC`.
2. Extract the game to a folder outside the package, with `default.xbe` in it.
3. Translate it into a package of its own:

       python tools\make_game.py --og ..\OG\MyGame --package ..\FuelRod-Sideload-OG-PC

   This writes `FuelRod-Sideload-OG-PC-<title ID>` next to `FuelRod-Sideload-OG-PC`, with the game in its `Game`
   folder.
4. Start `Emu.exe` in that folder. You don't install or register anything.

Windows doesn't know about a PC package. It isn't in the Start menu, the Xbox app or anywhere else, and it has no
icon on the desktop. To play, run the package's `Emu.exe` as you would any other Windows program: double-click it in
File Explorer, or start it from a command prompt in that folder.

The window is called "FuelRod <game>". There is no Xbox Live: nobody is signed in, and saves stay on the PC, in
`%LOCALAPPDATA%\FuelRodOGPC\VirtualDrive`. All PC packages share that folder, so only one can run at a time; a second
one stops at once (the log says `Failed to create backing file`, gle=32). `--name` and `--option` work as on the
Xbox One; I have not tried `--allow_og_net` on PC. The other options only fit the Xbox One's emulator, and the PC mode
refuses them.

### 360 games on Windows

This needs no devkit either, but it is the newest part. Microsoft never released a 360 game for this emulator on PC,
so parts of its renderer had never met one. FuelRod-Sideload-PC has my fixes for what Ultimate Alliance 2 and Iron
Man ran into, in `kernelx.dll`; `kernelx/README.md` says how to build that yourself. Expect other games to find
more.

360 games show more graphics problems on the PC than on the Xbox One. Iron Man's first level drew right on the kit
from the start. On the PC, with the same translation, its ground and its explosions came out broken until I fixed
the renderer. If a game looks wrong on the PC, please [report it](#reporting-a-game) on GitHub, with a screenshot,
even when it plays.

1. Download FuelRod-Sideload-PC from [FuelRod-Sideload-PC](https://github.com/TitleOS/FuelRod/releases) and unpack it
   to `FuelRod\FuelRod-Sideload-PC`.
2. Extract the game to a folder outside the package, with `default.xex` in it.
3. Translate it into a package of its own, with your 360 profile:

       python tools\make_game.py --pc ..\360\MyGame\default.xex --profile <file>

   This writes `FuelRod-Sideload-PC-<title ID>` next to `FuelRod-Sideload-PC`, with the game in its `Game` folder.
   For an Xbox Live Arcade game, give the package file in place of `default.xex`. Some discs hold one too:
   Minecraft's `default.xex` is a launcher, and the game is the package 584111F7 on the disc.
4. Start `Emu.exe` in that folder. As with original Xbox games, the package isn't in the Start menu: you run its
   `Emu.exe` yourself.

The emulated hard disk is `%LOCALAPPDATA%\FuelRodPC\VirtualDrive`, shared by all 360 packages on the PC, so run one
at a time. The profile goes there at the first start. If your graphics are part of the processor, give them more
than 512 MB of memory in the UEFI settings if you can; I use 8 GB.

Only `--profile`, `--skip-profile`, `--include_tu`, `--name`, `--option`, `--plugin`, `--enhanced_xam` and
`--pc-package` go with `--pc`. The rest changes things in the Xbox One's emulator. With `--enhanced_xam`, Enrichment
is plugin 1 and the others follow. Plugins load and show their pop-ups, but a PC can't reach xbdm in the PC
emulator: it runs with the network off, and Enrichment's bridge needs the Xbox One's start-up DLL. With
`--include_tu` the update goes to `Game\$TitleUpdate`. When a PC package starts, `kernelx.dll` copies its `HDD`
folder to the emulated hard disk, as the start-up DLL does on the Xbox One (see "Profiles and saves"). It always
copies to the `FuelRodPC` disk, even for a package with another identity. With plugins, `make_game.py` puts them and
the loader in `HDD` too.

## Making a game ready

    python tools/make_game.py <package>/DVD/default.xex --package <package>

This checks the XEX, writes its two DLLs next to `Emu.exe`, and writes `LaunchArguments.txt` with the
game's folder (`dvd=`), title ID and media ID. `<package>` is a FuelRod package folder; the default is
`FuelRod-Sideload`. Then deploy the package. A Windows package, from `--pc` or from `--og` with a PC package, has
nothing to deploy: you start it where it is.

| Option | Effect |
|---|---|
| `--dvd PATH` | The game's folder inside the package, if the XEX is not in it yet |
| `--arguments-only` | Only writes `LaunchArguments.txt`, to switch to a game that was translated before. Keeps the identity, name and logos |
| `--keep-identity` | Keeps the package's identity, name and logos. Without it the identity becomes `FuelRod<title ID>-GAM0`, the name "FuelRod <game>" and the logos the game's icon; see "Package name and logos" |
| `--name NAME` | The name the kit shows, after "FuelRod": `--name "Ultimate Alliance 2"` gives "FuelRod Ultimate Alliance 2". Also works with `--arguments-only` and `--keep-identity` |
| `--pc` | Makes a package for the Windows emulator in a new folder, from FuelRod-Sideload-PC (or the PC package given with `--package`); see "360 games on Windows" |
| `--pc-package FOLDER` | Where `--pc` puts the package; normally `FuelRod-Sideload-PC-<title ID>` next to the template |
| `--scale N` | The GPU draws 2, 3 or 4 times as wide and as high. Ultimate Alliance 2 looks sharper with 2 and runs no slower on the devkit; I have not tried 3 or 4 in a 3D game |
| `--resolution N` | The screen size that the game is told about: 720 or 1080 (normally 1080) |
| `--option NAME[=VALUE]` | Adds a launch option, after checking its name and value; `tools/emu_options.py` lists them |
| `--one-x-option NAME[=VALUE]` | The same, for the Xbox One X only, in `ScorpioLaunchArguments.txt` |
| `--profile FILE` | Needed for a 360 game, unless the package already has exactly one profile. Signs in this 360 profile when the game starts, so that it can save, and skips "Getting your Xbox 360 info". See "Profiles and saves" |
| `--skip-profile` | Makes the package without a profile, for programs that do not save, such as XeXMenu; a game cannot save with it. Skips "Getting your Xbox 360 info" too, also with an account signed in |
| `--include_tu` | Adds the game's newest title update from Xbox Unity (only the title ID is sent), for the XEX's media ID and version, and makes the DLLs for the patched game; see "Title updates" |
| `--delete_from_hdd PATH` | Deletes this file from the emulated hard disk at every start, before the `HDD` folder is copied; PATH starts at the top of that disk. Kept in the package's `HDD-delete.txt`; see "Deleting from the emulated hard disk" |
| `--plugin FILE` | Loads a 360 plugin before the game and lists it in the package's `plugins.ini` |
| `--enhanced_xam` | Adds Enrichment, my plugin with freeBOOT/RGH changes: for now system link without the 30 ms ping limit and a network bridge over UDP 3074 for xbdm (`tools/bridge.py` on the PC); a Console Configuration tab in the guide, and no Xbox Live buttons on its Home tab. Also changes `huduiskin.xex` for its pop-up |
| `--verbose` | Logs what the emulator, its faults, its threads and the 360's network do; see "If a game does not run" |
| `--memory-dump` | Lets `tools/memory_dump.py` copy the running game's memory to the PC; see "Memory dumps" |
| `--fps-counter` | Shows the frames per second in the top left of the picture, for 360 and original Xbox games (also with `--og`); see "Frame counter" |

One package can hold many games, each in a folder of its own with its DLL pair next to `Emu.exe`.
`make_game.py` first decrypts encrypted XEX files, as on retail discs, with `xextool.exe` from the package's `Flash`
folder. It leaves the game's own file as it is.

### The Blades dashboard

`python tools/make_game.py --blades <folder>` makes a package of its own that boots the 360's first dashboard,
2.0.1888.0, with no game. The folder holds the extracted files of the 1888 system update: `xam.xex`, `dash.xex`, the
other system XEXs and the `.xtt` fonts. I downloaded and extracted the [Xbox 360 Dashboard Update 2.0.1888.0](https://digiex.net/threads/xbox-360-dashboard-update-2-0-1888-0-download.6730/) from Digiex for this purpose. The tool copies the FuelRod package (`--package`), which stays as it is, to
`FuelRod-Sideload-Blades` next to it (`--blades-package` for another folder). The copy has no games and no plugins,
since 1888's XAM has other addresses than the emulator's. The kit shows it as "FuelRod Blades 1888".
`tools/blades.py` does the rest: it decrypts the 1888 XEXs and signs them with the devkit key, makes XAM report
version 2.0.17003.0, and changes three pieces of code that only the translation sees: an XInputd call, and the font
signature checks in XAM and in `dash.xex`, which has its own copy of XUI.

With `--pc`, the package is for the Windows emulator instead, made from FuelRod-Sideload-PC, in
`FuelRod-Sideload-PC-Blades`. Start its `Emu.exe`.

    python tools\make_game.py --blades ..\Blades1888 --pc

The Windows emulator does not start without a disc in `Game`, so the tool puts a copy of `dash.xex` there, and the
dashboard shows it as "Unrecognized Disc". The package has an emulated hard disk of its own,
`%LOCALAPPDATA%\FuelRodPCBlades\VirtualDrive`, so 1888 does not see the profiles and saves of your other PC packages.

### Original Xbox packages

`python tools/make_game.py --og <folder>` makes a package of its own for an original Xbox
game, run by the emulator's original Xbox mode (`fusion`). The folder is the game, extracted, with `default.xbe` in it;
it is copied to the package's `DVD` folder, and `reactor xbe` translates the XBE into the `xefu_<signature>.dll` that
the emulator looks for. The package is made from FuelRod-Sideload-OG (or the package given with `--package`), which
stays as it is, without its 360 games, plugins, Enrichment and XAM changes, and goes to
`FuelRod-Sideload-OG-<title ID>` next to it (`--og-package` for another folder). It gets the original Xbox kernel from
that package's `Flash` folder (`--og-kernel` gives another one), a change to `xefu.xex`'s DLL so that XBEs with
patched code load,
and the identity `FuelRod<title ID>-GAM0`. The network is off (`noNet`); `--allow_og_net` leaves it on.
`--widescreen` takes the side bars away from standard-definition pictures (a change to `xefu.xex`'s DLLs).
`--texture-check` fixes textures that show an earlier picture (a change to `xefu.xex`'s DLL).
`--og` also takes an XBE file, for a folder whose XBE has another name.

The original Xbox dashboard runs too: `--og <folder>\xboxdash.xbe` with the dashboard from a recovery disc (XDASH,
title FFFE0000) reaches its main menu and its Settings. Its files go to its own drive, C:, which the emulator keeps
on the 360 hard disk in `Compatibility\Dash` (the package's `HDD` folder). As a debug XBE it takes three more changes,
in the package's copies: the emulator's original Xbox kernel goes on when the header signature or the allowed media
do not check out, the entry point and kernel import table lose their debug key, and its two debug kernel imports
point at retail functions. One thing is still wrong: the emulator draws the highlighted menu item as a black bar.
`tools/og.py` has the details.

With a PC package as `--package` (FuelRod-Sideload-OG-PC, for the Windows emulator), `--og` makes a package for
Windows instead, in `FuelRod-Sideload-OG-PC-<title ID>`. The game goes to `Game`, where the PC emulator looks for
it: it has no `dvd` option. `reactor xbe --pc --fixed-hardware` translates the XBE. The PC emulator does not map the
hardware pages, so a plain read of the audio registers would end the process. The PC build of `xefu.xex`'s DLL gets
the same change that lets patched XBEs load, at another address. `LaunchArguments.txt` has one option per line, with
`noCS`: without it the emulator keeps saves in the Xbox cloud and wants a signed-in Xbox Live user, which a package
of my own cannot have. The package keeps the identity `FuelRodOGPC`; only its name changes.

### Title updates

`--include_tu` puts the newest update that Xbox Unity has for the XEX's media ID and version in
the game's folder, as `$TitleUpdate\<title ID>\tu<XEX version>_00000000`, where Microsoft's own back-compat packages
keep theirs and where XAM looks first. XAM applies it when the game starts, and the emulator then wants a DLL pair for
the patched game, named after the header that XAM makes. The tool makes that header from the update's `default.xexp`
(an LZX delta of the old one, `tools/lzx.py`), translates the patched image from `xextool -p`, and checks that both
have the same page hashes. I tried it on the devkit with Ultimate Alliance 2 and its Title Update #2 (0.0.0.1 to
0.0.2.1). Do not put updates on the emulated hard disk under `Content\0000000000000000\<title ID>\000B0000`: XAM reads
one there too, but the game then hangs before its code loads.

### Deleting from the emulated hard disk

The package cannot remove what is already on its emulated hard disk, and the 360's own dashboards only delete saves
and profiles there. The Xbox One's settings can clear all 360 storage, but nothing less. `--delete_from_hdd PATH` adds
PATH to the package's `HDD-delete.txt`, and the start-up DLL deletes each file listed there from that disk when the
package starts, before it copies the `HDD` folder. Write one path a line, from the top of the disk, such as
`Content\0000000000000000\4156082F\000B0000\tu00000001_00000000`; lines that start with `#` are notes. Paths name
plain files only, with no drive letter or `..`. The log says `deleted`, `nothing to delete at` or `cannot delete` for each. The list stays
until `HDD-delete.txt` is edited or deleted, so a file listed there that the `HDD` folder also has is replaced by the
package's copy at every start. The PC modes refuse this option. On Windows the emulated hard disk is a plain folder,
`%LOCALAPPDATA%\<identity>\VirtualDrive`, so you can delete the file there yourself.

### Profiles and saves

A 360 game cannot save without a 360 profile. The emulator has none of its own, and without Xbox Live it cannot
download yours, so `make_game.py` asks for one for every 360 game. It uses the profile in the package if there is
exactly one; with more, it lists them and you pick one with `--profile`. Original Xbox games do not need a profile.

`--profile` takes a profile file as it is on a 360's hard disk or USB stick:
`Content\<XUID>\FFFE07D1\00010000\<XUID>`. An Xbox Live profile works without an internet connection and without a
password; an offline profile should too, but I have not tried one. The tool puts the profile in the package's `HDD`
folder. When a game starts, the start-up DLL copies everything in `HDD` to the emulated hard disk, except for files
below `Content` that are already there. So the profile on the console keeps its progress, and the one in the package
stays as it was. All packages share one emulated hard disk. A package with a profile in it is personal: do not
share it.

### If a game does not run

Make it again with `--verbose`, capture the devkit's debug output in a text file, and run
`python tools/read_log.py <log> --package <package>`. The log shows which DLLs and files the
emulator opens and why it gives up, and names the 360 code that each thread is in. Running
`make_game.py` without `--verbose` turns the logging off again.

The PC modes refuse `--verbose`. For a 360 game on Windows, set `FUELROD_EMU_LOG` to a level from 1 to 5 before you
start `Emu.exe`. `kernelx.dll` reads it, and the emulator writes its log to
`%LOCALAPPDATA%\FuelRodPC\logs\stdout.txt`. `kernelx/README.md` lists the other variables.

### Reporting a game

The list of games that people have tried, and how far each gets, is in its own repository,
[FuelRod-Compatibility](https://github.com/TitleOS/FuelRod-Compatibility). When you try a game, look through its
[issues](https://github.com/TitleOS/FuelRod-Compatibility/issues) for it, by its name or title ID. If nobody has
written it up yet, open one with the
[Game report](https://github.com/TitleOS/FuelRod-Compatibility/issues/new?template=game-report.yml) form. That
matters most when the game doesn't start, stops partway or crashes: the form asks for the command you ran and the
log, and those show me where it went wrong. If someone has already reported the game, add what you saw to their
issue instead of starting a new one.

A report that a game works from start to finish helps me just as much. I can only test a few games myself, and the
issues are how I know which ones run.

### Memory dumps

Make the game with `--memory-dump`, run it to the moment you want to look at, and run
`python tools/memory_dump.py take dump.bin --console <kit IP>`. That asks the package for a copy of every readable
page of the guest's memory (with `--ppc`, the 360 side's), copies it here and deletes it on the kit; it takes a few
minutes, and the game keeps running meanwhile. `memory_dump.py regions` and `find` read the file. It goes through the
game's own T: drive with the GDK's `xbcp /x:<kit IP>/title`.

Dumps work on the Xbox One only: the PC modes refuse `--memory-dump`, and `memory_dump.py` only talks to a kit. On
Windows the emulator is an ordinary process, so Task Manager's "Create memory dump file" saves all of its memory.

### Frame counter

Make the game with `--fps-counter`, and the package shows the frames per second in green on a dark box in the top
left, updated each second. It counts the pictures the emulator hands to the console: one
per game frame. Star Wars: Battlefront III's development build draws its own counter, and both read 30 on its title
screen; The Simpsons Hit & Run shows 30. Right after a long pause, such as loading, it can show 0 for a second.
`startup/fps.h` takes the place of `DXGIXPresentArray` in `VGPUDX11.dll`'s import table and draws with the console's
D3D11.x `ClearView`, at offsets from the GDK's `d3d11_x.h`. The PC modes refuse `--fps-counter`, since the Windows
emulator draws with `VGPUDX12.dll` instead.

### Package name and logos

Each build names the package after its game. The identity in `AppxManifest.xml` becomes `FuelRod<title ID>-GAM0`
and its name becomes "FuelRod" and the game's name. The GDK's `makepkg` writes `appdata.bin` again, and
`Logo.png`, `SmallLogo.png` and `StoreLogo.png` become the game's icon from Xbox Unity, looked up by title ID (only
the title ID is sent). Xbox Unity's icons are 64x64; the tool enlarges them to the logos' size. Titles that Xbox Unity
does not know, such as most homebrew, and builds without a network connection keep the FuelRod logos. Original Xbox
packages (`--og`) always show the original Xbox's icon instead: the logos of `FuelRod-Sideload-OG`.
A new identity is a new app on the kit, and the old one stays installed. Saves
are not lost, since all packages share the emulated hard disk. Use `--keep-identity` for a package that should
keep its name. The game's name comes from the XEX itself (the title name in its SPA
resource), else from Xbox Unity, else it is the title ID; homebrew usually has no SPA. `--name` gives another one.
Every build, also with `--arguments-only` or `--keep-identity`, sets the publisher's name to TitleOS. The
identity's `Publisher` (`CN=TempPublisher`) stays: it is part of the package family name, so changing it would
make every package a new app.

On Windows the emulator reads `MicrosoftGame.config` instead of `AppxManifest.xml`. Nothing gets installed, so
there's no `makepkg` and no `appdata.bin`. A PC package keeps its template's identity in that file: `FuelRodPC` for
360 games, `FuelRodOGPC` for original Xbox games and `FuelRodPCBlades` for the Blades dashboard. The emulator keeps
its hard disk in `%LOCALAPPDATA%\<identity>`, so all PC packages of one kind share their saves. The tool only changes
the name, in three places: `DefaultDisplayName` in `MicrosoftGame.config`, which is also the window's title,
`DisplayName` in `appxmanifest.xml` and `titlename` in `EmuMenu\EmuMenuLaunchArguments.txt`. The logos stay the
template's. The window's icon is `Default.ico`, the FuelRod logo with the 360 banner or the original Xbox logo. The
PC templates' `Publisher` is `CN=TitleOS`.

## Which XEX files the emulator accepts

`Emu.exe` checks the RSA signature of every XEX header against two keys, devkit and retail, and takes
either one. It accepts nothing else: an unsigned or altered header gives C8004005, a wrong header
hash C8004004.

- The devkit key is tried first (public key at 0x1400e6ac0 in the `Emu.exe` of Microsoft's package of Black, the
  build in FuelRod-Sideload) and goes with an
  all-zero AES key. The retail key (0x1400e69b0) goes with the retail AES key. The key that fits decides
  how the image is decrypted; the file's own devkit or retail marking is not looked at.
- The 360 system modules, XAM included, are signed with the devkit key. Retail games and title updates
  fit the retail key.
- I did not see XAM add a key check of its own; it leaves this to the emulator.
- `tools/xex_signature.py game.xex` tells which key fits. It does the same calculation as `Emu.exe`.
- To re-sign a XEX with the devkit key: `xextool -m d -o new.xex old.xex`. If that changes the header,
  it also changes the header hash, and with it the name of the DLL that the XEX needs.

I worked this out from static analysis and by running the calculation on real files. It covers XEX files only; I
have not worked out which signatures the emulator accepts on packages (GOD, STFS).

## Layout

- `tools/`: Python 3.12 scripts with no extra packages.
  - `xex.py`: XEX header, the DLL name it needs, imports, unpacking (unencrypted files).
  - `xex_signature.py`: whether the devkit or the retail key signed a XEX.
  - `stfs.py`: reads 360 content packages (CON, LIVE, PIRS), such as title updates, and the files in them.
  - `title_update.py`: `--include_tu`; `lzx.py`: LZX and LZX delta decompression, for the patched header.
  - `make_game.py`: makes a game ready for FuelRod; see above.
  - `blades.py`: the Blades package behind `--blades`.
  - `og.py`: the original Xbox package behind `--og`; `xbe.py` reads XBEs, `god.py` extracts a disc image.
  - `pc360.py`: the 360 packages for Windows behind `--pc`.
  - `read_log.py`: adds 360 addresses to a log made with `--verbose`.
  - `memory_dump.py`: copies the guest's memory from a package made with `--memory-dump`.
  - `xam_changes.py`: the changes to XAM behind `--skip-profile`, `--profile`, `--plugin` and `--enhanced_xam`.
  - `enrichment.py`: Enrichment's changes to XAM's code, for `--enhanced_xam`.
  - `bridge.py`: the PC side of Enrichment's network bridge: xbdm in the emulated 360 on 127.0.0.1:730.
  - `xbdm_id.py`: gives an `xbdm.xex` the module ID that games ask for.
  - `reactor.py`: builds and runs the translator in `reactor/`.
  - `vgpu.py`: a fix to the Xbox One emulator's graphics DLLs, which the Blades dashboard needed.
  - `xeo3.py`: shared helpers that read Microsoft's translated DLLs.
  - `emu_options.py`: lists the launch options in `Emu.exe` and checks them.
  - `package_identity.py`: the package's identity, name, publisher and the icon from Xbox Unity.
- `reactor/`: the translator and its checker (Rust).
- `loader/`: `XamUIAutomation.xex`, which loads the plugins, and `launch.xex`, which some plugins look for.
  Written for this project and built with the 360 SDK; only the built files are here.
- `enrichment/`: `Enrichment.xex`, the plugin behind `--enhanced_xam`; built the same way.
- `startup/`: the DLL that fills the emulated hard disk, passes the bridge's datagrams (`network.h`), with
  `--verbose` logs, with `--memory-dump` writes memory dumps (`dump.h`), and with `--fps-counter` shows the frame
  rate (`fps.h`).
- `kernelx/`: the source of the `kernelx.dll` that lets the Windows emulator run 360 games, with my fixes to its
  renderer; its README says how to build it. FuelRod-Sideload-PC comes with the built DLL.
- `poc/`: `vcbin.cmd`, which says where MSVC is, for `startup/build.cmd` and `kernelx/build.cmd`.
- `work/`: the builds of the startup DLL and `kernelx.dll`; made by the tools and ignored by git.

## Licence

Mozilla Public License 2.0 with the Commons Clause: you may use, change and share this, but not sell it. The full
text is in `LICENSE`.
