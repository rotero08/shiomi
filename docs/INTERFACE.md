# How to use ShioCore

ShioCore makes the picture of a game bigger and sharper while it is played. It has two parts:

| Part | What it is |
|---|---|
| `crates/shiocore` | the library that an app uses. Small: `anyhow`, `serde`, `serde_json` and nothing else |
| `crates/screen` | the program `shiocore-screen`. The library starts it as its own process, one for each game |

`crates/filters` belongs to the program. Shiorin and Shiomi only talk to the library.

There are two ways:

| | A game that the app starts | A game that already runs |
|---|---|---|
| How | the game runs on a small screen inside our program. Our program shows that screen in one ordinary window with the game's name and icon | the game stays on the desktop. Our program shows its picture bigger, right above its window, as Magpie does it |
| `Options::window` | None | the window's number from `windows()` |
| Works with | everything that runs on an X server | the same |
| If our program dies | the game loses its screen | nothing happens to the game |
| For | **Shiorin**, and Shiomi if the player wants it | Shiomi |

Everything below is about the first way, unless it says otherwise. The second one has its own chapter near the end.

This document is true for the code of 28 December 2026. Everything here was used in a test, except where it says otherwise. Every name of the
library with a short sentence about it: `cargo doc -p shiocore --no-deps --open`.

**For Shiorin:** the last long round of tests was made with the code of 28 December, 01:48 (`HANDOVER.md` says where it lies). What is newer than that is marked with
"new since the package". The first way, the one for Shiorin, is the same in both.

## The shortest use

```rust
use shiocore::{Engine, Event, Options, Wish};

let options = Options { folder: private_folder, class: "steam_app_123".into(), wish: saved_wish, ..Options::default() };
let (engine, events) = Engine::start(&options)?;             // about 0.3 seconds
Command::new("the-game").envs(engine.environment()).spawn()?;
engine.wish(&Wish { on: true, ..saved_wish })?;              // at any time
for event in events {                                        // on a thread of its own
    match event {
        Event::Wished(wish) => save(wish),
        Event::Ended(why) => break,
        _ => {}
    }
}
```

`crates/shiocore/examples/try.rs` is a small program to try everything by hand:
`try FOLDER '{"on":true}' -- vkcube`, then orders such as `off`, `full`, `window`, `picture FILE.ppm`, `close`. For a game that
already runs: `try FOLDER '{"on":true}' --over WORD`, with a word from its title.

## The life of an engine

1. **`Engine::start(&Options)`** returns when a game can be started. If it returns an error, the engine cannot work on this
   computer. The text is a plain English reason ("this desktop has no Wayland", "the program Xwayland is needed …"). Then start
   the game without the engine.
2. **Start the game** with everything from `engine.environment()`. A program that builds a wall around the game needs only
   `DISPLAY` and, for typing Japanese, `XMODIFIERS`. The rest keeps programs of Linux away from the desktop's own Wayland server.
   Leave `XAUTHORITY` out, our X server has none. **If the game gets another environment than the engine** (for example the one of a
   program that started the app), add `shiocore::led_back(|name| is_set_there(name))` too: it leads programs back to the X server whose
   environment sends them to Wayland (`SDL_VIDEODRIVER` and so on). Otherwise the game's window opens on the desktop and our screen
   stays empty.
3. **Our window opens with the game's first picture.** Before that there is nothing to see (`View::open` is false).
4. **The end.** The engine ends by itself about 2.5 seconds after the last window and the last program of the game are gone. The
   last event is always `Ended`. Nothing stays behind: no process, no socket, no file in `/tmp`.

Three things only the app can know, so it has to do them:

- **The game's program ended before it opened a window:** call `engine.stop()`. Otherwise the engine waits ten minutes for a game.
- **`Ended(Some(reason))`:** the engine stopped unexpectedly, and the game has lost its screen. Many games end then, but some hang
  in the graphics driver (seen with `glxgears`). End the game as you do it when it hangs.
- **The app was closed or crashed:** engine and game go on. After its restart the app calls `Engine::join(folder)` and gets
  `Ready`, `Wished`, `Screens` and `View` again. Several programs may be connected at the same time.

## Options

| Field | Meaning |
|---|---|
| `folder` | private folder for this one start, it must exist. The socket, the start file and `engine.log` lie in it |
| `class` | class (app id) of our window. The app's KWin script finds the game by it, so give the one that the app made from its key |
| `title` | None: always the title of the game's own window |
| `window` | None: the app starts the game. Otherwise the number of a window that is open already, see "A game that already runs" |
| `wish` | how the player wants the picture, see below |
| `keys` | keys during the game, see below |
| `screen` | how big the game believes its screen is. None at the first start, then what `Event::Screen` said for this game |
| `turns` | only with `window`: true if `Event::Turns` came for this game before |
| `program` | where `shiocore-screen` is. None: beside the app's own program, then in `PATH` |
| `card` | the graphics card that makes the picture bigger: its `id` from `shiocore::cards()`. None, or a card that is not there any more: the one that the desktop uses. **Never tried with two real cards**, see "For the settings page" |
| `driver` | more settings for the graphics driver of the engine |
| `token` | the desktop's permission to come to the front (`XDG_ACTIVATION_TOKEN`), if the app has one. **Not tested** at the start, but the same way was tested with `front` |

## The wish

`Wish` is everything that the player chooses. The app saves it for each game (it is plain JSON, missing fields get their default)
and sends a new one at any time with `engine.wish(&wish)`. It works with the next picture.

| Field | Default | Meaning |
|---|---|---|
| `on` | false | off: the game's own picture, dot for dot, in a window as big as the game |
| `filter` | "Automatic": CuNNy 4x24 + Lanczos | a list of steps and how the picture is fitted at the end |
| `sharpness` | 0 | 0 to 1, sharpens at the very end |
| `full_screen` | true | otherwise a window. Counts only while `on` is true |
| `window` | `Auto` | size as a window: `Auto`, `Times(1.5)` or `Wide(1600)`. The height follows from the game |
| `fill` | `Keep` | `Keep`: black edges. `WholeSteps`: 1, 2, 3 times. `Stretch`: fills everything |
| `place` | middle | one of nine places when there is room left |
| `screen` | None | which of the desktop's screens, by its name from `Event::Screens` |
| `cut` | nothing | dots of the game's picture that are cut off, for example an old menu bar |
| `mouse` | `Auto` | what the mouse does while the game hides its pointer. `Auto`: the engine finds out whether the game turns its view. `Pointer`: it is always a pointer. `View`: it always turns the view. Only for a picture above a running game |
| `pointer` | as the desktop | its size, smooth or hard edges, hide it after so many seconds |
| `lighter` | true | a lighter filter takes over while the picture moves too fast for the chosen one |
| `most` | None | never more pictures a second than this. The game is slowed down too |
| `awake` | true | the desktop does not turn the screen off while the picture is big and the game is in front |

**Filters.** `Filter::model(Model::Cunny4x24)` for one trained model, `Filter::fit(Fit::Lanczos)` for a plain one, or own steps:
`Bigger(model)`, `Sharper`, `ThinnerLines`, `LessNoise`, `SmoothColours`, `Colours`, `Television`. `Model::ALL` lists the models,
lightest first, `name()` is their name for people. The seven that the app shows: the six models and `Fit::Lanczos`. `Fit::Fsr`
(3D games) and `Fit::Dots` (games made of big dots) came with "for games in general". `Fit::Fsr` without a trained model always has
both of AMD's parts, bigger and then sharper (strength 0.87, as in Magpie); `sharpness` goes on from there. Whoever pulls at a corner of a
window of their own takes `sizes::pulled_corner`: then nothing jumps between the two sides.

**"Automatic" is `Filter::default()`**, the one that a wish has if you don't touch it. It is CuNNy 4x24 with `auto: true`, which means that nobody
chose it by hand. Then the engine takes the next lighter model while the picture gets at most 1.1 times bigger, and none at all when nothing
gets bigger. In the first case nobody could tell the two pictures apart, and the graphics card has half of the work. In the second one the
game's own picture is the best there is (`FINDINGS.md`, part 24). A filter from `Filter::model`,
`Filter::fit` or your own steps has `auto: false` and always stays. `filter.enough_for(times)` says what works at which size, for example
for the time that a page shows. `Speed::model` tells which model drew the last picture. There is no `Event::Lighter` for it, because nothing is wrong.

**The game's own full screen.** If the player uses the game's own key or menu for it while `on` is true, our window follows and
the app hears a new `Wished`. While `on` is false and the game is in full screen, our window is too, without any trained model.

**A game that stretches its picture by itself.** Many games draw a small picture and stretch it over the whole screen in a simple way. The
engine finds out how, calculates that back, and gives the true picture to the filter (`shiocore::find`, `shiocore::stretch`). It takes less
than a second of a picture with enough detail. Nothing has to be done for it. `View::made_from` says the size that the game
really draws. `None`: it does not stretch its picture, or there is too little to see yet, for example a page with nothing but a few lines.
Where the game writes its text over the stretched picture, dot for dot, these dots stay as they are.

## Events

| Event | When, and what to do |
|---|---|
| `Ready { environment }` | taken by `start` and `join`, you see it in `engine.environment()` |
| `View(View)` | at the start and whenever any of it changes |
| `Wished(Wish)` | the player changed something in our window: a key, pulling at the corner, the game's own full screen. **Save it** |
| `Screens(Vec<Monitor>)` | the desktop's screens, for the settings |
| `Screen(Option<(u32, u32)>)` | the best size of the game's screen for its **next** start. **Save it** and give it as `Options::screen` |
| `Turns` | only over a game that ran already: it turns its view while a button is held, and for that it needs the real mouse. The engine learns that from the first turn, which is lost. **Save it** for this game and give it as `Options::turns`, then the first turn after the next start is right too. It comes once, after three such turns |
| `Key(String)` | one of `Keys::others` was pressed |
| `Lighter(Option<String>)` | another filter works than the wished one, with a plain reason. None: the wished one works again |
| `Speed(Speed)` | once a second after `engine.speed(true)`: pictures, times, and the model that works |
| `Edge(bool)` | the pointer came to the upper edge of the big picture, or left it. For a bar of the app that stays out of the way until somebody looks for it |
| `Ended(Option<String>)` | the last one. None: as it should be. Otherwise a plain English sentence |

## Where the picture is

A Wayland window does not know its own place on the desktop. So `View::place` is the place of the game's picture **inside our
window**, without its frame and without black edges, in dots of the screen. On KDE the app's KWin script knows where the inside of
our window begins (`clientGeometry` of the window with our class).

- `view.on_desktop(corner)`: give it that corner, and you get the place of the game's picture on the desktop: x, y, width, height.
- `view.into_game(x, y)`: from a point inside our window, in dots of the desktop, to a dot of the game's own window.
- `view.out_of_game(x, y)`: the way back.
- `view.scale`: dots of the screen for one dot of the desktop (1.5 when the desktop is set to 150 %).
- `view.own` and `view.cut`: the game's own picture and what was cut off.
- `view.made_from`: the size in which the game draws that picture, if it stretched it by itself. `view.drawn()` is that, or `own`.
- `view.times()`: how many times bigger the picture is than what the game draws.
- `view.screen`: the name of the desktop's screen where our window is, as in `Event::Screens`.
- `view.held`: the game holds the whole screen for itself, so our picture is not `open` until it gives the screen back. Only on Windows, see there.

In full screen our window begins at the corner of its screen, so nothing has to be added except the place of that screen.

## Keys

`Keys { on, full_screen, others }`, written like `"Super+U"`. They work while the game is in front, and the game does not get them.
`on` and `full_screen` are done by the engine itself, the app only hears `Wished`. `others` come as `Event::Key`. None are set by
default. A key that the desktop uses never reaches us, so the app should ask the desktop first (free on the computer of the tests: Super+U,
Super+F, Super+Shift+B, Super+Shift+P).

On KDE an app can have keys that work everywhere. Other desktops with Wayland give their keys only to the window in front, and that is ours. So
put all of your keys into `others` there. `Engine::keys` changes them while the game runs. Shiomi does it like that (`engines.rs`, `keys_inside`).

## Copy and paste

It works in both directions, for text: from the desktop into the game and from the game to the desktop, as with any other window.
Nothing has to be done for it. The game can only read the clipboard while it is in front. The second clipboard of the middle mouse
button and dragging files into the game do not work.

## The size of the game's screen

Every game gets a screen of 1600×1000 at its first start. Almost all games keep their own size there. The engine then looks at the
game and tells with `Event::Screen` if another size is better. The answer is for the next start, a running game is left alone.

| What the engine sees | Its answer |
|---|---|
| the game fills its screen and stretched its picture itself | the true size of the picture, for example 1280×720 for WHITE ALBUM2 |
| it fills its screen and had to make its picture smaller | the next bigger usual size, for example 1920×1080 for ネコぱら vol.4 |
| it fills every screen without stretching, as 3D games do | the player's own screen |
| its window reaches from edge to edge | a bigger screen, for example 1920×1200 for one novel made with Artemis |
| anything else | nothing, 1600×1000 is right |

The first two need three different still pictures that agree, so the answer comes after a few minutes of playing.

## Pictures

- `engine.picture(false)`: the game's own picture, not enlarged, without the pointer, as RGBA. For cards and for reading text.
- `engine.picture(true)`: as it stands in our window, after the filter.

It takes a few milliseconds and waits for the graphics card, so do not call it on the thread that draws the app. It works without
a permission from the desktop, and also while our window is covered.

## For the settings page

- `shiocore::cards(None)` lists the graphics cards that a driver here can draw with: `id` for `Options::card`, `name`, and `automatic` for the
  one that the desktop uses. Mostly it is one, then there is nothing to choose. A few hundredths of a second, or longer when a card
  sleeps. **What was tested:** the computer of the tests has one card. Each driver that is installed here (NVIDIA's, and Mesa's for the processor) was
  chosen, and the engine used it, also when the game's X server uses another one. Two real cards were never tried.
- `shiocore::measure(None, card)` tries every filter on that card and says how many milliseconds each one needs (None: it does not work). It
  takes about a second, the very first time some more, because the driver has to translate the filters once. The numbers belong to one
  card and one version of the engine, so measure again when either changes. If your program ends meanwhile, the measuring ends too.
  Measuring once before the first game has a second use: the graphics driver then has every filter ready. Otherwise the very first game
  shows its picture for one or two seconds without the trained filter.
- The driver keeps its prepared filters in the player's home folder (`~/.cache/nvidia`, `~/.cache/mesa_shader_cache`). The engine must be
  able to write there, so do not start it behind the wall of the game. Without that folder NVIDIA's driver prepares each filter twice, and
  the engine stands still for up to two seconds at every start. Clicks come late then (seen in our test containers on 29 December).
- `shiocore::enlarge(None, &picture, (w, h), &filter, sharpness)` enlarges one saved picture, exactly as the engine does it during
  a game. For a preview. It takes about 0.25 seconds, so use a thread.

## Other orders

`close()` asks the game to close, as the X of its window does, so the game can ask "Quit?" first. `stop()` ends the engine and the
game's screen at once. `minimise()` makes our window small. `front(token)` brings it to the front, also when it was made small. It
needs a permission from the desktop (an activation token, which a program gets for a click into its own window), otherwise nothing
happens. `keys(&keys)` changes the keys.

## A game that already runs

```rust
let all = shiocore::windows(None)?;                          // the one in front first, a few milliseconds
let game = all.iter().find(|window| window.front).context("no game is in front")?;
let options = Options { folder, class: game.class.clone(), window: Some(game.window), wish, ..Options::default() };
let (engine, events) = Engine::start(&options)?;
```

`windows()` lists every window that can be enlarged, with its title, class, size, process and the file of its program (for Windows
programs the full path of the .exe outside of Wine, if it can be found). `front(None)` tells which one is in front, now and after
every change, without any work in between: for a key that means "the game in front", and for games that get big by themselves.
Programs with a Wayland window of their own are in neither of them, and neither are the windows of the program that asks.

Most of this document is true here too. What is different:

- **Nothing changes for the game.** It keeps its window, its keyboard and the desktop's X server. `environment()` and `display()`
  are empty. `stop()` only takes our picture away. If our program crashes, the game goes on.
- **A new engine takes over by itself** if the old one breaks (new since the package). The library starts it, with the same game and
  the last wish. The big picture is away for less than half a second, and the app sees no `Ended`: it only hears `Wished`, `Screens` and
  `View` once more. That happens at most 6 times in 10 minutes, then `Ended(Some(…))` says why. **Keep the `Engine` as long as the game runs:**
  the library stops doing that when it is dropped. What the broken engine wrote is kept in `engine-before.log`.
- **Keys are the app's business.** `Options::keys` does nothing, because our picture never has the keyboard. The app asks the
  desktop for its keys (Shiomi: `crates/shiomi/src/keys.rs`, over KDE's `kglobalaccel`) and changes the wish itself.
- **Places.** Our surface always covers the whole screen, also in window mode, where it is see-through around the picture. So
  `view.window` is as big as the screen, and `view.place` counts from the corner of the screen `view.screen`.
- **In window mode** our picture has a bar of its own with the title, "small", "full screen" and the X. It can be moved and pulled
  bigger. The game's real window lies hidden under it.
- **Which windows belong to the game:** all with the same class, and their boxes. Everything that plain umu or Lutris starts has the
  class `steam_app_default`, and so there a program from another folder is a stranger, for example a tool that reads the game's
  text.
- **Other windows** come above our picture when the player goes to them, as always. Layer windows on the `overlay` layer stay above
  it, whichever program they belong to, and those of the app itself (the program that started the engine) on every layer. KDE's
  loudness display does too. A panel of the desktop is below it in full screen.
- **`front("")`** brings the game to the front. No permission is needed.
- **The end:** 5 seconds after the game's last window. And 10 seconds after the last app left the socket, because nobody could
  switch the picture off any more. A restarted app can come back in that time with `join`.
- **`Screen(size)` never comes**, the game has the desktop's screen.
- **`most` only limits what we draw.** The game itself goes on at its own speed, because the desktop tells it when to draw.

**On which desktops.** On KDE Plasma 6.5 or newer a small script in KWin keeps our picture right above the game. The script is loaded when the
engine starts and is gone when it ends. Our picture stays there while another program is in front. On GNOME and on most desktops without Wayland (not Cinnamon) it stays too:
the engine puts it right above the game then, below that program. Only if the program would still be hidden (i3 puts windows side by side) it goes away. On all
other desktops our picture lies above all windows, so it goes away while another program is in front. The engine finds out by itself what is there (`above/desk.rs`):

| Desktop | Our picture is | Who tells us about the mouse |
|---|---|---|
| Wayland with layers: KDE, Sway, labwc, Hyprland, Wayfire, niri, COSMIC | a layer over everything (wlr-layer-shell) | the desktop, over Wayland |
| Wayland without layers: GNOME | a window of Xwayland that looks after itself. It has holes for the mouse where the game's windows are | the X server. The engine holds the mice while they are over the picture (`above/mice.rs`) |
| no Wayland: Xfce, MATE, Cinnamon, i3, Openbox … | such a window too | the same, and the engine draws the pointer (`above/arrow.rs`) |

All of them were tried hidden, with test programs for Windows: clicks, quick clicks, wheel, right button, dragging, keys, menus, question boxes, a 3D view, switching off.
An older Plasma was only tried with a faked version number. **A program for Linux** (not Wine) gets the second way on every Wayland desktop without KWin's
script. Only niri cannot do that: behind it nobody knows where the windows are, so there the engine ends at once with a plain reason, and such a program needs
our own small screen. In the second and third way the picture is always drawn by the graphics card that the desktop uses, and `Wish::pointer` does nothing on GNOME. `SHIOCORE_AS_WINDOW=1` in the engine's environment takes the second way also where layers are
there, for tests.

**How the mouse gets into the game.** The engine chooses by itself, and nothing of it can be seen:

- **A game for Windows** (Wine, Proton): our picture gets the mouse and passes everything on. That is exact, and right for nearly every
  one. Some 3D games read the raw mouse as long as a button is held, and those get the real mouse.
- **A program for Linux** gets the real mouse on KDE. Many of them hear no buttons that another program sends them (SDL 3, GTK 3), and
  one that turns a 3D view must never lose its mouse to us, because that ends the desktop's X server (`FINDINGS.md`, part 23).
- **On the other desktops** such a program gets a second pointer of the X server that only we move and press (`above/second.rs`, `FINDINGS.md`, part 25). It is
  only there while the mouse is over our picture. If the engine is killed, a little helper of it (`shiocore-screen tidy`) takes that pointer away.
- How the real mouse gets there: in full screen, for the usual sizes, an invisible window makes its way shorter. In every other case the
  script in KWin moves the game's own window under our picture along with the mouse, so that the right dot of the game always lies
  under the pointer. **A program that watches the game's window hears of every one of these moves.** It should ignore new places as
  long as our picture is there (`View::on`). The window is at home again before the picture goes away, and soon after it when our program
  is killed.
- **3D games that turn their view** without a held button hide the pointer and hold it, or put it back again and again. The engine sees that
  and lets the mouse straight into the game's own window as long as it lasts. Then every step counts in full.
- A game that is in full screen by itself, with our picture exactly on it: the mouse goes straight through.

What does not work in this way:

- **3D games for Windows** that read the raw mouse without holding the pointer need `Wish::mouse` set to `View`. One kind does not turn its
  view as long as its picture has an unusual size or is in a window: a game that *shows* its pointer, holds it in its window all the time,
  and reads the raw mouse while a button is held. In full screen with a usual size it works.
- **`Wish::pointer`** (its size, and hiding it after some seconds) does nothing for programs for Linux, because the desktop shows the
  pointer of the program itself.
- **The first click** into a program with SDL 3 only brings it to the front. SDL 3 does that by itself, also without us.
- On a desktop set to 125 % or 150 % KDE itself makes the windows of the X server bigger first. The result is right, but less sharp.
- **Tried with small programs** made with SDL 1.2, 2 and 3, GTK 3 and 4, Qt 6, GLFW and Electron: every click, the wheel, keys, dragging, in full
  screen and in our window. That was on KDE. On GNOME, Sway, Hyprland, labwc, Wayfire, COSMIC and Xfce it was SDL 2, SDL 3, GTK 3 and a 3D game that puts its pointer
  back: movements, clicks, the wheel, keys and the turning view.
- **Never tried:** a touch screen or a pen on our picture, and more than one real 3D game. That one was Luanti 5.18.1, its version for Linux and
  the one for Windows. The other 3D ways were tested with programs of our own.

## On Windows

(New since the package.) The same library, and an engine of its own: `shiocore-windows.exe`. `shiocore::PROGRAM` is the name of the right one. The app calls the same
functions and hears the same events. What is different:

- **There is only the second way:** a game that already runs. Every start needs `Options::window`. `shiocore::OWN_SCREEN` says it in code: true where a game can have a small screen of its own.
- **Keys:** here the engine takes care of `Options::keys` and `engine.keys()` itself. They only count while the game is in front, and the game does not get them. The app
  hears `Wished` for "on" and "full screen", and `Key` for `others`. A key for "the game in front" before any engine runs is still the app's business.
- **`Engine::start` says no with a sentence for the player** in two cases: "This game runs as administrator, and Windows lets nobody else reach it. Start it as an ordinary
  program, or start this one as administrator too." and "This needs Windows 10 of May 2020 (version 2004) or a newer one."
- **`minimise()` and `close()`** speak to the game's own window. A small game has no picture, and our picture is away meanwhile.
- **`view.place` and `view.window`** count from the corner of the screen `view.screen`, as in the second way on Linux.
- **A desktop with 125 % or more:** Windows makes old games bigger before anybody gets their picture. The engine takes that back, and `view.made_from` says the game's own size.
- **The screen stays on** while the picture is big and the game is in front, if the wish says so (`Wish::awake`).
- **A game can take the whole screen for itself** (an old kind of full screen). Windows shows nothing else then, so our picture steps aside and the mouse is not touched. `view.held` is true and `view.open` false for as long. The app
  should tell the player to choose "window" in the game's own options. Our picture comes back by itself. A window that is only as big as the screen, as nearly all games make it, is no such case.
- **A program that turns its view with the mouse** is found by the engine itself. `Event::Turns` never comes, and nothing has to be saved.
- **The end:** 0.2 seconds after the game's program is gone.

Tested in a Windows 11 without a real graphics card, with test programs and with six visual novels. `WINDOWS.md` has the details.

## Without the library

One line of JSON for each message, over the socket `FOLDER/socket`. Start `shiocore-screen inside FOLDER` after writing
`FOLDER/start.json` (an `Options`). The first message is `{"ready":{"environment":{"DISPLAY":":6",…}}}`. Orders are for example
`{"wish":{"on":true}}`, `{"picture":{"shown":false,"file":"a"}}` (the dots come as a file in the folder), `"close"`, `"stop"`,
`{"speed":true}`, `"report"`. Unknown messages and missing fields are ignored on both sides, so older and newer versions understand
each other.

**Read all the time.** Whoever does not read is dropped after some hundred messages, because the engine never waits for anybody: the
game must not stop when the app hangs. It can connect again at once. The library reads in a thread of its own, so nothing is needed
there.

## What must be installed

`Xwayland` (tested with 26.1.0) and a graphics driver with OpenGL ES 3.1 and EGL for Wayland. For Japanese typing
fcitx5 and `busctl` (part of systemd). Without fcitx5 everything else works. For games that already run also an X server with XInput 2.2, XFixes, Composite and
Present, which every one since 2013 has. On KDE `busctl` again, which talks to KWin. On GNOME `gnome-session-inhibit` (part of GNOME), or the screen may turn off
while nobody touches anything.

**A small screen of its own needs a desktop with Wayland.** `shiocore::has_own_screens()` says whether that is so right now. Without it
`Engine::start` without a window says no with a sentence, so ask before you offer it. `shiocore::OWN_SCREEN` only says whether the system
could have it at all.

It was tried on KDE, Sway, labwc, Hyprland, Wayfire, niri, COSMIC and GNOME: mouse, wheel, keys, menus, a question box, full screen, window, off and on
again. Not every desktop gives our window the size of `Wish::window`. Where windows stand side by side the desktop decides, and the
picture fits inside. `view.place` is right in every case.

## What is different from the first plan, and why

| First plan | Now | Reason |
|---|---|---|
| names `upscale` and `shiorin-screen` | `shiocore` and `shiocore-screen` | the name ShioCore came later |
| `Filter`: Auto or one of a list | a list of steps, the default is CuNNy 4x24 with `auto: true` | people can put filters of their own together, as in Magpie. "Auto" is `Filter::default()` |
| `size: Option<(u32, u32)>` | `window: WindowSize` with one number | the height always follows from the game's shape |
| `display()` | `environment()`, and `display()` alone | typing Japanese needs `XMODIFIERS`, and programs of Linux need more |
| `Slower(String)` | `Lighter(Option<String>)` | the app must also hear when the wished filter works again |
| `View::place` on the desktop | inside our window | a Wayland window cannot know where it is |
| nothing | `Screen(size)` and `Options::screen` | the program finds and remembers the size of the game's screen |
| nothing | `Key`, `Screens`, `Speed`, `Edge`, `measure`, `enlarge`, `minimise`, `front` | needed for Magpie's options and for the bar over the game |
| nothing | `Turns` and `Options::turns` | otherwise the first turn of some 3D games is lost after each start |
| nothing | `Options::card`, `cards()` | for computers with two cards, although that could not be tested here |
| nothing | `View::made_from`, `drawn()`, `times()` | a game in its own full screen gets sharper too, and the app wants to say from which size |
| "way B later for others" | `Options::window`, `windows()`, `front()` | as in Magpie: a key in a game that already runs |
