<img src="docs/icons/wave-app.svg" width="88" alt="">

# Shiomi

Shiomi makes your games bigger and sharper while you play. Start your game as always and press a key: it fills your screen, and lines
and letters stay clear. Press the key again, and everything is as before.

For **Windows** and **Linux**. Made for visual novels and other games with drawn pictures.

![The same scene of a game two times. On the left it is stretched as usual, the face and the letters are blurred. On the right it was made bigger by Shiomi, and they are clear.](docs/compare.webp)

*Two parts of a scene in ATRI -My Dear Moments- (© Aniplex Inc.). Left: stretched as usual. Right: with Shiomi.*

> [!NOTE]
> Shiomi has only been tested on one system so far.

## Download

**On Linux, take the package for your system.** Shiomi then updates together with your system. [The website](https://shiomi.delfost.workers.dev/#download) shows the steps for each one.

| Your system | |
|---|---|
| Windows | [Shiomi-Setup.exe](https://github.com/delfostdev/shiomi/releases/latest/download/Shiomi-Setup.exe), open it, and Shiomi is installed. Later you find it in the start menu. It updates by itself |
| Ubuntu, Debian, Linux Mint | [Shiomi-Debian-Ubuntu.deb](https://github.com/delfostdev/shiomi/releases/latest/download/Shiomi-Debian-Ubuntu.deb), open it with a double click |
| Fedora | [Shiomi-Fedora-openSUSE.rpm](https://github.com/delfostdev/shiomi/releases/latest/download/Shiomi-Fedora-openSUSE.rpm), open it with a double click |
| openSUSE | two lines in a terminal, see below |
| Arch, CachyOS, Manjaro | two lines in a terminal, see below |
| Another Linux | [AppImage](https://github.com/delfostdev/shiomi/releases/latest/download/Shiomi.AppImage), [Flatpak](https://github.com/delfostdev/shiomi/releases/latest/download/Shiomi.flatpak) or [a folder to unpack](https://github.com/delfostdev/shiomi/releases/latest/download/Shiomi-Linux.tar.gz). They do not update by themselves |

Afterwards Shiomi stands in the menu of your desktop.

<details>
<summary>Install it in a terminal</summary>

```
# Arch, CachyOS, Manjaro
curl -fsS https://shiomi.delfost.workers.dev/linux/arch.sh | sudo sh && \
sudo pacman -Syu shiomi

# Ubuntu, Debian, Linux Mint
curl -LO https://shiomi.delfost.workers.dev/download/Shiomi-Debian-Ubuntu.deb && \
sudo apt install ./Shiomi-Debian-Ubuntu.deb

# Fedora
sudo rpm --import https://shiomi.delfost.workers.dev/linux/shiomi.asc && \
sudo dnf install https://shiomi.delfost.workers.dev/download/Shiomi-Fedora-openSUSE.rpm

# openSUSE
sudo rpm --import https://shiomi.delfost.workers.dev/linux/shiomi.asc && \
sudo zypper install https://shiomi.delfost.workers.dev/download/Shiomi-Fedora-openSUSE.rpm
```

</details>

Shiomi has to see the windows of your games and start games, so the Flatpak is not closed off from your system. It has the same rights
as a normal package.

## What it does

- **Full screen or a window.** In a window you can pull the game to any size, and its shape stays right.
- **You play as before.** Mouse, keyboard, menus, small windows like "Quit?" and Japanese typing all work.
- **Nine filters.** Look at them side by side on your own game, and choose with your eyes.
- **Every game its own way.** Shiomi remembers for each game what you chose.
- **It leaves your games alone.** It writes nothing into them.
- **It is quiet.** No account, no ads. It only uses the internet on Windows, to look for a new version of itself, and you can switch that off.

![The page of one game in Shiomi: its picture, the button to start it, the list of filters with their times, and a small picture to compare.](docs/app.webp)

*Every game has its own page in Shiomi.*

## How to use it

1. Start Shiomi. It waits beside the clock.
2. Start your game as always, in a window.
3. Press the key. The same key makes the game normal again.

| | Windows | Linux | Linux with KDE |
|---|---|---|---|
| bigger, and normal again | `Win`+`Shift`+`U` | `Super`+`Shift`+`U` | `Super`+`U` |
| full screen or window | `Win`+`Shift`+`F` | `Super`+`Shift`+`F` | `Super`+`F` |
| the bar with the most important choices | `Win`+`Shift`+`B` | `Super`+`Shift`+`B` | `Super`+`Shift`+`B` |
| save a picture of the game | `Win`+`Shift`+`I` | `Super`+`Shift`+`I` | `Super`+`Shift`+`P` |

You can change the keys in the settings.

## The filters

"Automatic" is right for most games. You can also choose one yourself:

| Filter | Good for |
|---|---|
| **CuNNy 4x24** | drawings and letters. The usual choice |
| CuNNy 8x32 | the sharpest picture, on a strong graphics card |
| CuNNy 4x16, CuNNy fast | weaker computers |
| ArtCNN C4F16, ArtCNN C4F32 | another look for drawings |
| FSR 1 | 3D games |
| Lanczos | very weak computers |
| Hard dots | pixel art |

Or put a filter of your own together from single steps, for example "thinner lines" or "less noise".

## Shiomi and ShioCore

**Shiomi** is the app that you see: the settings, the keys, a page for each game, and the bar over the game.

**[ShioCore](https://github.com/delfostdev/shiocore)** is the engine inside. It takes the picture of the game, makes it bigger, shows it above the game
and leads the mouse. Other apps can use it without Shiomi, so it has [a place of its own](https://github.com/delfostdev/shiocore).

## Known limits

- There is no HDR.
- One game can't be spread over several screens.
- A game that takes the whole screen for itself can't be made bigger. Choose "window" in the settings of the game.
- Some 3D games need the option "Mouse: 3D" on their page in Shiomi.
- Windows may say "Windows protected your PC", because it does not know Shiomi yet. Choose "More info", then "Run anyway".
- On Windows, a game that runs as administrator needs Shiomi as administrator too.
- On some Linux desktops, such as Cinnamon, Sway and Hyprland, the big picture goes away while another program is in front. It comes back with the game.

## Working on

- More filters to choose from
- A version for the Mac

## Build it

You need a computer with Linux to build it, also for the Windows version. Rust 1.101, clang and lld have to be installed.

**The Linux version.** The two programs `shiomi` and `shiocore-screen` come to `target/release`. They have to stay in the same folder.

```
cargo build --release -p shiomi -p shiocore-screen
```

All the files for Linux come to `target/download`: the packages, the AppImage, the Flatpak and the folder. This needs podman, curl and
python3 too:

```
packaging/linux/build.sh
```

Or only a package for the Arch system that you sit at. This builds and installs it:

```
cd packaging/arch && makepkg -si
```

**The Windows version** also needs LLVM's tools, python3 and curl. `Shiomi-Setup.exe` comes to `target/download`.

```
rustup target add x86_64-pc-windows-gnu
packaging/windows/build.sh
```

`packaging/check.sh` looks at everything before a change is done: form, warnings, tests and texts.

| Folder | What |
|---|---|
| `crates/shiomi` | the app |
| `crates/look` | its colours, buttons, icons and texts |
| `crates/shiocore` | the small library that an app uses to start and lead an engine |
| `crates/engine` | what the engines of both systems share |
| `crates/screen`, `crates/windows` | the engine for Linux and the one for Windows |
| `crates/filters` | the filters, with the trained models |
| `crates/setup` | the download for Windows, which installs itself |
| `vendor/smithay` | a library for Wayland with a few repairs of ours |
| `packaging` | the files that players get, for Linux and for Windows |
| `docs` | how to use ShioCore, the licences, and our work notes |

## Licence and thanks

Shiomi and ShioCore are free software under the [GPL, version 3](LICENSE) (GPL-3.0-only).

The idea comes from [Magpie](https://github.com/Blinue/Magpie). The code is our own, all of it in Rust.

Work of others is inside, with thanks: the models of [CuNNy](https://github.com/funnyplanter/CuNNy) (GPL-3.0-or-later) and
[ArtCNN](https://github.com/Artoriuz/ArtCNN) (MIT), [FSR 1](https://github.com/GPUOpen-Effects/FidelityFX-FSR) by AMD (MIT),
[Smithay](https://github.com/Smithay/smithay) (MIT), the window toolkit GPUI (Apache-2.0) and the letters Sora (OFL-1.1). The whole list
stands in [docs/LICENCES.md](docs/LICENCES.md).
