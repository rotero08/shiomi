# The app Shiomi

Shiomi makes any game bigger and sharper, like Magpie on Windows. It waits in the panel. The player starts a game as always and
presses **Super+U** in it (on other desktops than KDE **Super+Shift+U**). The same key makes the game normal again. All the work is done by ShioCore (`INTERFACE.md`), Shiomi only
has the settings, the keys and the bar over the game. Shiorin does not need it.

State of 29 December 2026 (for Linux; the version for Windows stands in `WINDOWS.md`). Written in Rust, with the same window toolkit (GPUI 0.3) and the same look as Shiorin.

## Build, try, install

```
cargo build --release -p shiomi -p shiocore-screen      # two programs in target/release, they must lie in the same folder
target/release/shiomi                                   # opens the window
```

| Word | What it does |
|---|---|
| `shiomi` | opens the window. If Shiomi runs already, its window comes to the front |
| `shiomi --hidden` | only waits in the panel. The desktop does this when "Start with the computer" is on |
| `shiomi --big`, `--full`, `--bar`, `--picture` | do the same as the four keys, for desktops where Shiomi can't have keys of its own |
| `shiomi --steam %command%` | the line for a game's "Launch Options" in Steam, see "Games from Steam" |

**As a package for the Arch system that you sit at**, so that it gets its icon, its entry in the menu, and can be removed again:

```
cd packaging/arch && makepkg -si        # builds and installs
sudo pacman -R shiomi                   # removes it, settings stay in ~/.config/shiomi
```

**For every Linux**: packages, an AppImage, a Flatpak and a folder. All of them bring the same two programs. They are built inside an old system (Debian 11), so they also run on every newer one:

```
packaging/linux/build.sh                # everything comes to target/download, needs podman and curl
```

| File | For | Where it goes |
|---|---|---|
| `Shiomi-Debian-Ubuntu.deb` | Debian 11 and newer, Ubuntu 22.04 and newer, Linux Mint | `/usr/lib/shiomi`, with two links in `/usr/bin` |
| `Shiomi-Fedora-openSUSE.rpm` | Fedora, openSUSE | the same |
| `Shiomi-Arch.pkg.tar.zst` | Arch, CachyOS, Manjaro | the same |
| `Shiomi.AppImage` | every Linux, one file, nothing is installed | where the person puts it |
| `Shiomi.flatpak` | every Linux with Flatpak | among the Flatpaks |
| `Shiomi-…-Linux.tar.gz` | every Linux, a folder to unpack | where the person puts it |

`packaging/linux/packages/make.py` makes the first five. The number of a package ends with the date of the build, so that a newer build of the same version counts as newer.

**Updates.** The packages for Debian and Fedora bring the address of the update source on Shiomi's website and the key that it is signed with (`packages/shiomi.asc`), so the system finds newer versions together with all
other updates. When the package is removed, both are gone too. On Arch a package must not change the settings of pacman, so there a small script of the website adds the source. The address `https://shiomi.delfost.workers.dev/linux`
stands in installed packages: it has to stay, even if the website moves one day. The AppImage, the Flatpak and the folder do not update by themselves. Windows: see "New versions on Windows" below.

**The menu.** The packages and the Flatpak bring their own entry. Who starts Shiomi from the folder or from the AppImage finds it in the menu from then on, because the
app writes the entry and its two icons itself (`linux/desktop.rs`, `follow_folder`). When the file is deleted, the desktop leaves the entry out by itself (`TryExec`). If a
program that looks after AppImages has made an entry too, ours is hidden and only gives the windows their icon. Steam brings its own entry, and then the app writes none.

**Where Shiomi can be started again** (`linux/places.rs`, `program`): the menu, "Start with the computer" and the line for Steam need a place that lasts. What runs from an AppImage lies in
a folder that is gone afterwards, so its file is named instead. The folder of a Flatpak changes with each version, so the way over `current/active` is named.

**The Flatpak is not closed off.** Shiomi has to see the windows of the games, the programs that made them, and starts games. None of that is possible inside of Flatpak's box. So the small
script in it (`packages/flatpak.sh`) starts the program outside, with `flatpak-spawn --host`. That needs the right `org.freedesktop.Flatpak`, and Flathub hardly ever allows it. **A Snap** has the same
problem: it would have to be a "classic" one, which only Canonical can allow in its shop, and without the shop it can only be installed in a terminal.

The package that `packaging/arch` builds from the source brings `shiomi` and `shiocore-screen` to `/usr/bin`, the menu entry, two icons, and all licence texts (`packaging/licences.py`
collects them). It needs `xorg-xwayland`, a driver with Vulkan (for Shiomi's own window) and with OpenGL ES 3.1 (for the filters),
and `busctl`.

**Giving the package to others:** the programs in it have no name of yours. But `makepkg` itself writes the folders where it was
built into every package (`.BUILDINFO`), and with them the name of your account. So copy the project to a place like
`/var/tmp/shiomi` and build it there, with `BUILDDIR=/var/tmp/shiomi-build`.

`packaging/check.sh` looks at everything before a change is done: form, warnings, tests, and a Spanish text for each sentence.

## Two ways to play

| | The game already runs | Shiomi starts the game |
|---|---|---|
| How | the key, or "Big in 3 seconds" | "Start the game" on the page of the game |
| Where the game runs | on the desktop, Shiomi's picture lies above it | on the desktop, or on a small screen of its own (option "Where it runs when Shiomi starts it") |
| If ShioCore crashes | nothing happens to the game | on its own screen: the game ends too |

**A new game opens as a window** (since 30 December 2026). The bar of that window has a button for the whole screen, and a key does the same. Whoever wants the whole screen from the start says so under "New games". Files from before that day had the
whole screen there without anybody choosing it, so it is changed once (`kept.rs`, `version`). The games that are in the list already stay as they are.

**A game that is started here opens big at once**, as a window or in full screen, whatever is chosen beside the button "Start the game" (since 30 December 2026). The option "When it starts outside of Shiomi" is only
for games that are started as always (`engines.rs`, `full_at_start`). A little window in front of the game, smaller than 320x240, does not count.

**Games from Lutris** (`linux/launch.rs`, `library_of`, `ask`). Lutris gives a game more than what stands in its command. 装甲悪鬼村正 shows its window for some seconds and ends when it is started with only that command, with the same Proton in the same folder; which of the missing
settings it needs is not known. So Shiomi asks Lutris to start it: it asks once for Lutris' list of games and keeps `lutris lutris:rungameid/N`. Commands that an older Shiomi remembered are repaired at the first start. A command that the person wrote stays. When Lutris is
open already, a game that shall run on a small screen of its own may come up on the desktop instead, because the open Lutris starts it.

**The icon of a game** in the list is the one inside its program (`icon.rs`), otherwise the one that its window has, otherwise a piece of its picture, otherwise its first letter. It is kept beside the pictures.

**The option "Mouse"** (group "Mouse pointer" on the page of a game) only counts when the game runs on the desktop. Shiomi can't ask
a game whether it needs a pointer or turns its view, so it goes by signs. That is "Automatic", and it is right for nearly every
game. "Normal" is for a game that draws its own pointer and holds it in its window: with "Automatic" that pointer is too fast. "3D"
is for a game that does not turn its view otherwise. A wrong choice breaks nothing.

**"None"** in the list of filters only makes the picture bigger, as every program does it. **FSR 1** always uses both of AMD's parts, as Magpie's "FSR" entries together: it makes the picture bigger and then sharper, with the strength 0.87. The slider "Sharpness" goes on from there. FSR 2 to 4 need
to know from the game how everything in it moves, so nobody can use them from outside.

**The list of filters** begins with "Automatic", and new games start with it. It is CuNNy 4x24, or a lighter one where nobody could see the difference: when the picture gets at most
1.1 times bigger it is 4x16, and when nothing gets bigger it is the game's own picture. A filter that the player chooses by hand stays as it is. The numbers over the game say which model works, for example "Automatic, CuNNy 4x16".

The small screen of its own is the way Shiorin uses. Nobody needs it for the mouse any more, because every program gets its clicks on the
desktop too. It is still the quickest way (0.6 to 1.5 ms of delay), and it can give a game a screen that is as small as its picture.

## Games from Steam

Steam starts its games itself, so Shiomi can't simply give them a small screen. With one line in the game's "Launch Options" Steam asks
Shiomi first. When the player chooses a small screen for a game from Steam, the page shows that line, a button that copies it, and one
that opens these options in Steam. What happens then (`steam.rs`):

1. Steam runs `shiomi --steam` with its own command for the game behind it.
2. That asks the running Shiomi where the game shall run. If Shiomi does not run yet, it starts hidden in the panel.
3. It becomes the game, on the small screen or on the desktop. So Steam sees the game itself, its time and its end.

Whatever goes wrong, the game starts on the desktop as always. The longest wait is when Shiomi hangs: about 18 seconds. The game is on its
small screen 2.5 to 5 seconds after Steam starts it.

**Tested** with Steam's own container, Proton 11.0 and a program of our own, also with a native game and with Steam's old programs in `PATH`.
**Not tested:** Steam itself, because it would have started on somebody's real account. **Steam as a Flatpak** can't find Shiomi from inside its
walls, so the line does not work there. Then the game stays on the desktop, where everything works too.

## Several graphics cards

"Graphics card" is one more option, only there when the computer has more than one. "Automatic" is the one that the desktop uses. The page
of the filters measures every card once, and again after an update of Shiomi or when a card was put in or taken out. **It was never tried
with two real cards.** What was tried: `INTERFACE.md`, "For the settings page".

## Where it keeps things

| Folder | What |
|---|---|
| `~/.config/shiomi/shiomi.json` | settings, games with their options, own filters. Plain JSON |
| `~/.local/share/shiomi` | one or two pictures and the icon of each game for the lists, the measured times of the filters, `shiomi.log` (no names of games in it) |
| `~/Pictures/Shiomi` (or its name in the person's language) | pictures that the person takes |
| `/run/user/…/shiomi` | sockets, and one folder for each running engine. Gone when the computer is switched off |

It never writes into the folder of a game. On Linux it uses no internet at all, on Windows only for its own new versions.

**New versions on Windows** (`windows/update.rs`, `web.rs`, `sums.rs`). Once a day, while no game runs through it, Shiomi reads one small file from its website (`https://shiomi.delfost.workers.dev/windows/latest`). It sends nothing but its name. The file is signed, and lists all files of the newest
version with their sums. Only the files that are different here are fetched, packed, into `%LOCALAPPDATA%\Shiomi\update`. At the next start they change places with the old ones, which get the ending `.old`, and the new version is started. When it says within a minute that it
runs, the old files go away. When it does not, the old ones come back and this version is not tried again. The switch "Update by itself" in the settings turns all of it off. A Shiomi inside Steam's folder has no such switch, because Steam updates it. A program that somebody
built without `SHIOMI_BUILD` has none either. `packaging/windows/update.py` makes the files for the website; it needs the secret half of the key.

## How it is made

- **Two systems, one app.** Everything that differs lies in `src/linux` and `src/windows`, with the same names in both (`desktop`, `keys`, `launch`, `over`, `places`, `tray`, `ends`, `about`). `main.rs` chooses the folder and calls it
  `system`. All pages are the same. On Windows the keys are Win+Shift with U, F, B and I, and games always run on the desktop, because there is no small screen of its own.
- **`engines.rs`** is the heart: one ShioCore for each game that is big. It knows which game a window belongs to (`kept.rs`, `Fits`:
  the same program file, or a moved one, or the same class), sends the wish, and keeps what the engine says.
- **An engine lives longer than Shiomi.** If Shiomi crashes or is restarted, it finds the folders in `/run/user/…/shiomi` and joins
  the engines again. Nobody comes back in ten seconds: the engine takes its picture away, and the game goes on alone.
- **When the desktop ends Shiomi**, for example because the person logs out, it saves the last change and takes all pictures away,
  as with "End Shiomi" (`main.rs`, `end_when_asked`). A game on a small screen of its own goes on.
- **`keys.rs`** has the four keys. KDE has a service for them (`linux/keys_kde.rs`, `kglobalaccel`). On all other desktops the X server gives
  them to us (`linux/keys_x.rs`). Under a Wayland desktop it only hears the keyboard while one of its own windows is in front, and a game that
  Shiomi can make big is such a window. A key that belongs to somebody else is not taken, and the settings page says so. Our usual keys never
  have Ctrl in them, because many visual novels skip their text as long as it is held. A game on a small screen of its own is in a window of
  Wayland. There that window hears the keys for the bar and for pictures and tells us (`engines.rs`, `keys_inside`).
- **Where our own windows come from** (`linux/way.rs`): on a Wayland desktop with layers (the protocol wlr-layer-shell) they are windows of
  Wayland, and the bar is a layer. GNOME has no layers, and older desktops have no Wayland. There they are windows of the X server, and the bar
  is one that no desktop looks after. Only its drawn parts are there (`linux/over.rs`, `linux/x.rs`).
- **`bar.rs`** is the bar over the game. It is a window of its own, so it can never disturb the game's picture.
- **`compare.rs`, `filters_page.rs`, `make_page.rs`** show real pictures of the person's own games. ShioCore enlarges them with
  exactly the same code as in the game. How big a window will be is known only to the engine, because the desktop's panels take room
  away. So the pages say the size of the last time (`compare.rs`, `window_size`), and before the first time a size without panels.
- **`kept.rs`** checks everything that is read from a file. A file from somebody else can't break anything.
- **`steam.rs`** is the short way for a game that Steam starts, see above. **`measure.rs`** keeps how fast each filter is on each card.
- **`crates/look`** has the colours, buttons, lists, text fields and icons, taken from Shiorin, and all texts in Spanish
  (`words/es.tsv`). `python3 crates/look/words/sentences.py` says which sentence has no translation yet.

## What it costs

Measured on 27 December 2026 with the release build on the hidden screen, RTX 4070 Laptop (`light/light.py app over`). Memory: what only the program
itself uses, without shared libraries. Processor: of one core, while nobody touches anything.

| | Memory | Processor |
|---|---|---|
| Shiomi in the panel, its window was never open | 19 to 20 MB | 0.003 to 0.007 % |
| its window is open, on its first page | 92 MB | 0.009 to 0.019 % |
| its window was closed again | 92 MB | 0.008 to 0.02 % |
| ShioCore over a game in full screen: the picture stands still / a film | 42 / 53 MB | 0.0 % / 5 to 7 % |
| ShioCore over a game: as a window / switched off (26 December) | 36 / 26 MB | 0.0 % while the picture stands still |

About 70 MB stay after the window was open. They belong to the graphics driver, and it keeps them until Shiomi ends.

## What does not work

- **Programs with a window of Wayland itself**, not of the X server, are not seen at all. Games in Proton are always on the X
  server.
- **A game that is in its own full screen can't become a window** from outside. It gets sharper there: ShioCore finds out how the game
  stretches its picture and puts the filter in place of that. A game that draws every dot itself has nothing to gain, and stays as it is.
  The ways of stretching that real games and 14 test programs use are known (`FINDINGS.md`, part 20). A game with another way stays as it is
  too.
- **On a small screen "Of the best size"** needs a few minutes of play until it knows the size, so it is right from the second start on.
- **On Sway, Hyprland, labwc, Wayfire, niri, COSMIC, Cinnamon and a Plasma older than 6.5 the big picture goes away while another program is in front**,
  also as a window. It comes back with the game. They do not let us put our picture between the windows of the desktop. KDE, GNOME, Xfce,
  MATE and Openbox do.
- **On other desktops than KDE**, see the next part.
- **Some 3D games do not turn their view by themselves** while the picture lies above them (tested with programs of our own. The one real 3D
  game that was tried, Luanti, turns exactly): those that read the raw mouse without holding the pointer. They need the option "Mouse: 3D".
  And one kind only turns its view in full screen with a usual size (1280×720, 1600×900 …), not in a window: a game that shows its pointer,
  holds it in its window all the time, and turns its view while a button is held.
- **3D games for Windows, in our window or with a menu bar in the picture:** if the mouse button is let go while the mouse is still flying, that can land some
  dots beside. Pressing it is exact, and so is letting go when the mouse rests. On a small screen of its own, in full screen with a usual size, and in visual
  novels it never happens.
- **A touch screen or a pen** on the picture was never tried.
- Shiomi itself speaks English and Spanish only.

## Tests

`cargo test -p shiomi -p shiomi-look` needs no game and no internet. The rest runs on a hidden screen, with test tools in `~/vn-test/upscaler`. They are not in this repository:

| Command | What it tests |
|---|---|
| `KEYS=" " screen/up.sh` | the hidden screen, this time with keys that work everywhere |
| `engine/app.sh` (`FRESH=1`: forgets everything, `BIN=folder`: another build) | starts Shiomi there, with settings of its own |
| `engine/over.sh grid`, `engine/panel.py`, then `engine/app.py keys starts panel crash end` | the keys, starting, the icon in the panel, a crash of Shiomi, the end of a game |
| `engine/app.py asked` | the desktop ends Shiomi: nothing is lost, nothing is left |
| `engine/app.py own` | games that Shiomi starts on a small screen of their own |
| `steam/steam.py first desktop wayland broken dead again native overlay play page` | games from Steam, in a lane. Steam itself is replaced by `steam/like.sh` |
| `cards/two.sh`, `cards/jobs.sh`, `cards/page.py` | the choice of a card: what each driver does, and what the page shows with two cards |
| `engine/switch.py plays` (`looks`) | the option "Mouse": chosen on the page, remembered, and what it changes in the game (pictures of it in both languages) |
| `engine/bar.py` | the bar comes, goes and does what its buttons say |
| `engine/bar_time.py TIMES`, `engine/bar_game.py NAME` | how long the bar needs, over the grid program and over a real game |
| `engine/buttons.py` | the buttons that open a folder or a file in another program |
| `engine/strangers.py`, `engine/strangers.py late` | another program with the same class is left alone |
| `engine/shiomi-games.sh NAME…` | real games with the real keys |
| `engine/waiting.py`, `engine/soak_app.py MINUTES` | memory and processor while it waits, and whether it needs more and more in many rounds of big, bar, window and back |
| `engine/strict-app.sh` | the whole app on a hidden desktop with KDE's normal permissions. The other tests run with special ones |
| `engine/two-games.py` | two games are big at the same time |
| `engine/app.py unknown` | Shiomi forgot its list while a game runs |
| `engine/again.sh NAME TIMES` | the settings page of a real game right after each switch, to find lost clicks |
| `engine/short.sh NAME TIMES` | how short a click may be until the game misses it, with and without us |
| `engine/rate.sh 144` | both ways of ShioCore on a hidden desktop with 144 pictures a second |

**Several tests at the same time:** `./lanes.sh` reads lines like `bar engine/last.sh bar` and gives each one a lane: its own hidden
desktop and its own copies of all folders, at most four at once. In a lane nothing can reach the real desktop. The long lists
`engine/all.sh` (first way), `engine/above-all.sh` (second way) and `engine/last.sh` (Shiomi) take names of their parts for that.
What measures time runs alone.

## On which desktops

| Desktop | How our picture is shown | Bar | Small screen of its own |
|---|---|---|---|
| KDE Plasma 6.5 or newer | a layer, kept above the game by a script in KWin. Full screen and window | a layer | yes |
| Sway, labwc, Hyprland, Wayfire, niri, COSMIC | a layer over all windows. Full screen and window | a layer | yes |
| GNOME | a window of the X server. Full screen and window | the same | yes |
| Xfce, MATE, Cinnamon, i3, Openbox and others without Wayland | the same, and Shiomi draws the pointer | the same | no, it needs Wayland |

What is different there:

- **Keys.** With Wayland they work while the game is in front, not over other programs. If the desktop uses the same key itself, it wins, and nobody
  can tell us. niri uses all four of ours in its usual settings. Every desktop can also give a key to `shiomi --big`.
- **A menu on the Super key** (Cinnamon always, Xfce in Linux Mint and Xubuntu): as long as Super is held, that desktop has the whole keyboard,
  and who only asked the X server for a key gets none. So without Wayland Shiomi also asks at the window in front, and hears its four keys from
  the keyboard itself (`linux/keys_x.rs`). It looks for nothing else in that and keeps nothing. MATE opens its menu at once when it is put on
  Super (not its usual setting), and then no key with Super works for anybody.
- **The small icon.** GNOME shows none without the extension "AppIndicator". Then Shiomi ends when its window is closed, and the settings page says so.
- **Messages of other programs** can only be held back on KDE. Elsewhere this option is not shown.
- **On GNOME** the pointer keeps the size and look that the game gives it, so "Size of the pointer" and "Hide the pointer after …" do nothing there.
- **Without see-through windows** (i3, Openbox) the bar has no shadow and no round corners, and a click beside an open list goes to the game.
- **A small screen of its own, as a window.** A desktop that puts windows side by side (Sway, Hyprland and niri in their usual settings) decides
  about the size. The picture fits inside, and when it is switched off the game has its own size in the middle, if there is room.
- **As a window behind niri:** niri tells nobody where a window stands. So our picture begins in the middle of the screen, and if the game stands
  somewhere else, or is moved away, a part of it can be seen beside our picture.
- **Without any window manager** nobody says which window is in front. It is not made for that.
