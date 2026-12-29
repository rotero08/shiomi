# Hand-over: ShioCore into Shiorin

For the session that builds Shiorin. State of 28 December 2026. How to use the library stands in `INTERFACE.md`. Here stands how it
gets into the app, what was measured, and what nobody has tested.

**Take the source from `~/vn-test/upscaler/backup/source-28-dec-0148`, not from the project folder.** That copy is exactly what the last long round
of tests was made with, and what is in the package `~/vn-test/upscaler/package/shiomi-0.1.0-1-x86_64.pkg.tar.zst`. The project folder goes on: since that night the
version for Windows is built there, and what both engines share moved to a crate of its own (`crates/engine`). That newer state passes the same small tests and a part of the
big ones, but **not** yet the whole round. When it has, this paragraph goes away.

**Decided on 28 December 2026: Shiorin offers the upscaler always, also when Shiomi is not installed.** So Shiorin has to bring the engine's
program along (`shiocore-screen`, on Windows later `shiocore-windows.exe`) and must not look for Shiomi. Shiomi stays an app of its own for games that Shiorin did not start.

**What it does:** the game starts on a small screen inside our program and is shown in one ordinary window with the game's name and
icon. `Super+U` (or your button) makes it big and sharp, in full screen or as a window. Off means the game's own picture, dot for
dot. The other way, a key in a game that already runs, belongs to the app Shiomi (`SHIOMI.md`). It works too, but Shiorin does not
need it, see part 6.

## 1. Build and test

The test tools (`~/vn-test/upscaler/…`, `engine/…`, `glass/…`) lie on the computer of the tests and are not in this repository.

| What | How |
|---|---|
| build | `cargo build --release -p shiocore-screen` (Rust 1.101.0, clang, lld; two minutes the first time) |
| tests without a game | `cargo test -p shiocore -p shiocore-filters -p shiocore-screen` (some use the graphics card without a window) |
| does it work on this computer? | `shiocore-screen check` tries every filter and says how long each one takes |
| by hand | `cargo run --release -p shiocore --example try -- FOLDER '{"on":true}' -- vkcube`, then `off`, `full`, `window`, `close` |
| with real programs | `~/vn-test/upscaler/engine/all.sh`, on the hidden screen, about 8 minutes. For the second way `engine/above-all.sh` |
| the same in half the time | `~/vn-test/upscaler/lanes.sh`: gives each part of those lists a hidden desktop of its own, four at once. How: `SHIOMI.md`, "Tests" |
| **everything**: both ways and Shiomi, several at the same time | `~/vn-test/upscaler/whole.sh`, with 54 tests. `round.sh` runs that and the two long lists below, and then the twelve real games in both ways: about three hours. The last time, in the night of 28 December: **3,189 checks right, 11 wrong**. All 11 are in the way over a running game, none in yours. Which ones: `OPEN.md` |
| one real game | `~/vn-test/upscaler/engine/play.sh NAME`, names in `engine/games`; `engine/tell.py report`; `engine/end.sh` |

Small tests for single questions, best with `lane.sh NAME` before them, because some faults only show on a fresh desktop:

| Command | Question |
|---|---|
| `engine/protocols.sh` | does a window only get messages that it knows? |
| `engine/fresh.py` | does the player's pointer follow when a game moves it, also right after the start of the desktop? |
| `engine/above-all.sh novel novel-window`, `engine/all.sh novel` | what visual novels do with their pointer: it hides, slides by itself, or the game draws its own. With `MISTAKE=1` and `hammer/wrong.sh` also for an engine that takes each of them for a 3D game |
| `engine/above-all.sh mouse mouse-window wrong wrong-window`, `engine/last.sh switch` | the switch "Mouse": automatic, normal and 3D. `wrong`: a visual novel with "3D". `switch`: the whole way through Shiomi |
| `engine/above-all.sh scale15 scale125` | everything about the pointer on a desktop set to 150 % and 125 % |
| `engine/pointer_watch.py SECONDS` | what a real game does with its pointer, without us |
| `engine/read.py NAME CLICKS` | reads in a real game: does each click bring the next line, and the same ones as without us? |
| `engine/enough.py above`, `engine/enough.py inside` | does "Automatic" take the filter that fits to how much bigger the picture gets, and does a filter chosen by hand stay? |
| `filters/near.py RATIO…` | how good is each filter when a picture gets only a little bigger? With five game pictures, without a window |
| `engine/pages_auto.sh LANGUAGE THEME`, `engine/bar_numbers.py` | pictures of all pages of Shiomi, and of the numbers over a game |
| `engine/lost.py WAY`, `engine/pulled.py` | does every movement of the mouse arrive, also directly after our window was pulled? |
| `engine/shape.py turn\|mode WAY` | does a game live on when the desktop's screen is turned or gets another size? |
| `engine/busy.sh COMMAND` | the same with a busy processor |
| `engine/soak.py WAY MINUTES` | does the engine need more and more memory when it is used for long? With all kinds of switching |
| `engine/soak_film.py WAY MINUTES` | the same with nothing but a film, at least twelve minutes. It found a real fault that the first one hides |
| `engine/hour.py WAY MINUTES` | a long time of play with small pauses. Does the memory really get smaller after half an hour? |
| `engine/pauses.py WAY SECONDS EVERY PAUSE` | does the short stop of `notes.rs` only happen while the game stands still? Needs the build `pauses` of `hammer/build.sh` |
| `engine/ends_well.sh WAY TIMES [quick]` | starts and ends the engine again and again. Does it always end in order? |
| `engine/zink.sh`, `engine/mesa.sh` as `BIN`, the real program in `MESA_BIN` | the same tests with Mesa in place of NVIDIA's driver: on the card, or with the processor alone |
| `pretend/cards.sh ENGINE vangogh intel-tgl …` | does the real driver of an AMD or Intel card take all filters? Without the card, so nothing is drawn |
| `engine/moving.py NAME` | menu and question of a real game whose title moves by itself |
| `glass/four.sh` | the real mouse in a Windows game: places, clicks, boxes, menus, dragging, 3D, window, own full screen, in six runs |
| `glass/monkey.sh SEED=… WHOLE=1` | the same in a random order: clicks, taps, dragging, wheel, views, boxes, menus, switching. `WHOLE=1`: the game's window goes along with the mouse, otherwise the glass |
| `glass/win.sh NAME SIZE WIDE PART…` | the same for programs for Linux: `sdl3`, `gtk3`, `glfw`, `qt6`, `gtk4`, `electron`, `sdl2`, `sdl1` |
| `glass/busy.sh COMMAND…` | any of these tests while another program draws all the time. The desktop is busy then between two messages, and mistakes in their order show |
| `glass/wheels.sh WAIT…` | the mouse goes somewhere, and the wheel is turned after so many milliseconds |
| `glass/views.sh WHOLE=1`, `glass/hand.sh WHOLE=1`, `glass/f5.sh 25 WHOLE=1` | turning the view with a held button; slow and quick hands; the game's own full screen on and off while the mouse moves |
| `glass/late.py`, `glass/lists.sh`, `glass/menus.sh`, `glass/twos.sh`, `glass/scale.sh` | clicks right after a jump, lists and menus of GTK, two screens, a desktop with another scale |
| `stretch/play.py PICTURE.png WAY…`, `stretch/winplay.py`, `stretch/look.sh` | a game that stretches its picture by itself: is the way found, is the picture right, and do clicks land? 14 ways |
| `light/light.py` | this version against an older one: processor, card, memory, start, delay |
| `light/kinds.sh SECONDS WAY[/LAYERS[/1 or quick]]…`, `light/kinds_in.sh` | does an old, a half drawn or a too new picture of the game ever get shown? The test program numbers its pictures by their tone. `LAYERS`: so much work for the card, `1`: the game waits for the screen. Needs the measuring build (`light/fresh.sh`, `light/build.sh`) |
| `light/left.py TIMES WAY` | on and off again and again: does anything stay behind in the X server or in the engine? |
| `light/seen.py ENGINE WAY…`, `light/seen_in.sh` | is the picture that one sees really the game's, with other drivers too? |
| `glass/luanti.py none full window own` | **a real 3D game** (Luanti, free, in the test folder) in a small world that writes down where the player looks: how far does the view turn for each dot of the mouse, do clicks on a page land, and is anything lost while our picture comes, goes and changes? `WINDOWS=1`: its version for Windows |
| `glass/look3d.py HOW…`, `glass/look3d_in.sh` | a small 3D game of ours for Linux that moves its pointer in four manners. Does the desktop's X server live on? |
| `glass/flash.py seen hidden` | can one see the game's own window at a wrong place for a moment when our picture comes, goes or changes? |
| `glass/slowturn.sh MODE…`, `glass/upplace.sh MODE TIMES` | turning the view slowly with a held button; does the last step of a turn arrive before the button is let go? |
| `glass/dragplain.sh` | what does a desktop with another scale do to the steps of the mouse without us? |
| `glass/ourscut.sh cut\|whole pip` | a small window that always stays on top, as a browser's video: in our window it lies above the picture and gets its clicks, in full screen the picture hides it, as a game in full screen would |
| `glass/corners.sh WAY…` | does KDE's overview come when the mouse is pushed into a corner? In full screen it must not. Needs a hidden desktop with live corners: `KEYS=" "` in front of `./lanes.sh` or `screen/up.sh`. Without it no corner ever does anything, and the test proves nothing. `STEP=1`: a slow hand, `SCALE=1.5`: another scale |
| `glass/hidden_panel.sh WAY…` | a panel of the desktop that hides itself and comes when the mouse touches the edge: it must stay away in full screen. Needs live edges too |
| `glass/switchclick.sh WAY MANY`, `glass/helperdot.sh MANY`, `glass/pairs.sh MANY` | clicks at bad moments: while our picture comes or goes, on the few dots near a corner that are ours, a double click right after a right click |
| `glass/moments.sh WHAT MANY` | a click right after something has changed (a view, a menu, the game's own full screen, our window, off and on, a right click), in a game that is slow: `SLOW=100`, `33` or `16`. `CUT=1`: with the glass. Several with `+`: `view+f5+off` |
| `glass/flick.sh WAY MANY` | the button is pressed and let go in the middle of a quick movement. `SLOW` as above. `JUMP=1`: one far jump, and the press `WAIT` ms after it (0: in the same instant). `glass/engine.py NAME SIZE flick`: the same for programs for Linux |
| `glass/given.py LANE…` | how long did the desktop take to give the mouse to the game, and back? Read from the engine's log |
| `glass/rawsee.py mice` or `pointer`, `WORDS…` | what Xwayland's own mice, or the pointer of the X server, report while the mouse does this (words as for `poke.sh`) |
| `PAGES=32 python3 glass/luanti.py full` | in the real 3D game: its page is closed and our picture switched off right after. Is any step of the mouse lost? |
| `LEAVES=26 EDGE=1 python3 glass/luanti.py window full` | the same again and again, with the mouse near the edges of the picture. How many steps are lost, and when is the first turn seen? |
| `glass/twice.py LANE…`, `glass/around.py LANE TIME BEFORE AFTER` | was the player's mouse moved more than once while our picture went away? And everything that the engine said around a moment. Both read its log, so with `SHIOCORE_TALK=1` |
| `engine/understands.py` | which windows of a game for Windows say that they understand the question "have you read everything"? |
| `light/last.sh FOLDER`, `light/wa2big.sh` | all numbers about processor, card, memory and delay, this version against an older one, 20 minutes; and WHITE ALBUM2 in a window that is nearly as big as the screen. With no other test at the same time |
| `busy.py write FILE`, `busy.py read FILE FROM TO` | was the whole computer slow at that moment? Notes once a second how long programs had to wait |
| `glass/rimpush.py WAY…`, `engine/inrim.py` | the outermost dots of the screen: a click after a jump there, after pushing against the edge, and after going back a little |
| **`mouse.sh FOLDER`** | all of this about the mouse, 128 tests from `whole-mouse.txt`, three at the same time (the ones with much moving: two) |
| **`own.sh FOLDER`** | games in their own full screen, all ways in which a game can stretch its picture, Mesa's drivers and a chosen card: 22 tests from `whole-own.txt` |

**Tests with clicks while the game's window goes along:** at most two at the same time. With more, the desktops themselves are too busy, and
clicks seem to get lost that arrive with one or two.

## 2. What the app has to change

The names are from the app's code of 26 December 2026. On 27 December at 00:11 I looked once more: all of them are still there. I only read
it.

### The code

1. Take `crates/shiocore`, `crates/filters`, `crates/screen` and `vendor/smithay` (from the project folder of later days also `crates/engine`). In the big `Cargo.toml`: `exclude` also `vendor`,
   the lines of our `[workspace.dependencies]`, `[patch.crates-io]` for Smithay (it has seven repairs and one small function of its
   newer source: without them the keyboard and the clipboard fail, and a long film needs more and more memory), and
   `[profile.dev.package.shiocore] opt-level = 3`. Your release profile already has `panic = "unwind"`. Keep it: a fault while
   drawing is caught, and the game goes on.
2. The package needs `xorg-xwayland`, and `shiocore-screen` has to lie where `shiorin-inside` lies. Find it with your
   `launch::helper` and give it as `Options::program`. The package also has to bring the licence texts of everything in
   `LICENCES.md` (CuNNy, ArtCNN, FSR 1, Smithay and the libraries). `packaging/licences.py` here is your script with those added:
   take its `HEADS` and the new lines of `OTHERS`.

### Starting a game

3. **`run.rs`, `launch`:** after `launch.plan(…)` and before `plan.start(…)`: make a folder of its own, for example `run/screen`,
   and call `Engine::start`. It takes 0.3 seconds. `class` is your `watch::class(app_id)`, so your script in KWin finds our window
   without any change. If it returns an error, start the game as today and tell the person the reason once. Only for playing.
   Installers (`Job::Install`) do not need it.
4. **`wall.rs`, `environment` and `screen_and_sound`:** with the engine, `DISPLAY` and the socket `/tmp/.X11-unix/X…` are the ones
   of `engine.display()`, not those of the app. `XAUTHORITY` is not needed, our X server has none. The game then no longer sees the
   desktop's X server and the programs on it. The game gets another environment than the engine then. So add
   `shiocore::led_back(…)` for every setting that you pass on: it keeps programs away from Wayland. Without it a player who has
   `PROTON_ENABLE_WAYLAND=1` or `SDL_VIDEODRIVER=wayland` in their settings sees no game.
5. **`typing.rs`:** take `XMODIFIERS` from `engine.environment()` if it is there. The engine tells fcitx5 about its own X server.
   `listening()` also finds it when it connects to `Some(engine.display())` instead of `None`.

### While it runs

6. **`run.rs`, `look_at_windows`:** `w.place()` is now the inside of our window, with black edges in full screen. The place of the
   game's picture is `view.on_desktop((x, y))` with the newest `Event::View` and the corner of `w.place()`. Then `over.rs` and
   `pointing.rs` need no change. Look again when a new `View` comes, because the picture can move without the window. `XWatch` finds
   nothing on the desktop's server then, because the game is not there any more, and that is right. On a desktop without KWin nobody
   can tell where a Wayland window stands. Only in full screen it is known: `view.place` on the screen `view.screen`.
7. **`pointer.rs`, `follow`:** it uses `Server::connect` in `crates/desktop/src/x.rs`, which always takes the desktop's own server.
   It needs the display as one more word: `Some(engine.display())`. **Tested** with a copy of your older file that did just that:
   places, clicks and the held Shift key work as on the desktop's server, in full screen too. The place still counts from 0 to 1
   over the game's own window. If the player cut an edge off (`Wish::cut`), the picture from step 8 is smaller than that window:
   `view.cut` and `view.own` say by how much.
8. **`moment/picture.rs`, `window(id)`:** take `engine.picture(false)`. It is the game's own picture, not enlarged, without the
   pointer and without KDE's permission. KWin would give you the enlarged one with black edges. Used in `pointing.rs`, `screen.rs`
   and `moments.rs`.
9. **`watch.rs`, `close_windows`:** no change. Closing our window asks the game, so its "Quit?" question comes.
10. **Save for each game:** the `Wish` of every `Event::Wished`, and the size of every `Event::Screen`. Give both back at the next
    start (`Options::wish`, `Options::screen`). Only if you ever put our picture over a game that ran already: also `Event::Turns`,
    for `Options::turns`.
11. **No messages while a game is big:** the engine only keeps the screen from going dark. For messages call
    `org.freedesktop.Notifications.Inhibit` on D-Bus, it counts as long as your connection lives.

### The end

12. **The game's program ended without a window:** call `engine.stop()`. The engine cannot know that, it would wait ten minutes.
13. **`Event::Ended(Some(…))`:** the engine died, and the game has lost its screen. End it with `Ask::End`: most games end by
    themselves, but one test program hung for ever in NVIDIA's driver.
14. **`left.rs`, `join`, and `run.rs`, `go_on`:** after a restart of the app also `Engine::join(run/screen)`. The engine outlives
    the app, like your guard.
15. The guard deletes the private folder at the end. That does not disturb the engine, it ends 2.5 seconds after the game.

### Settings

16. The filters for the list: "Automatic" (`Filter::default()`, the best first choice, see `INTERFACE.md`), then `Model::ALL` and
    `Fit::Lanczos`, with `name()`. `shiocore::measure(None, card)` says which ones are quick enough here (less than 12 ms for films). Keep the numbers for each card and version (Shiomi: `measure.rs`). `shiocore::enlarge` makes a
    preview from a saved picture in 0.25 seconds. If `shiocore::cards(None)` names more than one card, offer the choice
    (`Options::card`), and "Automatic" as the first one.
17. Keys: ask the desktop first which ones are free. Here Super+U, Super+F, Super+Shift+B and Super+Shift+P are.
18. `Wish::mouse` (automatic, normal, 3D) needs no place in your settings as long as every game starts on our own screen: it only
    counts for a picture above a running game. If you offer that too, take the option from Shiomi (`options.rs`, `what_it_does`).
19. **If the player makes the game big with Shiomi and not with you:** for some games Shiomi's engine moves the game's own window along with
    the mouse (part 6, "Who gets the mouse"). Your script in KWin and `XWatch` then hear of a new place with every step of the mouse, up to
    a thousand times a second. So leave out new places while a layer window of the class `shiocore-screen` lies on the desktop (KWin gives it
    the name of the program's file), or look at most ten times a second. Otherwise your app works for nothing, and your box over the game would follow the hidden window.
20. Shiorin on Windows: part 7.
21. **Other desktops than KDE** (only when you want Shiorin to run there). The engine works on them, see `SHIOMI.md`, "On which desktops". Three things
    are yours. Keys: put all of them into `Keys::others`, because there only the window in front hears them. If you ask the X server for keys yourself, a menu on
    the Super key makes you deaf (Cinnamon, some Xfce): `crates/shiomi/src/linux/keys_x.rs` shows the way past it. The place of our window: your script for KWin
    is not there, but in full screen it is the corner of the screen. Your box over the game: GNOME has no layers, so it has to be a window of the X server
    there that no window manager looks after, as our bar is one (`crates/shiomi/src/linux/over.rs`).

### Seen by the way, not our part

- **Your package has the name of the home folder in it.** `/usr/bin/shiorin` holds the path of the folder it was built in, 1392
  times, and with it the name of the account that built it (counted with `strings`). `packaging/arch/PKGBUILD` here shows how to take it out
  (`--remap-path-prefix`), and it stops when the name is still there.
- `pointer.rs` with `shift: true`: when the answer is "for the game", my test program sees "Shift up" but never "Shift down". The
  same happens without our engine.
- The KiriKiri novel whose picture is 1284×743 (its name stands in the brief, section 3) is black with your default, with and without us. `PROTON_NO_D7VK=1` makes it right.
- WHITE ALBUM2 in its own full screen draws 300 to 400 pictures a second, with and without us, and the card works for nothing. In
  our screen that is harmless for the picture. `DXVK_FRAME_RATE=60` could spare the power. **Not tested.**
- **A program that keeps Proton up to date** changed Steam's folder "Proton-GE Latest" from GE-Proton11-19 to 11-20 in the middle of
  my tests (26 December, 02:59). `play` only borrowed the version from there, so the next start of a game wanted to download 600 MB,
  and without internet it failed. The same waits for every Shiorin that takes its Proton from there.
- **ネコぱら vol.2, the text hook:** after skipping with Ctrl it can take another source of text, and after the next start it said old
  lines again. Seen while I tested reading, with my copy of `bin/play` of 25 December, 09:07. With a fixed source (`source` at the
  start) it did not happen.

## 3. What was measured

Release build of the evening of 27 December 2026, on one laptop (RTX 4070 Laptop, driver 620.85.02, KWin 6.8.4, 1920×1080), always on
the hidden screen. Rows about long use, 144 Hz, AMD, Intel and Mesa are of 26 December and were **not** measured again with this build
(at 144 Hz only the delay was). The goals are those of the first plan.

| Goal | Result | How |
|---|---|---|
| ten real games start, show the right picture, take clicks and keys, open dialogs, close | **12 of 12**, no difference to the same game without ShioCore. The table stands in `FINDINGS.md`, part 11 | `engine/both.py` |
| switching twenty times: no crash, no stuck key or button | 20 switches in 5 seconds while a key and a mouse button are held: each one went down and up equally often | `engine/desk.py switch` |
| no flicker | a test program numbers its pictures by their tone. In more than 40 runs at 60 and 144 Hz, also while the card was busy, the hidden screen never showed an older picture after a newer one (builds of the night and morning of 27 December, not the last one). Two of about 1,000 pictures of a GDI game at 144 Hz were half drawn, and that comes from X11 itself. What a real screen shows was **not** seen | `light/kinds.sh`, `FINDINGS.md`, part 23 |
| pointer at most half a game dot off | at most 0.49 dots at five window sizes and in full screen, 120 places each. With the desktop at 125 % and 150 %: clicks everywhere, in menus, at the edges and corners land right | `engine/grid.py points`, `glass/scale.sh`, `glass/corners.sh` |
| still picture: about 0 % | 0.0 % of the processor for the engine and for its X server, 0 pictures drawn, and the engine is not in the card's list of busy programs. WHITE ALBUM2's title with falling snow: 7.6 % of one core | `engine/memory.py` |
| film at 60 Hz with the default filter: nothing lost | 60 new pictures from the game, 60 drawn by us, each second. That is what we drew, **not** what the screen showed | `engine/film.py`, `engine/speed.py` |
| a screen with 144 Hz | with the default filter 144 new pictures from the game and 144 drawn, each second. As the second way: 142 to 144. While other programs keep the processor or the card busy it can fall to 100 for a few seconds. Each picture costs 2.5 ms of the processor, the driver's own work included. The build of the evening before does the same: 28 runs in turn, 140.7 and 140.5 pictures in the middle | `engine/rate.sh 144`, `engine/rate_turns.sh` |
| added delay: at most one picture (16.7 ms) | 0.7 ms of our own. Then the desktop shows it with its next picture, as for any window. As the second way 0.9 ms at 60 Hz and 0.8 ms at 144 Hz for a game that waits for the screen (before 27 December 16.7 and 6.9 ms), and about 6 ms for a film that makes 100 pictures a second at 60 Hz (`FINDINGS.md`, part 23) | `light/light.py`, `slide/step.sh` |
| memory under 150 MB without the game | engine 42 to 57 MB, its X server 42 to 53 MB, so together **96 to 107 MB** in a film. Counted is what only they use, not the shared libraries | `light/light.py inside` |
| used for a long time | 1161 switches in four minutes: nothing stays. A film: 11 MB more for an hour in the first way, 15 MB more in the second. It belongs to NVIDIA's driver and goes away at the next pause of the game, at the latest at 60 MB. While the picture stands still: nothing | `engine/soak.py`, `engine/soak_film.py` |
| app killed, game crashed, screen changed | the game goes on and is joined again. The engine ends 2.5 seconds after a crashed game. A turned screen and another scale change nothing | `engine/life.py`, `engine/desk.py screen` |
| the drivers of AMD and Intel, without such a card | 17 AMD and 21 Intel cards take all filters, and nothing grows. **Not** tested: right pictures, speed | `pretend/cards.sh`, `FINDINGS.md`, part 17 |
| Mesa's software driver | everything works, but slowly: 235 ms for one picture with 4x24, so a film steps back to Lanczos (15 ms) | `engine/mesa.sh` |

Also tested, all without a fault: copy and paste in both directions, Japanese typing with fcitx5 and mozc in a name window, held
pointer, menus and endless turning as in 3D games (also with a held button, and with the raw mouse), a game that goes to full screen
by itself, two screens, maximised and tiled windows, programs of Linux (vkcube, glxgears, GTK, Qt).

## 4. What does not work

- **If our program is killed, the game loses its screen.** Nothing can repair that. So a fault while drawing is caught, and strange
  sizes and texts from the game are checked. It did not happen by itself in any test.
- A window near the edge of the desktop can hang out of the screen when it gets bigger, because KDE keeps its middle where it was.
  Your script in KWin could move it back.
- The second clipboard (middle mouse button) and dragging files into the game.
- Graphics cards without OpenGL ES 3.1. The library says so before the game starts.
- A small screen of its own on a desktop without Wayland (Xfce, MATE, Cinnamon, i3 and others). Ask `shiocore::has_own_screens()` first. There only the second way works
  (part 6), and it does, since 29 December 2026.
- "No messages while a game is big" is not in the engine, see step 11.
- Wine's own windows for Japanese suggestions are not touched, only those of fcitx5 were tried.
- Only over a running 3D game for Windows, in our window or with a menu bar in the picture: if the button is let go while the mouse is still flying, that can land some dots beside. The press is exact,
  and so is letting go when the mouse rests. Visual novels never have this.
- Over a running game KDE draws a small blue glow, about 25 dots, while the mouse is right at a corner of the screen that does something (by
  default the upper left one). The corner itself stays quiet. And an action that the player has put on a whole *edge* of the screen can still open
  where the real mouse is in the game. By default there is none. On our own small screen neither can happen.

## 5. Never tested

- The real screen, and with it variable picture rates. Everything ran on hidden screens at 60 Hz. Speed, delay, and whether an old picture
  is ever shown were also measured at 144 Hz.
- Real cards from AMD and Intel. Only their drivers were tried, on a card that does not exist (`FINDINGS.md`, part 17).
- Two real graphics cards. The choice is there (`Options::card`), and each driver of this computer was chosen once. A second card was not
  there to try.
- IBus. Only fcitx5 was tried.
- Other desktops than KDE with a real screen and mouse. Thirteen of them were tried hidden, with test programs (`SHIOMI.md`, "On which desktops").
- Playing for hours. The longest run was one hour of a moving picture with small pauses, in both ways: the memory has an end (part 3
  of `FINDINGS.md`). Of a real game it was a few minutes.
- A settings program that is its own file beside the game.
- Gamepads. They do not go through us, so nothing should change.
- Touch screens and pens. Our own window passes nothing of them on.
- Many real 3D games. One was used, Luanti 5.18.1, for Linux and for Windows. All other ways of turning a view were tried with programs of our own.
- Steam itself. Its container, its Proton and its start command were used, but Steam would have started on somebody's real account.
- The app itself together with the engine. Tested were its start code (`play`), and copies of `pointer.rs` and `typing.rs`.
- KDE older than 6.8. For the second way a faked version number was tried, nothing else.
- Installing Shiomi's package into the real system. `pacman` installed and removed it in an empty folder of its own, nothing stayed
  behind, KDE's icon finder finds both icons there, and the two programs from it passed 143 checks.

## 6. The second way: a game that already runs

Shiorin does not need it. It is for Shiomi, and it is in the same program, so it comes along when you take the code. If you ever
want it, for example for a game that was started somewhere else: `INTERFACE.md`, "A game that already runs".

**The code**, all in `crates/screen/src/above/`:

| File | What |
|---|---|
| `mod.rs` | holds everything together: where the picture stands, when it is there, when it ends |
| `x.rs` | the desktop's X server: the game's windows, their pictures, and the held pointer devices |
| `family.rs`, `program.rs` | which windows belong to the game, and which only look like it |
| `hand.rs` | the mouse: clicks, wheel, dragging, held pointers, 3D games |
| `turning.rs` | a 3D game turns its view as long as a mouse button is held. Only numbers |
| `real.rs` | when the real mouse goes into the game, and which of the two ways it takes |
| `glass.rs` | the first way: an invisible window over the whole X screen, which plays a smaller screen |
| `follow.rs`, `above.js` | the second way: the game's own window goes along with the mouse |
| `frame.rs` | our own window with its bar, in window mode. Only numbers |
| `corners.rs` | KDE's corners do nothing in full screen. Only numbers |
| `knows.rs` | does the game know already where its window stands? Only numbers |
| `clicks.rs` | a click waits until it does, and the window stands still until the click was read |
| `pictures.rs` | how the game's pictures come to us: straight on the card, or as a copy when the X server uses another driver |
| `ready.rs` | when a picture of the game is finished, and whether we read it too late (`FINDINGS.md`, part 23) |
| `surface.rs` | our picture on the desktop |
| `kwin.rs`, `above.js` | the small script in KWin that keeps our picture right above the game |
| `desk.rs` | which kind of desktop is this, and so which of the three ways our picture is shown |
| `window.rs` | our picture as a window of the X server, for desktops without layers |
| `mice.rs` | the mouse on such desktops: held while it is over our picture, let go where a window of the game or of somebody else is |
| `arrow.rs` | the pointer that we draw ourselves where no desktop does it for us |

Both ways share `host.rs` (main loop and messages), `draw.rs` (filters), `sizes.rs`, `pointer.rs`, `bars.rs` and `ear.rs`.

**Measured** (release build, hidden screen; the tables stand in `FINDINGS.md`, parts 14 to 16):

| What | Result | How |
|---|---|---|
| real games | 12 of 12, in full screen and as a window | `engine/both.py` with `WAYS="with without above"` |
| mouse, keys, windows, dialogs, two screens, other desktops of KDE | the last round: 11 wrong of about 2,900 checks for this way, each of them right when it ran again, except for a screen turned by 90°, where Wine gets no mouse without us either (`OPEN.md`) | `round.sh` |
| still picture | 0.00 % of the processor | `engine/above.py still` |
| film | the grid program makes 100 pictures a second, we draw 60. From its picture to ours about 6 ms. For a game that waits for the screen 0.9 ms. The engine takes 5 to 7 % of one core | `light/light.py`, `slide/step.sh` |
| a real game that moves all the time | WHITE ALBUM2 with falling snow: the engine takes about 10 % of one core, the desktop's X server about 8 % (a part of that is the game's own) | `light/real.py` |
| memory | 42 MB while the picture stands still and 53 MB in a film. Counted is what only the engine uses, not the shared libraries | `light/light.py` |
| KDE's normal permissions | everything it needs is there without asking anybody | `engine/strict.sh` |

**Who gets the mouse.** For a game of Wine normally our picture, and it passes everything on. But a game that turns its view by the
steps of the mouse needs the real one, in its own small window below our picture. Nobody can ask a game for that, so the engine goes by
signs (`hand.rs`, `turns_view` and `let_through`):

| The game's pointer | Who gets the mouse |
|---|---|
| can be seen | we |
| is hidden, and nothing else. It rests, a film runs, or the game draws its own | we |
| is hidden, and the game holds it in a place smaller than the screen | the game, at once |
| is hidden, and the game puts it back to the same place twice in 0.4 seconds, each time right after a movement of the player | the game, at once |
| is hidden, no button is held, and a program for Linux holds it (the X server refuses to give it to us too). 3D games made with SDL do that | the game, at once. Meanwhile the X server has to be reminded of that hold (`X::look_at_hold`), or the mouse runs out at the edges |
| is hidden, and held in the whole screen. Wine does that by itself when a window is so big | the game, when it stays hidden for 0.15 seconds although the player moves the mouse |
| is hidden while a button is held, and the game puts it back or does not move it: it turns its view as long as the button is held | the game, the next time a button is pressed. The first time only when `Wish::mouse` is `View`, or when it was remembered from the last start (`Options::turns`) |
| anything, but it is a program for Linux: no `/winex11.` in `/proc/PID/maps` and no `_WINE_HWND_STYLE` at its window (`program.rs`, `x.rs`) | the program, always |

For the last two the game's own small window has to lie under the pointer although its picture is big. Two ways (`real.rs`):

| | The glass | The window goes along |
|---|---|---|
| How | an invisible window over the whole X screen that plays a smaller screen. Xwayland makes the way of the mouse shorter by itself | our script in KWin moves the game's window with every step of the mouse, before the game hears of that step |
| When | full screen, the desktop's first screen, a size from Xwayland's list, the game is in front, nothing above it | everything else |
| How exact | always | when the mouse rests. While it moves at most one step behind for some thousandths of a second, and 3 ms after the last step the engine puts it right |
| Stands still | always | while the game shows no pointer or turns its view, and while it keeps its pointer in a place |

**In which order things move** (`put_game_under`, `tidies_up`), so that nobody sees the game's own window jump and no hidden mouse stays behind:
our picture comes, and only when the desktop has drawn it the window goes into the corner. Before our picture goes, the window goes home, and a
hidden mouse is put on the same dot of it. That takes some thousandths of a second. From then on nothing else may move the mouse (`Along`): a
game can hold its pointer in its window, so the X server may have to push the pointer when that window goes home, and it looks as if the game had
moved it. While the view turns, the window stays where it is.

If our program is killed, the script brings the window home (after 45 to 140 ms).

**Never hold the mice (`XIGrabDevice`) over a program for Linux.** If it hides its pointer meanwhile and moves it, as every 3D game
does, Xwayland 26.1 reads an empty address and ends, and with it every program on the desktop's X server. It is a fault of Xwayland, but
only our hold reaches it. Wine always moves the pointer in a way that is safe. See part 23 of `FINDINGS.md`, and test with
`glass/look3d.py`.

**Clicks wait for the game** (`clicks.rs`). Wine counts a click from where it last heard that its window is, and a game reads its messages only once for each of its pictures. So after
every move of the window the engine asks the game whether it has read that (`_NET_WM_PING`, twice), and until then no click goes to it. Clicks of the real mouse are held by the X server for us. With a mouse
that rests this takes 0.3 ms. If the button is up again before the game was ready, the engine passes the whole click on by itself, each part at its own place. Who changes anything about when the window moves has to run
`glass/moments.sh` and `glass/flick.sh` (also with `JUMP=1` and `WAIT=0` to `3`) with `SLOW=100` and `SLOW=16`: a test program that reads at once hides every mistake of that kind. The reasons stand in part 23 of `FINDINGS.md`, "Clicks in 3D games that are slow".

**Corners and edges of the screen.** KDE opens an overview of all windows when the mouse is pushed into the upper left corner, except while the window with
the keyboard is in full screen. Over a running game that is the game's small window, so the engine has to keep the corner quiet itself (`corners.rs`): KWin
puts the mouse back by one dot after each touch, and then our surface asks for "away and back again", which makes KWin forget the touch. Where the real
mouse is in the game, a few dots of each corner stay ours for that, until it turns out that the corner does nothing. The app needs nothing for all this. But
**a test on a hidden desktop only shows it with live corners** (`KEYS=" "`).

How much the picture moves never counts, so films and moving figures change nothing. The mouse is ours again when the pointer can be
seen for 0.1 seconds, or when it comes out of the game's own window. A wrong guess does no harm: the pointer stays at the dot where
the game has it, only the place of the game's own window lets the mouse through, and a test program that is always wrong passes
everything a visual novel needs.

**The player can say it too** (`Wish::mouse`), because no rule can read every game. `Auto` is the table above. `Pointer`: the mouse
never goes straight into the game. For games that draw their own pointer *and* hold it in their window: no sign tells them from a 3D
game. They work with `Auto` too, but their pointer is faster. `View`: it goes there whenever the game hides its pointer, and when it
comes out of the game's own window while the game is in front, it is put back to the middle. For games that read the raw mouse
without holding the pointer. On our own screen all three are the same, because there the game has the real mouse anyway.

**Boxes over the game** stay above our picture when they lie on the `overlay` layer, those of the app and those of any other
program. So your box and your pop-up work over this way too, also when Shiomi made the game big and not Shiorin.

**A trap in KWin** that your own scripts know too: after some script was unloaded, `loadScript` can give a number that an older
script still has. Then "run number 3" starts the wrong one. `kwin.rs` looks at the numbers first and uses `start` when ours is
taken.

## 7. When Shiorin runs on Windows

Written on 29 December 2026. The engine for Windows is ready to be used by Shiorin. The library and its events are the same as on Linux, so most of your code can stay. `INTERFACE.md`, "On Windows", says
what is different, `WINDOWS.md` how it works inside.

**Where to take it from:** the first commit of this repository. Its code is the one that the tested download was built from, only a few comments are newer. On the computer of the tests the same lies in
`~/vn-test/upscaler/backup/source-29-dec-windows`. (For Linux the older copy at the top of this paper still counts.)

**What to take:** `crates/shiocore`, `crates/filters`, `crates/engine` and `crates/windows`. Not `crates/screen` and not `vendor/smithay`, those are only for Linux. The filters come finished
(`crates/filters/finished/windows.bin`), nothing is compiled on the player's computer.

**How to build it:** from Linux, `cargo build --release -p shiocore-windows --target x86_64-pc-windows-gnu` with the tools of `WINDOWS.md` part 6. With Microsoft's own tools (`x86_64-pc-windows-msvc`) nobody has tried it.

**What the download needs:** `shiocore-windows.exe` (7 MB) beside Shiorin's own program, and the licence texts (`packaging/licences.py` with the word `windows`). Give its place as `Options::program`, or None if it lies in the same folder.

**The one big difference:** there is no small screen of our own. The game starts as without us, and our picture comes over its window. So:

1. Start the game first. No `environment()`, no `DISPLAY`, no wall is needed for us.
2. Wait for its window: `shiocore::front(program)` tells which window came to the front, with its process and the file of its program. Take the first one that belongs to your game or to a program that it started. Many games
   show a small start window first, so listen on.
3. `Engine::start(&Options { folder, window: Some(found.window), class: found.class, wish, keys, program, ..Options::default() })`. In the test computers our picture was there 0.25 to 0.45 seconds later. An error is a sentence for the player, and the game goes on without us.
4. If the game opens another big window later and the first one is gone, the engine ends (`Ended(None)`, 0.2 seconds after the program, 5 seconds after its last window). Then begin at step 2 again.
5. **Your box over the game** has to be a window that always lies on top. That was tested with a small window of another program: it stays above our picture, clicks on it reach it, and clicks beside it reach the game. Our picture is an ordinary window right above the game. Only when the taskbar
   of the same screen does not go away in full screen, the engine puts it above everything, and then your box is below it. That was never seen since 29 December, but it costs nothing to bring your box to the top again
   (`SetWindowPos` with `HWND_TOPMOST` and `SWP_NOACTIVATE`) whenever a new `View` comes.
6. **Places:** `view.on_desktop((x, y))` with the corner of the screen `view.screen`. The game's own window lies hidden below ours and can move, so do not ask Windows for its place while `view.open` is true.
7. **The picture for cards:** `engine.picture(false)`, the game's own picture without the pointer, in its own size, also on a desktop with 150 %.
8. **Keys:** `Options::keys` works here. The engine takes them only while the game is in front.
9. When `view.held` is true, the game has taken the whole screen for itself and nobody can show a bigger picture. Tell the player to choose "window" in the settings of the game (Shiomi: `Why::Covers` in `engines.rs`).

The engine never touches the game's program: it writes nothing into it and loads nothing into it. So your text hook is alone there.

**What was tested, and what not:** `WINDOWS.md` part 9 and `OPEN.md`, "Windows". The most important: no test ran on a real graphics card yet, so nobody knows the speed.
