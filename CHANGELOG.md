# Changelog

The section of a version becomes the text of its GitHub release, which the launcher shows under Updates.

## 1.2.1

**Native mouse look for Windows x64**

- Mouse movement now goes directly to the camera. Adjust **Mouse Speed** and **Invert Mouse Y** under **Settings** > **Controls** or press **F12** in game.
- Choose **Mouse Look** > **Stick** to use the previous controls.
- This build gets updates from **daichiro07-png/Restrike**. Choose a separate folder if you already have another fork installed. Use **Saves** > **Copy from another install** to bring over your progress.

The new camera controls have been checked with automated tests. In-game testing on Windows is still needed.

## 1.2.0

Brings in a newer version of inFAMOUSreborn Tuned by dombom645, and our own fixes.

**New, from dombom645**

- **Button icons for your controller:** DualShock 3 and 4, DualSense, Xbox 360, One and Series, and Switch Pro. The game picks
  them by itself, or you choose under Settings > Controls.
- **A clearer picture with DLSS, DLAA and FSR 3:** cars, people and the train no longer turn into haze far away. Pedestrians are
  no longer transparent at a distance, and trash on the water no longer flashes black.
- **Triple buffering,** with double as an option under Settings > Video.
- **The USA disc** (BCUS98119) can be installed. It has never been tried with Restrike, so please report whether it works.
- **Fixes** for the frame rate limit, the camera after aiming, and flickering shadows of whole buildings at long distances.

**Fixed in Restrike**

- **The picture no longer freezes at a high detail distance.** In very busy views, like the one after the bridge riot at 3x,
  the game ran out of room for its drawing commands and showed no new picture for seconds. It has twice the room now.
- **No more green or wrong textures** on some starts, which stayed until you closed the game.
- **The autosave notice always appears inside the game.** The USA PlayStation Store version sometimes opened it as a Windows
  message box, which held the game up until you pressed OK.

**Launcher and Setup**

- **A new background** for when the picture from your own copy of the game is not there: a storm over a city, in the colour you
  chose.

## 1.1.0

- **Works with RecompLauncher:** install, set up, update and play Restrike from [RecompLauncher](https://recomplauncher.com).
  Every release now has a zip for it. It brings its own Python, shows all settings on the game's page and keeps saves,
  settings and logs in one folder.
- **Setup no longer writes into your game folder.** If you had installed from a folder and then chose a disc image, the
  image was unpacked into that folder.
- **Repair brings back damaged or missing game code.** It stopped with an error before.
- **Setup recovers from a power cut.** If the PC went off while the game was being built, Setup could refuse to go on.

Nothing changes in the game itself.

## 1.0.0

The first release. Built on inFAMOUSreborn Tuned by dombom645, which is based on inFAMOUSreborn by whompay.

- **New launcher:** play, settings, mods, saves, updates and repair in one window, with mouse, keyboard or controller.
- **New Setup:** one page and one button. It installs the free tools it needs by itself.
- **Updates in the launcher:** see what is new and how long it takes before you start. You can go back to the previous version.
- **USA PlayStation Store version:** `NPUA80480` works besides the European disc. It is new and less tested.
- **Lower input delay** (off by default), fewer freezes when something new appears, and a smoother forward roll.
- **High detail distances** no longer make objects blink.
- **DLSS, DLAA and FSR 3 with one button:** press Add under Settings > Video, or tick them in Setup.
- Everything from Tuned: much higher frame rates, picture mods, save backups, more graphics options, FSR 1.0.
