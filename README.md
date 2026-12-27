<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="installer/brand/restrike-dark.svg">
    <img src="installer/brand/restrike.svg" alt="Restrike" width="420">
  </picture>
</p>

<p align="center"><b>inFamous (PlayStation 3, 2009) as a native Windows program, made for smooth and responsive play.</b></p>

<p align="center"><img src="docs/images/launcher.png" alt="The Restrike launcher" width="820"></p>

Restrike is a fork of [inFAMOUSreborn Tuned](https://github.com/dombom645/inFAMOUSreborn-tuned) by **dombom645**, which
is a fork of [inFAMOUSreborn](https://github.com/whompay/inFAMOUSreborn) by **whompay** and contributors.

| Who | What they made |
|---|---|
| **whompay** and contributors | The port itself: the game running on a PC, its settings, trainer, keyboard and mouse support |
| **dombom645** | Most of the speed, many fixes, picture mods, the launcher with mods and saves. They [allowed us to build on it](https://github.com/dombom645/inFAMOUSreborn-tuned/issues/1) |
| **Restrike** | Lower input delay, fewer freezes, a stable picture at the highest settings, smoother movement, support for the USA PlayStation Store version, and its own launcher, Setup and updates ([details](#what-restrike-adds)) |

**You need your own copy of the game**: the European disc (`BCES00220`), the USA disc (`BCUS98119`) or the USA PlayStation
Store version (`NPUA80480`).
You build the game on your own PC from that copy. The game and its data files are not included here; the patches quote parts of its translated code.

> **Work in progress.**
>
> This fork of [Restrike](https://github.com/Drakfix/Restrike) adds native mouse look. Updates come from
> [daichiro07-png/Restrike](https://github.com/daichiro07-png/Restrike/releases). Install it in a separate folder
> and use **Saves** > **Copy from another install** to transfer progress.

## What Restrike adds

**Smoother and more direct**

- **Lower input delay.** A finished frame is shown right away instead of waiting for the next one to begin. With a 60 fps
  limit, the delay inside the game went from 29.8 to 16.8 ms; without a limit from about 17 to 15 ms.
  *Off by default: `FLIP_HAND=1`.*
- **Fewer freezes when something new appears.** Tuned prepares a recorded list of effects before the game starts. Restrike
  also prepares the shaders missing from that list. One of those could freeze the picture for up to 219 ms. *On.*
- **A smoother forward roll.** Cole no longer snaps upright at the end. *On; **Settings** > **General** > **Forward Roll**
  brings the original back.*
- **Run by default** on the keyboard; Shift then walks. *Off; **Settings** > **Default Movement (Keyboard)**.*

**A stable picture at the highest settings**

- **No more frozen picture at a high detail distance.** The game throws a frame away when its drawing commands do not fit into
  5 MB. The commands have more room now. *On.*
- **No more green or wrong textures** on some starts, which stayed until the game was closed. *On.*
- We also found and fixed objects blinking and frames cut in two at a high detail distance. dombom645 fixed both in Tuned as
  well, and Restrike now uses their versions.

**A second version of the game**

- **The USA PlayStation Store version works too** (`NPUA80480`), besides the European disc. Setup recognizes it by itself, and
  the launcher can convert saves between the two. It is newer and less tested ([details](#which-copies-work)).

**Launcher, Setup and updates**

- **A launcher for mouse, keyboard and controller,** with the picture from your own copy of the game behind it. Settings,
  mods and saves work as in Tuned and are based on dombom645's code.
- **Setup on one page** that installs the free tools it needs.
- **Updates that tell you what is new** and how long they take, and that you can undo.
- **DLSS, DLAA and FSR 3 with one button.** The launcher or Setup gets the files from NVIDIA or AMD for you; before, you had to
  find and copy them yourself ([details](#dlss-and-fsr-optional)).
- **Works with RecompLauncher** from version 1.1.0, if you keep your recompiled games there ([details](#with-recomplauncher)).

**Small fixes**

- Controller dead zones and camera acceleration are kept: they were saved, but not read at the next start.
- The FPS counter counts only frames that are really shown.
- The autosave notice always appears inside the game. The USA PlayStation Store version sometimes opened it as a Windows
  message box and waited for you to press OK.

The numbers above were measured on top of Tuned's commit `e37695a`. How each number was measured, and what did not work, is in [docs/perf/TUNED_BASE.md](docs/perf/TUNED_BASE.md).

### How it runs

Measured while playing, missions included: 1080p with DLAA, no frame rate limit, on a Ryzen 7 5800X3D and an RTX 4060
(before the newest Tuned version was merged). We have played and tested for much longer since then.

| Settings | Average |
|---|---|
| Default | 167 fps |
| Everything at maximum | about 100-135 fps |

The slowest 1% was at 89 fps. The sewers were not part of this measurement. For slower processors see
[Fewer CPU cores](#fewer-cpu-cores-simulated).

### Planned

- SMAA anti-aliasing and an experimental ultrawide mode, both from our earlier version.
- Later: Linux and Android. This has not been started.

## What comes from Tuned

This part is dombom645's work and mostly their own description. The numbers come from their test PC.

- **Button icons for your controller** in high resolution: DualShock 3 and 4, DualSense, Xbox 360, One and Series, and Switch
  Pro. The game picks the set by itself, or you choose one under **Settings** > **Controls**. Button mods come first. They
  are not official icons: dombom645 drew them in the style of the game.
- **A better picture with DLSS, DLAA and FSR 3:** the upscaler now knows how cars, people and the train move, so they no longer
  turn into haze far away. Pedestrians are no longer transparent at a distance, and trash on the water at the
  coast no longer flashes black.
- **Triple buffering**, with double as an option (**Settings** > **Video** > **Buffering**).
- **The USA disc** (`BCUS98119`).
- **Much higher frame rates.** On the test PC (8-core CPU, mid-range RTX card, 1080p) the busy plaza at the
  start went from 38.5 fps in the original to about 155 fps. Other PCs will see other numbers.
  The heaviest parts of the game's code are rewritten by hand, unmoving scenery and its shadows are no
  longer sent to the graphics card from scratch every frame, and more work runs in parallel.
- **Less CPU work.** Unlimited, that mostly turns into a higher frame rate. With a frame rate limit it means a less
  busy CPU. [How it runs with fewer cores](#fewer-cpu-cores-simulated) is below.
- **Fewer stutters** while the city loads in, and shaders are prepared before the game starts.
- **Fixes:** missing map markers and mission icons, a crash when buying upgrades, "device lost" crashes, chirps and
  crackling in the sound, and Cole being thrown high into the air from the edge of a pillar or wall at high frame rates.
- **Picture mods** made for the PS3 game, such as Xbox buttons or other clothes for Cole, with a switch for each
  ([see below](#picture-mods-optional)).
- **Mods and saves in the launcher:** add mods and switch them before you play, back up saves and go back to an earlier one.
- **Options:** shadow quality and distance, distance blur, detail distances, frame rate limits up to 240, controller
  dead zones and camera acceleration, skip intro, FSR 1.0 (built in) and DLSS / DLAA (optional,
  [see below](#dlss-and-fsr-optional)). The original supports DLSS too; this version makes it work better in areas
  without power.
- **Graphics settings apply while you play.** The menu moves to the side, so you can see the change right away.

**The whole game has not been tested yet.** dombom645 has completed the first 9 missions and most of the side missions on
the first island, only on an Evil playthrough. Later missions and a Good playthrough may have unknown problems. If you
find one, please say which mission you were in.

Known problem: Tuned froze once in a long session, and the cause has not been found.

## Install

1. Download **Restrike-Setup.exe** from [Releases](../../releases/latest) and start it.
   Windows may warn about an unknown publisher, because the program is not signed.
2. Choose your game ([which copies work](#which-copies-work)). Setup recognizes the version by itself.
3. Press **Install**. Your PC then builds the game, which took about 9 minutes on a Ryzen 7 5800X3D and takes longer on slower
   ones. If something interrupts it, start Setup again and it continues where it stopped.

<p align="center"><img src="docs/images/setup.png" alt="Restrike Setup" width="820"></p>

Setup installs Python and Microsoft's C++ Build Tools for you if they are missing. An installation of Tuned or of the
original version stays separate: Setup refuses its folder. You can copy its saves under **Saves** in the launcher.
dombom645's own version is on [their Releases page](https://github.com/dombom645/inFAMOUSreborn-tuned/releases).

### With RecompLauncher

[RecompLauncher](https://recomplauncher.com) is a launcher for many recompiled games. For releases with a RecompLauncher zip,
you need neither Setup nor Python there. For version 1.2.1, use **Restrike-Setup.exe** above.

Restrike is not in RecompLauncher's list yet, so for now you add it by hand: download **Restrike-(version)-Windows-x64.zip** from
[Releases](../../releases/latest), unpack it into a folder that can stay there, turn on the developer tools in RecompLauncher
under **Settings** > **Developers**, press **Add a build** there and choose that folder. Then:

1. Open Restrike in RecompLauncher and choose your game ([which copies work](#which-copies-work)).
2. Tick Microsoft's Build Tools, which build the game. They are installed if you don't have them, and Windows may ask for
   permission then. Tick **NVIDIA DLSS** or **AMD FSR 3** too if you want them.
3. Press **Set Up**, then **Play**.

- **Settings** are on the game's page there, and in the game as always.
- **Updates** will come from RecompLauncher once Restrike is in its list. Until then, unpack the new zip over the old folder,
  delete `recompdata\restrike-build.txt` and set it up again. Your saves and settings stay. A copy in RecompLauncher never updates itself.
- **Saves, settings and logs** are in `recompdata` in the game's folder. RecompLauncher backs the saves up.
- **Your copy of the game is only read.** A folder is used where it is, so keep it there. A disc image is unpacked, and you
  can delete it afterwards.
- **A copy that is still locked** (`EBOOT.BIN` without `EBOOT.elf`) needs `rpcs3.exe` or your `EBOOT.elf`, chosen in the setup.
- **Windows only.** Nobody has tried the setup on Linux or a Steam Deck yet.

An installation made with Setup is separate and stays as it is.

### Which copies work

| Version | Title ID | What to choose in Setup |
|---|---|---|
| European disc | `BCES00220` | The disc image (`.iso`, encrypted ones with their `.dkey`) or the folder that contains `PS3_GAME` |
| USA disc | `BCUS98119` | Like the European disc |
| USA, PlayStation Store | `NPUA80480` | The folder that contains `PS3_GAME`, or the installed game's folder (`dev_hdd0\game\NPUA80480` in RPCS3) |

**The USA disc has never been tried with Restrike.** dombom645 added it to Tuned and played it there for a short time (disc
versions 1.00 and 2.00). We have no USA disc, so please report whether it works.

**The USA PlayStation Store version is newer.** It has been played from a new game through the intro, with its missions and
cutscenes, and in the bridge mission. Everything after that has not been tried with it yet.

Setup needs the game's program file unlocked (`EBOOT.elf`), or RPCS3 to unlock it. For the PlayStation Store version this was only tried
with a game that already had its `EBOOT.elf`. If Setup can't unlock yours, install the game and its license (`.rap`) in RPCS3,
use **Utilities > Decrypt PS3 Binaries** there on `USRDIR\EBOOT.BIN`, and start Setup again.

A game folder is used where it is and not copied, so keep it there. All other versions are refused,
because each has a different program file.

The European and the USA versions name their saves differently. **Saves** > **Copy from another install** converts them on the way. A European
save has been loaded in the USA version; the other direction has not been tried in the game.

## Updating

Open **Updates and repair** in the launcher. It shows what the newest release brings, how much it downloads and roughly how
long it takes. **Update now** downloads only the changed files and builds only what they affect. Until that has worked, the
game you have stays playable, and afterwards you can go back to it on the same page.

**Repair** checks the game's files and builds what is missing or damaged. `Update Restrike.cmd` in the install folder does
the same as **Update now** without the window.

## Requirements

- Your own copy of inFamous: the European disc, the USA disc or the USA PlayStation Store version ([which copies work](#which-copies-work)).
- Windows 10 or 11 (64-bit) and a GPU with Direct3D 12 support.
- A CPU with AVX2: Intel Core since 2013 or any AMD Ryzen. Many Pentium and Celeron models do not have it.
  On a CPU without AVX2 the installer builds a slower version by itself (it still needs SSE4.1). **That version is
  experimental.** It has only been run on the test PC, where it reached about 80% of the normal version's frame rate.
  Nobody has tried it on a real older CPU yet, so a report either way helps.
- Restrike has been tested on one PC (Ryzen 7 5800X3D, RTX 4060). dombom645 tested Tuned on theirs, and an earlier build
  also ran on a Ryzen 7 5700X with an RTX 3080 Ti. All of these CPUs have 8 cores and 16 threads.
- Two free tools that build the game. **Setup installs them for you if they are missing.** If you would rather do it yourself:
  - [Python 3.10+](https://www.python.org/downloads/) with "Add python.exe to PATH" ticked. The RecompLauncher version brings
    its own.
  - [Visual Studio 2022 Build Tools](https://visualstudio.microsoft.com/downloads/) with the **Desktop development with C++**
    workload and the **C++ Clang Compiler for Windows** component.
- [RPCS3](https://rpcs3.net), only if your `PS3_GAME\USRDIR` has `EBOOT.BIN`
  but no decrypted `EBOOT.elf`. Setup uses it to decrypt the executable.
- About 12 GB of free disk space and 16 GB of RAM.

## Fewer CPU cores (simulated)

These are dombom645's measurements of Tuned. There was no older PC to test on. Instead, cores of the test PC's
CPU were switched off for the game, and everything else stayed the same:

| Cores / threads left | Average | Slowest 1% |
|---|---|---|
| 8 / 16 (all) | 156 fps | 109 fps |
| 6 / 12 | 140 fps | 96 fps |
| 4 / 8 | 109 fps | 74 fps |
| 4 / 4 | 77 fps | 45 fps |

Please read these as a rough guide, not as a promise:

- The cores that were left are still those of a fast, recent CPU with an unusually large 96 MB cache. **A real older
  CPU has slower cores and much less cache, so it will be slower than this.** How much slower has not been measured.
- It is one place: the plaza at the start, 1080p, no frame rate limit. Other places can be heavier, and big explosions
  are.
- Each row is one run of about half a minute (two for the first row), with nothing else running on the PC. The same
  test can differ by a few percent from run to run.

With 4 cores and 4 threads the frame rate was uneven, so a frame rate limit may feel better there. With all cores and
a 60 fps limit the game kept about 4 of the 16 threads busy.

## Building the programs

You need [Rust](https://rustup.rs) for this.

```bat
cd installer
cargo build --release
target\release\infamous-installer package --root .. --out ..\dist\Restrike-Setup.exe
```

`dist\Restrike-Setup.exe` is then the same Setup a release has. `python installer\tools\make_portable.py --installer
installer\target\release\infamous-installer.exe --out dist` makes the zip for RecompLauncher. Without a window,
`target\release\infamous-installer --root .. --game "D:\Dumps\inFamous"` builds the game inside this folder.
See [installer/README.md](installer/README.md) for every step and the maintainer commands.

## Playing

Start **Restrike** from the desktop or the Start menu and press **Play**. **Settings** open into Video, Graphics, Controls
and Game, saved to `settings.ini`; the same settings are in the game's pause menu under **Settings**.
**Saves** shows how far each save is, makes backups, restores them and copies saves from another install of this port.
Saves that are replaced are backed up first. Backups are in `infamous-recomp\gamedata\save-backups`.
`Restrike.exe --play` or `Play Restrike.cmd` starts the game straight away. The first start prepares the shaders,
so it takes a little longer. Controllers work as on the console, and keyboard and mouse are supported.

**Mouse look** defaults to **Native** on Windows. The camera reads mouse movement directly, without the
right stick's response curve, turn acceleration or speed cap. Adjust **Mouse Speed** and **Invert Mouse Y** under
**Settings** > **Controls** in the launcher or with **F12** in the game. Choose **Mouse Look** > **Stick** to restore the
previous controls. The same setting in `settings.ini` is `PAD_MOUSE_NATIVE=1` for Native or `0` for Stick.

Hold the right mouse button to aim and click the left button to shoot. Hold **Alt** to release the pointer.
On the map (**Tab**), move the mouse to pan and use the wheel to zoom.

**F10** opens the in-game trainer: God Mode, Infinite Energy, Refill Health,
Max Health x2/x5/x10, Add XP, Karma +/-, Kill Enemies / Civilians, Super Speed
and Player Model (play as Zeke, Trish, Kessler, Alden or John). Set `TRAINER=0`
to turn it off.

**F12** opens the settings while you play, without the pause menu. **F1** shows the frame rate, a second press shows
details (a graph of the frame times, the slowest 1% and 0.1%, graphics card and CPU use) and a third press hides it.
**F11** switches full screen. **F3** to **F9** are test keys that are still active:
F4, F5, F6 and F8 change how the city is drawn, and F3, F7 and F9 write test recordings into the game folder. If part
of the city disappears after pressing **F4**, press it twice more.

## Picture mods (optional)

Mods for the PS3 game that replace pictures work here: other button prompts, a recoloured HUD, new clothes for Cole. You
can recognise them by a `texture_patches` folder inside. They belong to their authors and are not included.

1. Open **Mods** in the launcher, press **Add a mod** and choose the file you downloaded, or drop it onto the window.
2. Switch it on or off there and press **Play**.

You can also unpack a mod yourself, into a folder of its own in `mods` in your Restrike folder (**Open mods
folder** creates it), and press **Refresh**:

```
Restrike\
  mods\
    Some Mod\
      mod.json
      texture_patches\
  infamous-recomp\
  ps3recomp\
  ...
```

In the game, every mod also has a row in the **Mods** tab of the settings (F12 or pause menu > Settings), where you can
switch it on and off while playing. If two mods replace the same picture, the upper one is shown. No game file is changed.

The mods were made for the digital version of the game, which stores its pictures in a different order. The game therefore
compares each picture of a mod with its own ones to find out which one it replaces. That works well for recoloured and
partly redrawn pictures; one that looks nothing like the original can be missed or land in the wrong place. The game's Mods tab
shows how many were found. If one is wrong, a text file `mods\places.txt` can correct it, one line per picture: the pack,
the place in the mod's file name and the right place in this version, for example `core.xpp 04ebb080 04f261a0`.
`shadercache\picmods.txt` in `infamous-recomp` lists what was found.

Good to know:

- With other button prompts, the lines on the game's Controls page keep their places from the PlayStation 3 controller, so a
  few of them point at the wrong part.
- Mods that replace whole `.xpp` files (new models, for example) do not work.

## DLSS and FSR (optional)

The game can use NVIDIA DLSS / DLAA or AMD FSR 3 for a better picture, and AMD FSR frame generation. FSR 1.0 is built in.
The others belong to NVIDIA and AMD, so they are not part of the download. The launcher gets them for you:

1. Open **Settings** > **Video** and press **Add** next to **NVIDIA DLSS** or **AMD FSR 3**.
2. Accept the license. The launcher downloads only the files the game needs (60 or 84 MB) straight from NVIDIA's or AMD's own
   GitHub page, checks them, and rebuilds the part of the game that uses them. That takes a few minutes.
3. Choose what you want under **Upscaling**, there or in the game's own menu (pause, **Settings**, **Video**). Upscaling
   changes right away. **Frame Generation** applies after a restart, and while it is on, so do resolution and upscaling.

You can also tick them in Setup, so they are there from the start (in RecompLauncher, only there). **Remove** in the same place takes them out again. Updates
keep them.

- **DLSS and DLAA** need an NVIDIA RTX graphics card. The launcher offers them only if it finds one.
- **FSR 3** works on any modern graphics card (NVIDIA, AMD or Intel). A Radeon RX 9000 card gets FSR 4 automatically.

If you already put a `dlss-sdk` or `fsr-sdk` folder next to `infamous-recomp` by hand, that keeps working, and the launcher
leaves that folder alone.

## How it works

| Path | Contents |
|---|---|
| `ps3recomp` | The recompiler toolkit and runtime: PPU and SPU lifters, HLE system libraries, RSX on Direct3D 12, audio and input |
| `infamous-recomp` | The inFamous-specific parts: program entry, game stubs and fixes, asset tools |
| `installer` | Launcher, Setup, updater and installer: reads the disc, regenerates the code from your game, applies `installer/base-patches`, runs this version's passes, builds |
| `installer/infamous.toml` | Everything about the game and the port: pipeline steps, generated files, build and launch settings |
| `installer/base-patches` | The original port's patches for the lifted code, and the hashes of its files |
| `installer/generated.lock` | Hashes of the finished generated files |
| `infamous-recomp/spu/*/native.h`, `infamous-recomp/main_*.h` | Hand-written replacements for the heaviest parts of the game code |

## Credits

- [dombom645](https://github.com/dombom645/inFAMOUSreborn-tuned), who made inFAMOUSreborn Tuned, the version Restrike
  is built on (its launcher's settings, mods and saves are used here too), and allowed us to use it.
- [whompay and the contributors of inFAMOUSreborn](https://github.com/whompay/inFAMOUSreborn), who made the port both versions are based on.
- [ps3recomp](https://github.com/sp00nznet/ps3recomp) by sp00nznet and
  contributors (see [ps3recomp/CONTRIBUTORS.md](ps3recomp/CONTRIBUTORS.md)).
- [RPCS3](https://rpcs3.net), used to decrypt the game executable.
- Sucker Punch Productions, for the game.
- [Lorenzo Aiello](https://github.com/aiellolorenzo23) and [ibrahimpuri](https://github.com/ibrahimpuri), who supported the original project.
- The controller icons use the font [Libre Franklin](https://github.com/googlefonts/Libre-Franklin) (SIL Open Font License,
  [text](infamous-recomp/tools/fonts/OFL.txt)).
- [SamiEnazi](https://github.com/SamiEnazi/infamous2-port) (MIT), for the frame trace in `ps3_ftrace.h` and the idea behind `main_far.h`, and AMD for FSR 1.0 (MIT). Their notices are in the files.
