# What the proofs and the tests showed

Parts 1 to 10 and 14 are about the throw-away proofs, before anything was built. Parts 11 to 13, 15 and 16 are about ShioCore and
Shiomi themselves and correct some of the older numbers.

Tested on 25 December 2026 on one laptop (KWin 6.8.4, RTX 4070 Laptop, driver 620.85.02), on a hidden screen, with a throw-away
program. The test tools that are named here (`engine/…`, `glass/…`, `~/vn-test/…`) are not in this repository. Some games are only named
by the program they were made with (Artemis, System 4, KiriKiri). **Tested** = seen running. **Read** = found in source
code. **Not tested** is said plainly.

The proof is the first of two ways: our own small Wayland server (Smithay 0.7.1) with its own Xwayland, shown in one ordinary
window. The game is started with our `DISPLAY`.

## 1. Picture on NVIDIA: works

- ネコぱら After (Direct3D 9) and WHITE ALBUM2 show the right picture, in a window and in full screen. WHITE ALBUM2 is black
  in gamescope and right here.
- The app's start code and wall needed no change. The app finds our window by its class at once.
- Explicit sync works through `/dev/dri/renderD128`. No failed picture was seen in the log. Flicker: 59 pictures of the
  hidden screen in 16 seconds (WHITE ALBUM2 Special Contents, window and full screen) differ by at most 0.2 of 255 in
  brightness. That is only about four pictures a second, so a very short flicker could be missed.
- If a filter cannot be loaded, the plain picture must be shown. The proof first stayed black in that case.

## 2. Pointer: exact

- Test program with a grid, 120 points each at 1280x720, 1366x800, 1600x1000, 1000x900, 800x451 and in full screen with
  black edges: no wrong dot, at most half a game dot off.
- Wheel, right button, dragging and letting go outside the window: right, no stuck button. Held pointer (`ClipCursor`): right.

## 3. Several windows: works, after one repair

- Tested with the grid program: "Quit?" box, file window, name window, menu bar, pop-up menu, full screen and back.
- Tested with WHITE ALBUM2: its extra windows and its own question at the end.
- **Repair needed in Smithay 0.7.1.** After a dialog closed, the keyboard did not reach the game until the next click.
  Reason (read in Wine's `window.c` and `event.c`, then tested): Wine follows the property `_NET_ACTIVE_WINDOW`. Smithay
  0.7.1 writes the window that *loses* the focus into it, and drops Wine's own request to become active. The newer Smithay
  in git has both parts right, but it is not released. The proof uses 0.7.1 with these two places changed (MIT licence).
- Dialogs must always stay above their own window. That is our job.
- How big the game's screen must be: see part 7.
- Our dialogs have no title and no frame, because nobody draws them. To decide.
- **Not tested:** a settings program that is its own file. I tried Fate's, but the start code took the game beside it.

## 4. CuNNy on the graphics card: works

The files are read unchanged and translated while loading (HLSL to OpenGL ES 3.1). Time for one picture, 1280x730 to
1894x1080, with Lanczos for the last step, middle of 25:

| Filter | Time | First load |
|---|---|---|
| Lanczos alone | 0.5 ms | |
| veryfast / faster / fast | 6.1 / 3.5 / 1.9 ms (*) | |
| 3x12 | 2.3 ms | 0.11 s |
| 4x12 | 2.3 ms | 0.09 s |
| 4x16 | 2.9 ms | 0.12 s |
| 4x24 | 4.9 ms | 0.22 s |
| 4x32 | 14.9 ms | 0.33 s |
| 8x32 | 27.3 ms | 0.41 s |

(*) The first ones ran while the card was still in its saving mode, so they look slower than they are. A picture at 60 Hz has
16.7 ms: up to 4x24 is safe on this card, 4x32 is at the limit, 8x32 is only for still pictures.

- Memory of the proof with 4x16 and WHITE ALBUM2: 65 MB, its Xwayland 116 MB.
- A really still picture (grid program): 0.0 % processor, no picture drawn.
- A film at 60 Hz (the grid program redraws all the time, 1280x730 to full screen), 5 seconds each. Counted is what we drew,
  not what the screen showed:

  | Filter | New pictures of the game | Drawn by us | Graphics card |
  |---|---|---|---|
  | Lanczos | 303 | 302 | 17 W |
  | 4x16 | 301 | 301 | 34 W |
  | 4x24 | 303 | 303 | 51 W |
  | 4x32 | 291 | 291, and the game itself got slower | 63 W, 96 % busy |

  Our program needs 5 to 6 % of one processor core for it.
- Mesa's software driver: Lanczos, fast and 4x16 load and give the same picture as NVIDIA (at most 5 of 255 steps away).
  Tested with a saved picture, not with a game. For AMD and Intel see part 17.
- How it looks (always the same picture of a game, not in this repository because it belongs to its maker): Lanczos is clearer than linear. CuNNy draws
  lines and letters clearly sharper than Lanczos. I see almost no difference between 4x16 and 8x32.
- Some games send a new picture 60 times a second although nothing changed (ネコぱら After). We have to compare the pictures
  ourselves, otherwise a still picture costs work.

## 5. Japanese typing: works, with two conditions

Tested with an own fcitx5 and mozc and the grid program's name window: text, list of suggestions at the right place, choosing.

1. The game must get `XMODIFIERS=@im=fcitx`. Today the app drops it: it is missing in `ALLOWED_ENV` (`crates/play/src/setup.rs`).
   Tested with a copy of `crates/play` that has this one line more. Without it nothing arrives at all.
2. Our program must tell fcitx5 about our X server, with the D-Bus call `OpenX11Connection(":9")`. Tested by hand.

Only fcitx5 was tested. IBus was not.

## 6. The app's box and the close button: works

- A layer-shell box on the `overlay` layer (the app uses this one) stays above our window, also in full screen. Clicks on it do
  not reach the game, clicks beside it do, the keyboard stays with the game. On the layer `top` KWin hides it under full
  screen. Tested with a stand-in, not with the app itself.
- The close button of our window brings the game's own question (WHITE ALBUM2: "ゲームを終了します。よろしいですか？").

## 7. The real games

"Right" means: the title screen or first pages show correctly and the game ended when asked. Mouse clicks were tried in
ネコぱら After, WHITE ALBUM2 and its Special Contents only. Nobody has played these games for long.

| Game | On a tight screen | On 1600x1000 | Picture |
|---|---|---|---|
| WHITE ALBUM2 | goes to full screen, no menu bar | not tried | right, also the story and the end question |
| WHITE ALBUM2 Special Contents | not tried | 1280x739 | right |
| ネコぱら After | full screen by itself (1280x720 screen) | not tried | right |
| ネコぱら vol.1 | 1280x720 | 1280x720 | right |
| ネコぱら vol.2 | not tried | 1280x739 | right |
| ネコぱら vol.4 | not tried | full screen by itself, fills 1600x1000 | right, but should get a smaller screen |
| System 4 game | goes to full screen, no menu bar | 1280x739 | right |
| first Artemis novel | shrinks to 1600x882 | not tried | first pages right |
| 装甲悪鬼村正 | shrinks to 1024x567 | 1024x576 | first pages right |
| Fate/stay night [Realta Nua] | 1284x982 | not tried | right, 4:3 |
| older KiriKiri novel | 1247x722 | 1247x722 | right only with `PROTON_NO_D7VK=1`. Without it black, with and without us |

- **Size of the game's screen.** It must hold the picture and a Windows frame (title, edges, menu bar). If not, Wine calls the
  window full screen, or the game shrinks itself. 1600x1000 was good for the games with 1280 or 1024 dots. Games that go to
  full screen by themselves need a small one like 1280x720. So the size has to be found and remembered for each game.
- On a bigger screen a pop-up menu can hang out of the picture. We have to draw it moved, and move the pointer with it.
- WHITE ALBUM2 stays black for about 20 seconds at the start. That is the game's own start logo.
- Ctrl held down arrives (tested with the grid program). WHITE ALBUM2 did not skip unread text with it.
- 20 switches of filter, on/off and full screen in a running game: no crash, a button of the game worked right after.

## 8. Known gaps of the proof, to solve in the real program

- The inner keyboard is always the US layout. The real program must take the layout of the desktop.
- The new picture must be compared with the last one, for games that send 60 equal pictures a second.
- The added delay was not measured. A lost pointer device, a killed app and a changed desktop screen were not tested.
- AMD was not tested. What could be tried later without such a card stands in part 17.

## 9. Enlarging a game that already runs (like Magpie)

Tested on the hidden screen's normal desktop, with a small X program (`proof/other.c`) beside the game.

- **Picture:** can be read through X Composite, no permission needed. Here it still went through the processor. The direct way
  to the graphics card was not tried.
- **Mouse and keys:** sent to the game's window with `XSendEvent`. Wine takes them. In the grid program the click was exact and
  a key arrived. In ネコぱら vol.1 a click opened CONFIG and Escape went back. The game was not the active window.
- `XTest` instead makes KDE ask "Remote Control". So it must not be used.
- This was the first try. Part 14 shows the way that was chosen, and what was tested with it.
- Works only for X11 windows. All games started through Wine or Proton in the normal way are such windows.

## 10. More filters

Five real game pictures (1280 dots wide) were shrunk to half in two ways, enlarged by each filter, and compared with the original
(`proof/quality.py`). PSNR and SSIM: higher is better. Time: 4x16 and others from part 4. (~) is a rough time from ffmpeg.

| Filter | PSNR | SSIM | Time for 1280x720 |
|---|---|---|---|
| ArtCNN C4F32 | 31.11 | 0.9588 | ~22 ms |
| CuNNy 8x32 | 30.72 | 0.9629 | 27 ms |
| ArtCNN C4F16 | 30.65 | 0.9546 | ~4 ms |
| CuNNy 4x32 | 30.46 | 0.9607 | 15 ms |
| Anime4K UL | 30.36 | 0.9546 | ~7 ms |
| CuNNy 4x24 | 30.34 | 0.9593 | 4.9 ms |
| Anime4K VL | 30.32 | 0.9518 | ~5 ms |
| CuNNy 4x16 | 30.10 | 0.9557 | 2.9 ms |
| CuNNy fast | 29.35 | 0.9472 | 1.9 ms |
| Lanczos | 28.71 | 0.9188 | 0.5 ms |
| linear | 26.53 | 0.8842 | 0.04 ms |

- ArtCNN's lead comes mostly from the Fate picture, which is soft in the original. On the other four CuNNy 8x32 is as good or
  better. CuNNy ran with 8 bits per colour, ArtCNN with 16, which helps ArtCNN a little.
- Found on the internet but not used: newer models are mostly for whole films or single pictures and far too slow.

## 11. The same games with and without ShioCore

Every game twice, started by the app's own start code, with the same steps: title, settings page, back, the X of the window, and
"no" in the question. The numbers say how much of the picture changed at each step, with / without ShioCore. The script is
`~/vn-test/upscaler/engine/both.py`.

| Game | Own picture | Settings | Back | X of the window | "No" |
|---|---|---|---|---|---|
| ネコぱら vol.1 | 1280x720 | 75 / 75 % | 75 / 75 % | question, 97 / 97 % | 0 / 0 % |
| ネコぱら vol.2 | 1280x739 | 69 / 69 % | 69 / 69 % | question, 94 / 94 % | 0 / 0 % |
| ネコぱら vol.4 | 1920x1080 | 77 / 78 % | 77 / 77 % | question, 98 / 98 % | 0 / 0 % |
| ネコぱら After | 1920x1080 | 72 / 72 % | 72 / 72 % | question, 98 / 98 % | 0 / 0 % |
| Fate/stay night | 1284x982 | 96 / 97 % | 0 / 0 % (1) | question, 5 / 5 % | 0 / 0 % |
| WHITE ALBUM2 | 1280x720 (2) | 95 / 95 % | (1) | question, 3 / 2 % | 0 / 0 % |
| WA2 Special Contents | 1280x739 | 84 / 83 % | 84 / 83 % | question, 2 / 4 % | 0 / 1 % (3) |
| 装甲悪鬼村正 | 1024x576 | 93 / 92 % | 0 / 0 % (1) | question, 79 / 77 % | 0 / 0 % |
| second Artemis novel | 1600x900 | 94 / 94 % | 93 / 93 % | ends at once, both | |
| first Artemis novel | 1600x882 | 91 / 91 % | 91 / 91 % | ends at once, both | |
| System 4 game | 1280x739 | a menu, 3 / 4 % | 2 / 1 % | question, 3 / 4 % | 38 / 38 % (4) |
| older KiriKiri novel | 1284x743 | a menu, 0 / 1 % | 0 / 0 % | question, 9 / 9 % | 0 / 0 % |

(1) A right click does not leave the settings page of this game, with and without us. (2) Without ShioCore it was in its own full
screen (1920x1080), with ShioCore in a window. (3) Tested a second time, because my first click came too early while the game was
still starting. (4) Its title screen moves.

So no game behaves differently in ShioCore. Nobody has played one of them for long.

**Once more at the end.** After the last repair of this way (the message about the keyboard, part 13) six games were played again in
ShioCore, this time with clicks as slow as those of a hand: WHITE ALBUM2 Special Contents, 装甲悪鬼村正, the second Artemis novel, ネコぱら vol.2, the System 4
game and Fate/stay night. All six are right. With the button of the game itself, or a slower click, 装甲悪鬼村正 and Fate also leave their settings
page (92 and 96 %). The title of the System 4 game changes by itself, by 3 % each second and sometimes by much more, so for this game the
windows were counted instead: its menu opens and closes, the question opens, and "no" closes it (`engine/moving.py`).

## 12. Numbers of the engine itself

Release build, 25 December 2026. How to repeat them stands in `HANDOVER.md`, part 1.

**Quality** as in part 10, but with the engine's own filters. The older numbers of ArtCNN were a little too good: it ran with 16
bits for each colour in another program there.

| Filter | PSNR | SSIM | Whole picture | One new line of text |
|---|---|---|---|---|
| CuNNy 8x32 | 30.72 | 0.9629 | 23.4 ms | 3.1 ms |
| ArtCNN C4F32 | 30.92 | 0.9601 | 23.7 ms | 4.3 ms |
| **CuNNy 4x24** (default) | 30.34 | 0.9593 | 5.6 ms | 0.9 ms |
| ArtCNN C4F16 | 30.48 | 0.9559 | 4.4 ms | 1.2 ms |
| CuNNy 4x16 | 30.10 | 0.9557 | 2.8 ms | 0.7 ms |
| CuNNy fast | 29.35 | 0.9472 | 0.9 ms | 0.5 ms |
| Lanczos | 28.71 | 0.9188 | 0.15 ms | 0.15 ms |
| FSR 1 | 28.28 | 0.9176 | 0.12 ms | |
| Dots | 25.68 | 0.8886 | 0.04 ms | |
| linear | 26.53 | 0.8842 | 0.04 ms | |

FSR 1 and Dots are for 3D games and games made of big dots. This table only has drawings, so it says nothing against them.
Only the changed part of a picture is calculated again. That is why a new line of text costs so little.

**Two filters are slower while the card saves power.** `shiocore-screen check` also measured 34.6 ms for C4F32 and 37.4 ms for 8x32,
when the card had just been idle. Both are for still pictures anyway, and a film steps back to a lighter filter after 0.8 seconds.

**The filters are faster on NVIDIA now** (26 December 2026, tried in a copy first, then built; part 20 has the numbers of the program itself).
The trained filters are long rows of
"result += table * input". When each of these sums is written out column by column, NVIDIA's driver makes a quicker program out of it.
Magpie does it like this (its pull request 1049). Both ways in turns, the middle of six rounds, 1280×720 to 1920×1080, with the card
at full speed (that is why the numbers are lower than in the table above):

| Filter | Now | Written out | Biggest difference in five game pictures |
|---|---|---|---|
| CuNNy 8x32 | 24.1 ms | 10.2 ms | 4 of 255, 0.5 % of the values differ at all |
| ArtCNN C4F32 | 23.0 ms | 20.2 ms | 1 of 255, 0.06 % |
| **CuNNy 4x24** (default) | 3.4 ms | 2.6 ms | 3 of 255, 0.05 % |
| ArtCNN C4F16 | 3.1 ms | 2.6 ms | 1 of 255, 0.03 % |
| CuNNy 4x16 | 1.7 ms | 1.4 ms | 3 of 255, 0.05 % |
| CuNNy fast | 0.66 ms | 0.62 ms | 2 of 255, less than 0.01 % |

So 8x32 is quick enough for films at 60 Hz. Mesa already takes these sums apart in the same way
(read in its `lower_mat_op_to_vec.cpp`), so nothing should change for AMD, and Intel has its loops (part 17). Magpie also uses numbers
of 16 bits. A quick try of that gave wrong pictures here, and nobody looked for the reason. The copy, the change (`SHIO_WAY=mad`) and
both checks (`turns.py`, `same.py`) lie in `~/vn-test/upscaler/speed2`.

**A long session, pressed into four minutes** (`engine/soak.py`, both ways side by side). The grid program draws a film, and all the
time something is switched: on, off, full screen, window, its size, filters, sharpness. In between a click and a key. Memory of the
engine alone:

| | At the start | After 1 minute | After 2 | After 3 | At the end | Switches | Clicks |
|---|---|---|---|---|---|---|---|
| a game on our own small screen | 40 MB | 30 | 30 | 31 | 34 MB | 1161 | 130 down, 130 up |
| over a game that already runs | 38 MB | 28 | 29 | 29 | 33 MB | 1161 | 130 down, 130 up |

With the heaviest filters it needs up to 120 MB for a moment and gives it back. Open files and threads stayed the same.

**Nothing but a film** (`engine/soak_film.py`) showed a fault that the test above hides, because every switch gives memory back:
each picture left a little memory behind, as long as something moved. There were six reasons. Each one was measured alone and only
for a short time, so the numbers do not add up exactly:

| What stayed | An hour of film | Repair |
|---|---|---|
| Smithay gives the numbers of each rectangle to the card out of our own memory. NVIDIA's driver copies them into a storage of its own, and at the slow, steady pace of a game it takes a new one every 2000 pictures and never uses the old one again | 56 MB | the numbers go through a small buffer on the card (part 13, number 5) |
| For each picture the desktop says when it does not need it any more. This message is for the graphics driver and stands in the first queue of the connection. The Wayland library for Rust only empties its own queue, so the messages piled up. Programs in C do not have this problem | 45 MB | the engine empties the first queue at each picture (`graphics.rs`, `pass_on_messages`) |
| NVIDIA's driver writes notes: 16 bytes each time the card reports that something is done. When this list is full it moves to a bigger place, and the C library kept the old place as a hole in our memory | 20 to 35 MB | big pieces of memory go back to the system at once (`main.rs`, `BIG_PIECE`) |
| Smithay makes two signs of OpenGL for each picture, for programs that draw on several threads. Each one is a note in that list | 10 to 17 MB | our renderer makes none, because only one thread draws (part 13, number 4) |
| The rest of that list, three to four notes for each picture. The driver only throws them away when the thread lets go of the card | 11 to 15 MB | the engine lets go of the card when nobody can see it (`notes.rs`), see below |
| Our own list of working times grew while nobody asked for the speed | 1 MB | it holds at most 1000 numbers |

**Letting go of the card** (`eglReleaseThread`, then the same things are taken again) needs 50 to 60 ms. While three or four tests
kept the computer busy it was longer: 505 times, 77 ms in the middle, nine of ten under 151 ms, the longest 527 ms. Filters and
pictures stay where they are. But no new picture can be shown in that time, so the engine waits for a pause:

| Pictures since the last time | At 60 a second | Memory until then | It happens as soon as the picture stands still for |
|---|---|---|---|
| 20,000 | 6 minutes | 1 MB | 2 seconds |
| 100,000 | 28 minutes | 6 MB | a quarter of a second, as while something is loaded |
| 500,000 | 2.3 hours | 30 MB | 60 ms, a small stutter of the game |
| 1,000,000 | 4.6 hours | 60 MB | it does not wait any more, so that the memory has an end |

A visual novel stands still for two seconds all the time, so there nobody can ever see it. Only a 3D game that moves for hours
without the smallest pause gets one stop of a twentieth of a second. With drivers of other makers nothing of this happens, they need
it not.

| Test | Result |
|---|---|
| A build that does it after 4 to 60 pictures in place of 20,000, through all parts of both ways and of Shiomi (`whole.sh hammer/hammer`), four times | 530, 567, 613 and 917 checks right. In the last of these rounds it happened 934 times, and once a 3D game lost 6 % of the steps of the mouse, not 1 to 2 %. In the third one a click in a menu landed wrong: it came while the engine stood still for 928 ms, on a computer without free memory. The finished program does it once in half an hour, not all the time |
| Three real games with that build, in both ways (ネコぱら vol.2, the Special Contents of WHITE ALBUM2, 装甲悪鬼村正) | all right, while it let go of the card 448 times |
| A game that always moves, and stands still for 0.35 s every 5 s. Small numbers of pictures, the real pauses (`engine/pauses.py`) | in both ways every time in a pause. Those pauses: 345 to 360 ms, the others: 339 to 358 ms. So it can't be seen |
| The same without any pause | it happens while the game moves, and the next picture comes after 79 to 92 ms |
| Both tests again while other programs kept all 16 threads of the processor busy | letting go needs 100 to 159 ms then. Pauses of 341 to 350 ms became 373 to 430 ms, and without any pause the next picture came after 170 ms (first way) and 202 ms (second way) |
| The same while three 3D programs draw as fast as they can, so that the card is fully busy (`engine/busy_card.py`, two minutes in each way) | over a running game hidden in the pause 7 of 7 times. On our own small screen 5 of 7 times, and two pauses got 0.1 and 0.2 seconds longer. With a very busy processor on top of that, letting go took 115 to 580 ms |
| The finished program with its real numbers for a real hour (`engine/hour.py`) | the memory stays between 45 and 56 MB in both ways. After half an hour, and again after a whole one, it falls back to the size of the start, in a pause of a third of a second |

| One hour of film, calculated | At first (from four minutes) | After the first five repairs (from twelve minutes) | Now |
|---|---|---|---|
| a game on our own small screen, 60 pictures a second | 76 MB more | 11 MB more | the same, but at the next pause it goes away. The end is 60 MB |
| over a game that already runs, 100 new pictures a second | 93 MB more | 15 MB more | the same |
| for comparison: the desktop itself (KWin) with the same film and without us | | 9 MB more | |

**A real hour with the finished program and its real numbers** (`engine/hour.py`: the picture moves 60 times a second, and stands
still for a third of a second every five seconds, as every game does in some way):

| | Memory of the engine in that hour | It let go of the card |
|---|---|---|
| a game on our own small screen | 46.9 to 55.3 MB, at the end 47.0 MB | after 30 minutes (132 ms, 55.3 → 46.6 MB) and after 60 minutes (111 ms, 53.5 → 46.6 MB) |
| over a game that already runs | 45.4 to 54.2 MB, at the end 45.7 MB | after 30 minutes (111 ms, 54.2 → 45.4 MB) and after 60 minutes (115 ms, 52.2 → 45.5 MB) |

Every program with OpenGL has such notes on this driver, KWin too: a window that only clears itself leaves one for each picture, and
a million times `glFinish` leave 16 MB. While the picture stands still nothing grew, before and after. Four minutes are too short to
measure it: the list moves less and less often, and each time it needs more.

Two ideas were wrong, so nobody has to try them again: `glFinish` at a moment when the card is idle does not make the driver tidy
up, and the second thread that loads filters does not hold the memory. The small tools of this search stay in
`~/vn-test/upscaler/leak`, and the builds that let go very often are made by `~/vn-test/upscaler/hammer/build.sh`.

**One crash at the very end** stood in the system's list, from a test with Mesa's software driver on 25 December. The thread that
loads filters was still putting its things away while the main part already closed the graphics driver. All work was done by then,
so the game and the player lost nothing, but a desktop may show such a crash. Now the engine ends at once after its last message
(`main.rs`, `leave`). `engine/ends_well.sh` starts and ends it again and again, also in the middle of loading a filter.

**Quick games, and a card that is fully busy** (26 December, `engine/rate_turns.sh`, vkcube, CuNNy 4x24, full screen). "Busy": three
other 3D programs draw as fast as they can meanwhile (`CUBES=3`). Pictures that the game sent and that we drew, each second:

| | Screen with 60 Hz | busy | Screen with 144 Hz | busy | From the game's picture to ours |
|---|---|---|---|---|---|
| on our own small screen | all 60 | all 54 to 60 | all 143 | all 126 to 141 | 1.5 ms at 60 Hz, 1 to 7 ms at 144 Hz |
| over a running game, in the first finished version | all 60 | all 60 | 143 of 144 | 128 of 144 in the middle, 100 at worst | exactly one picture: 16.7 ms at 60 Hz, 6.9 ms at 144 Hz |

Why one picture in the second way: a game that waits for the screen draws just after the desktop asked us for our picture, so its
picture waited for the next time. Since the evening of 26 December the engine leaves out one picture at the start and is in step with the
game then (part 20). When a real screen collects its pictures is different, and there it was not tested yet.

Asking the driver for priority on the card (`EGL_IMG_context_priority`, `hammer/prio.sh`) changed nothing with NVIDIA's driver: 16
runs in turn, the same number of pictures and the same delay. So the engine does not ask for it.

## 13. Repairs that Smithay 0.7.1 needed

All seven are described in `vendor/smithay/CHANGES-HERE.md`.

1. `_NET_ACTIVE_WINDOW` named the window that loses the keyboard, not the one that gets it. Wine follows it.
2. The wish of a window to become active was dropped.
3. A finished copy from the game to the desktop was reported as failed.
4. Its renderer can now work without a sign of OpenGL at each picture.
5. Its renderer gives the numbers of each rectangle to the card through a small buffer, not out of its own memory.
6. A free window that was hidden was moved back to the root window, although nobody had moved it away. That hid and showed it again and
   again, and with such a window Wine holds the pointer. So old games in their own full screen heard no click.
7. A hidden window never heard that it is withdrawn (`WM_STATE`). Wine waits for this word before it shows the window again.

The first three are repaired in Smithay's newer source. Four and five are not. Without them the engine grows as long as a film runs,
at least with NVIDIA's driver (part 12).

Beside the repairs, one function of the newer source is public here (`X11Surface::input_model`). **Reason:** when a window got the
keyboard, our screen sent it the message "you may take the keyboard", also when the window never said that it knows this message.
Wine knows it. But a small program of Linux may take every message of this kind for "close", as my own test program did: it ended a
moment after its start. Now only windows that know the message get it (`engine/protocols.sh`).

## 14. Enlarging a game that already runs: proved

For the key in a running game (the way of the app Shiomi, like Magpie). Tested on the hidden desktop with a throw-away program
(`~/vn-test/upscaler/over`), KWin 6.8.4, Xwayland 26.1, NVIDIA. **It works.**

**How it works.** Our picture lies on the desktop as a layer-shell surface that never takes the keyboard. The game's window stays
the active one below it, so typing stays real and the game does not pause.

| Question | Answer |
|---|---|
| Does a game that is completely covered go on at full speed? | Yes, 60 pictures a second (vkcube), with and without telling KDE that we cover it |
| How do we get its picture? | `NameWindowPixmap`, then `BuffersFromPixmap` (DRI3): the picture stays on the card. 0.45 to 1 ms each |
| When is it finished? | Games that draw with the card: at the first look, 720 of 720. Old ones (Fate, 村正): 7 of 120 were too early, all right after 0.5 ms. So we wait 1 ms, and look again when the picture rests |
| How does the pointer reach the game? | We hold Xwayland's own pointer devices with `XIGrabDevice` and move the main pointer with `XIWarpPointer`. `XWarpPointer` does **not** work, it moves the held device. The game gets real movements and shows its own pointer. If our program dies, the X server gives everything back. (Since part 23 only for the programs of Wine. Over a program for Linux it can crash the X server.) |
| And buttons and the wheel? | `XSendEvent` to the innermost window that listens to buttons |
| Boxes and menus | Drawn into our picture. A small script in KWin keeps the real ones below it (`workspace.constrain(below, above)`) |
| Window mode | The same surface over the whole screen, see-through outside of our "window". In KDE's lowest layer and with the rule "above the game" it always stands exactly where the game stands among the other windows |
| 3D games (hidden, held pointer) | Our picture lets the mouse through to the game's own window below. 2000 steps pushed: 2000 arrived with raw input, 1976 to 1982 with `SetCursorPos`, because the first two steps still go the usual way |
| A game that keeps the pointer in a part of its window | Works, the X server itself does it |
| A game that moves the pointer | We hear it from the held device, and move the real pointer with `wp_pointer_warp_v1`. Only if a mouse was used on this X server before, see part 15 |

**The same games as in part 11, on the desktop with our picture above them, full screen:** all 12 do the same as without us. The
pointer is at most 0.45 dots of the game off (63 points), in the window mode 0.50.

Seen by the way: the second Artemis novel opens a black window of its updater for a few seconds, and that one is in front then. So the engine takes the
biggest ordinary window of the same program, and looks again when it goes away.

**What does not work this way** (repaired in the meantime, see part 20): programs that ask for mouse buttons through XInput 2 hear the pointer and the keys, but no clicks
and no wheel. Tested later with the real engine: SDL 3 and GTK 3 are such programs. GLFW, Wine and Proton are not. Read, not tested:
GTK 4, Qt 6, Electron. All of them work when our program starts them. Programs that do not use the desktop's X server cannot be
copied at all.

**Dead ends, do not try again:** `XTest` (KDE asks for "Remote Control"), turning the pointer's numbers with X's matrix (Xwayland
does not know it), Wayland's own way to hold the pointer (KWin only gives it to the active window, and that is the game), an
ordinary window for the window mode (every click would take the keyboard away from the game).

## 15. The second way in ShioCore itself

Release build of 26 December 2026, `~/vn-test/upscaler/engine/above-all.sh`, each part on a fresh hidden desktop: 530 checks, all
right. Only the screen turned by 90° is not in this number, see below.

| Question | Result |
|---|---|
| Pointer | 63 places each: at most 0.45 dots of the game off in full screen, 0.50 as a window (five sizes) |
| Clicks, right button, wheel, dragging, letting go outside | right in both modes |
| "Quit?", a file window, a name window, menus | right in both modes. They can be moved with their title bar |
| Typing, Ctrl keys, Japanese typing with fcitx5 and mozc | right in both modes |
| what visual novels do with their pointer: it hides while the mouse rests, also during a film and in the game's own full screen, or the game draws its own (`engine/above.py novel`, `engine/desk.py novel`) | 74 of 74 right in both ways. A hand steers the mouse as a person does it |
| the same with a program that takes each of them for a 3D game (`MISTAKE=1`, `hammer/wrong.sh`) | 14 of 14 right |
| what the player says about the mouse, `Wish.mouse` (`engine/above.py mouse`) | 30 of 30 right in both modes: "normal" for a game that draws its own pointer and holds it, "3D" for one that reads the raw mouse without holding the pointer |
| a visual novel, and the player chose "3D" by mistake (`engine/above-all.sh wrong`) | 50 of 50 right in both modes |
| 3D games that open a menu and keep the pointer in their window (`engine/above.py menu`) | clicks land right in both modes, after one repair |
| 3D games that turn the view while a mouse button is held (`engine/above.py drag`) | right in both modes when the game puts its pointer back itself, after one repair. **Not** when it reads the raw mouse: pushed 750, nothing arrived |
| 3D games that read the raw mouse, but do not hold the pointer (`engine/above.py loose`) | **not by itself**: pushed 500, nothing arrived. With `Wish.mouse` on "3D" it is 500 of 500 |
| 3D games: held pointer, endless turning, raw input | 2000 steps pushed, 2000 arrived (1 in 100 less when the game puts the pointer back itself) |
| Film | the game drew 100 pictures a second, we drew 60, as many as the screen shows. From the game's picture to ours: 6 to 9 ms |
| A screen with 144 Hz (`engine/rate.sh 144`, both ways, default filter) | a program that draws as fast as the screen: 144 pictures from it, 142 to 144 drawn. A film with 60: all 60. Clicks land right |
| Still picture | 0.00 % of the processor. Memory 52 MB in full screen, 36 MB as a window, 26 MB when it is off |
| Switching 20 times in 6 seconds with a held key and a held button | every one went down and up equally often |
| Our program is killed | the game goes on, and the next engine takes the old script out of KWin |
| Virtual desktops, a panel at the edge, a desktop at 125 % and 150 % | right |
| Two screens (`engine/two-above.sh`) | full screen on each of them, the game moved to the other one, our window carried over the border: 20 of 20 right, after one repair |
| Two games big at the same time (`engine/two-games.py`) | 16 of 16 right |
| The desktop does not turn the screen off (`engine/idle.sh`) | right: it hears "nobody is there" only when no game is big |

**What was wrong and is repaired:**

- A tool with the same window class as the game was drawn into the game's picture. Everything that plain umu starts has the class
  `steam_app_default`, so this would happen with a text tool beside a game. Now the folders of the programs are compared too
  (`engine/strangers.py`).
- KWin numbers a script by how many are loaded (`scripting.cpp`, `const int id = scripts.size()`). After some program took one of
  its scripts away, the next one can get a number that another script still has, and then "run number N" does nothing. As a window,
  our picture was below the game then. Now the taken numbers are read first, and "start" is used if ours is one of them
  (`engine/doubled.py`: wrong before, right now). Shiorin's `crates/desktop/src/kwin.rs` knows the same trap.
- On two screens our window jumped back when the player carried it over the border.
- **On a fresh desktop the engine did not notice that a game moves the pointer.** The X server moves it in the name of the mouse
  that was used last, and only tells us about our own ones. Right after the start of the desktop it knows none, until a mouse was
  over a window of a game for the first time. Then the view of a 3D game would spin, and the pointer would not jump to the button
  that a game chose. My hidden screen always ran for hours, so this never showed. Now the engine asks the X server whose mouse was
  the last one, and looks by itself in that case, 10 times a second. Before: 0 of 12 right, now 12 of 12 (`engine/fresh.py`,
  `engine/above.py look` in a lane).
- **A 3D game that opens its menu but keeps the pointer inside its window: every click in the menu landed at a wrong place.** While
  such a game turns its view, the mouse goes straight into the game's own window below our picture. That has to end when the game
  shows its pointer again. But Wine keeps the pointer with a window that nobody sees, so the X server said "the pointer is not over
  the game", and we believed it. A single wrong click in the last round but one led to it: the same happened when a game showed its
  pointer a moment before it let go of it. Now that window counts as the game, and as long as a pointer can be seen we look again,
  10 times a second (`engine/above-all.sh menu menu-window`: 8 of 16 wrong before, none now). The first way never had this fault
  (`engine/desk.py menu`).
- **A 3D game that turns its view as long as a mouse button is held stopped after the first step.** When a game hides its pointer
  and puts it back, our picture lets the mouse straight through to the game's own window. The desktop can't change over while a
  button is held, so the button was let go. Now the engine moves the game's pointer by the steps of the player's hidden one, and
  takes that one back to the middle of the picture, so that it never reaches the edge of the screen (`above/turning.rs`). Pushed
  4000, that is 2737 dots of the game: it turned 2736 (`engine/above-all.sh drag drag-window`).
- **A visual novel was taken for a 3D game.** When the title of Fate/stay night comes, the game lets its hidden pointer slide to the
  first button by itself, 17 steps in 0.3 seconds. The old rule was "the pointer is hidden and the game moves it", so the mouse went
  straight into the small window below our picture, and the pointer jumped to a wrong place. Now the game has to put it back to the
  *same* place twice, each time right after a movement of the player, as only 3D games do it. No test had shown that, only the real
  game. The test program can do it too now (key P, `slide` in the parts `look` and `desk3`): six checks wrong before, none now.
- **A window as big as the whole screen.** Wine then holds the pointer in the screen by itself, as soon as the window was clicked.
  The rule took that for a sign of a 3D game, so the same fault came back on a desktop set to 150 %, where the test game is that
  big. Now such a hold only counts when the pointer stays hidden although the player has been moving the mouse for 0.15 seconds. And
  in window mode it does not keep the player inside our window any more (`engine/above-all.sh scale15 scale125`: 100 of 100 right).
- **A wrong guess can't break a visual novel any more.** No rule is always right, so the question was what happens when it is wrong.
  A program that makes the mistake every time (`hammer/wrong.sh`: each hidden pointer counts as a 3D game) showed two faults. When
  the game moved its hidden pointer, the next click landed at the old place: the desktop only looks whose pointer it is when the
  pointer moves, and until then nobody followed the game. And our whole picture let the mouse through, so it could leave the game's
  small window, and a click went to nobody. Now only the place of the game's own window lets it through, the pointer is moved there
  to the dot where the game has it, again and again until the desktop has changed over, and when it comes out of that place, it is
  ours again. With this the program that is always wrong passes everything a visual novel needs (14 of 14 checks). What is left: the
  pointer is faster until it can be seen again for 0.1 seconds.
- **A switch for the few games that no rule can read** (`Wish.mouse`; in Shiomi "Mouse: Automatic, Normal, 3D", for each game).
  "Normal" is for a game that draws its own pointer and holds it in its window: the clicks land exactly, and its pointer has the
  usual speed again. "3D" is for one that reads the raw mouse without holding the pointer: pushed 500, it turned 500. Pushed 4000,
  further than its window is wide, it turned 3940, because a step gets lost each time when the pointer goes back to the middle (1 to
  2 %). While another window is in front, nobody catches the pointer (`engine/above-all.sh mouse mouse-window`: 30 of 30 right, and
  the whole way from a click in Shiomi to the turning game, `engine/last.sh switch`: 17 of 17). A wrong choice is as harmless as a
  wrong guess: a visual novel set to "3D" can still be played (`engine/above-all.sh wrong wrong-window`: 50 of 50 right).
- **One dot too far to the left** was the player's pointer after the game had moved its own one. Now it is the same dot exactly,
  also on a desktop set to 125 % and 150 %.
- **A panel that comes later lay over our window.** The engine heard of the smaller room but did not move its window, as every other
  window of KDE does. It only shows when the panel comes after our window. That happened once on a very busy computer, where the
  panel of the test needed longer to start (`engine/above-all.sh bar`: wrong before, right now).
- When the desktop's X server and the engine use different graphics drivers, no picture of the game came at all, see part 17.
- Boxes that other programs lay over the whole desktop, such as one with the game's text, disappeared behind our picture. Only those
  of the app that uses the engine stayed above it. Over a game in full screen all of them can be seen when we are not there, so
  they stay above our picture now (`engine/above-all.sh foreign`).

**The desktop's screen changes while a game runs** (`engine/shape.py`): another resolution and back, 9 of 9 times the game went on,
in full screen and as a window. Turned by 90° and back it goes on too, but Wine gets no right clicks while it is turned, also
without us. Turned twice, the game's window sometimes disappears for good (Wine loses all its windows, the program still runs). That
happened without us too, 1 of 4 times.

**Is a movement of the mouse lost sometimes?** Once, one of 63 did not reach the grid program, directly after our window was pulled
at its corner. I could not repeat it: 0 of 5,292 lost directly after pulling (`engine/pulled.py`), 0 of 2,646 at other times, two
thirds of them with a busy processor, and 0 of 2,646 without us (`engine/lost.py`). Windows itself puts two movements together when
a program is late. So the reason is not known, but it was a movement and not a click, and the next one 30 ms later was right again.

**All twelve real games once more, with the final program** (26 December, `engine/both.py`): start, title, the settings page by a
click, back, the question at the end, and "no". Each game did the same over its own window as on our own small screen, and the same
as without us. The first try clicked too early in WHITE ALBUM2 and the first Artemis novel: on the busy computer their titles were still coming, and
then a click only completes them. Now the test waits until the title stands still. Seven of the games were also played with the
program that takes each of them for a 3D game (`hammer/wrong.sh`): Fate, ネコぱら vol.2, the second Artemis novel, the Special
Contents of WHITE ALBUM2, 装甲悪鬼村正, the older KiriKiri novel and the System 4 game. All of that worked there too.

**Reading in real games** (`engine/read.py`, 26 December). A new story is started, then the mouse clicks on and on. The lines come
from Shiorin's own text hook, so they say whether every click arrived:

| Game | Clicks | Lines without us | On our own small screen | Our picture over the game |
|---|---|---|---|---|
| ネコぱら vol.2 | 60 | 60 | 60 | 60 |
| WHITE ALBUM2 | 60 | 60 | 60 | 58, see below |
| 装甲悪鬼村正 | 60 | 59 | 59 | 59 |

The sentences are the same ones in every way. Wheel, right button, Enter and Ctrl do the same as without us. In WHITE ALBUM2 a click
during a change of the picture only shows the line at once. The test clicked 0.4 seconds sooner there than without us, so two more
clicks fell into such a change. With the same time in every way the result is the same everywhere: 19 lines from 20 clicks, and the
same three clicks bring none.

**Another Proton:** everything here ran with GE-Proton11-19, the version that Shiorin takes. Games from Steam or Lutris take newer
ones. With GE-Proton11-20 the most important parts of both ways were right too: 118 checks (`MORE="--build GE-Proton11-20"` before
the command).

**What stays wrong** (all of it but the turned screen was repaired later, see part 20): the turned screen, see above. SDL 3 and GTK 3 hear no clicks in this way. And the raw mouse does not reach a
game in two cases: while a button is held, and when the game does not hold the pointer. The desktop gives it only to the window that
has the pointer, or where the button was pressed, and that is our picture. For the second case there is the switch "3D". On a small
screen of its own all of this works (`engine/desk.py drag loose`: 20 of 20 right).

## 16. The app Shiomi

**While it only waits** (`engine/waiting.py`, release build): 19 MB in the panel, 0.00 % of the processor. The first time its window
opens the graphics driver takes about 80 MB more and keeps them, also after the window is closed again (100 MB). With the window
open 168 MB.

**With the grid program** (`engine/app.py`, `engine/bar.py`, `engine/two-games.py`):

| What | Result |
|---|---|
| The four keys, big, window, bar, picture, normal again | right |
| "Big at once" when a game opens, also when Shiomi is only in the panel | right, about two seconds after the game's window |
| Games that Shiomi starts, on the desktop and on a small screen of their own | right |
| Shiomi crashes and is started again | the game goes on, the picture stays, the new Shiomi finds it |
| Shiomi crashes and its list is lost | a game on its own screen goes on, an engine over a window is stopped |
| A wrong start command, a damaged file, a filter that does not exist | a plain sentence for each, nothing hangs |
| Two games big at the same time | right |

The last round with the finished build, each part on a fresh hidden desktop of its own (`lanes.sh`): `app.py` 42 checks, `app.py
asked` 19, `app.py own` 15, `bar.py` 32, `strangers.py` 12 and 12, `buttons.py` 4, all right. The programs out of the finished
package had the most important ones once more (`app.py`, `app.py asked`, `bar.py`, and the mouse in full screen): 126 checks, all
right. The bar can be seen 0.15 seconds after the pointer reaches the edge, as a window after 0.27. The first time after Shiomi's
start it takes longer: 0.5 to 0.7, over two real games 0.7 and 1.0 (`engine/bar_time.py`, `engine/bar_game.py`). The window toolkit
wakes the graphics card only then. Waking it earlier would cost 80 MB all the time, also for people who never use the bar.

**What was wrong and is repaired:**

- The bar over the game stayed for ever after a click on "Window" in it.
- A wrong command for a game on its own screen left an engine waiting for ten minutes.
- Two games with the same file name in different folders shared one entry in the list.
- When the desktop ended Shiomi (logging out), the last change was lost if it was younger than 0.6 seconds, and the picture over a
  game stayed for ten seconds. Now it ends in order, in 0.1 seconds (`engine/app.py asked`: 8 of 19 wrong before, none now).
- The page of a game said a size for its window that was too big (1632×918, really 1588×893), because Shiomi does not know how much
  room the desktop's panel takes. Now it says the size of the last time.
- A key that changes nothing looked like a fault: WHITE ALBUM2 and ネコぱら After are in their own full screen, so nothing is left to
  enlarge. Now Shiomi says that, and what to do.

**KDE's normal permissions** (`engine/strict-app.sh`): the hidden screen of all other tests lets every program do everything. On a
second one with the rules of a real desktop the whole app works too: the four keys, big, as a window, the picture, normal again.

**Is a click lost sometimes?** Three times a game did not do what my test expected after a click. Each one was looked into:

| Game | What happened | Reason |
|---|---|---|
| first Artemis novel | once, in full screen, the settings page stayed closed | the game only looks at the mouse now and then. A click of no length it never sees: 0 of 15 with us, 0 of 15 without us. My fake click was 25 ms long and the computer was busy: 1 of 46 lost with us, 0 of 30 without us (`engine/short.sh`). A hand holds the button longer |
| 装甲悪鬼村正 | its "back" button did nothing, in every mode, also with our engine switched off | my fake mouse was too quick: it pressed 40 ms after it came and held the button for 25 ms. With a click like that of a hand (150 and 80 ms): 4 of 4 right |
| older KiriKiri novel | its menu opened only every second time | the menu bar of Windows stays awake after Escape, and the next click only puts it to sleep. The same with our engine switched off (`engine/menu.py`) |

The grid program writes down every mouse message that it gets. It lost none: 160 quick clicks right after a switch (big, window,
off), half of them while the processor was kept busy on purpose (`engine/above.py quick`, `engine/busy.sh`). A tap of no length, as
some touchpads send it, arrives too, in both ways (`hands` in `engine/grid.py` and `engine/above.py`).

**The real games**, started as always, with Shiomi in the panel and only its keys and the mouse (`engine/shiomi-games.sh`):
Super+U, the settings page and back, Super+F, the settings page and back, Super+U, the settings page and back in the game itself,
Super+U again, the X of our bar, "no" in the game's question. The numbers say how much of the picture changed when the settings page
opened: big / as a window / normal again. Two games have no settings page near their title, so their menu is opened there.

| Game | Its own picture | Big | As a window | The settings page changed the picture by | X of the bar, then "no" |
|---|---|---|---|---|---|
| first Artemis novel | 1600x882 | 1920x1058 | 1621x893 | 91 / 91 / 91 %, back 91 / 91 / 91 % | over at once |
| 装甲悪鬼村正 | 1024x576 | 1920x1080 | 1588x893 | 92 / 93 / 92 %, back 92 / 92 / 93 % | question 39 %, then 0 % |
| older KiriKiri novel | 1284x743 | 1866x1080 | 1544x893 | its menu opens, then closes / opens, then closes / opens, then closes | question 9 %, then 0 % |
| System 4 game | 1280x739 | 1871x1080 | 1547x893 | its menu opens, then closes / opens, then closes / opens, then closes | question 5 %, then 5 % |
| ネコぱら vol.1 | 1280x720 | 1920x1080 | 1588x893 | 75 / 75 / 75 %, back 75 / 75 / 75 % | question 97 %, then 0 % |
| WHITE ALBUM2 Special Contents | 1280x739 | 1871x1080 | 1547x893 | 83 / 84 / 83 %, back 84 / 84 / 83 % | question 4 %, then 1 % |
| Fate/stay night | 1284x982 | 1412x1080 | 1284x982 | 96 / 96 / 96 %, back 96 / 96 / 96 % | question 7 %, then 1 % |
| ネコぱら vol.2 | 1280x739 | 1871x1080 | 1547x893 | 69 / 69 / 69 %, back 69 / 69 / 69 % | question 94 %, then 0 % |
| second Artemis novel | 1600x900 | 1920x1080 | 1600x900 | 93 / 93 / 93 %, back 93 / 93 / 93 % | over at once |
| ネコぱら vol.4 | 1920x1080 | 1920x1080 | 1920x1080 (its own full screen) | 77 / 77 / 77 %, back 75 / 76 / 77 % | question 98 %, then 2 % |
| ネコぱら After | 1920x1080 | 1920x1080 | 1920x1080 (its own full screen) | 73 / 72 / 72 %, back 71 / 72 / 72 % | question 98 %, then 1 % |
| WHITE ALBUM2 | 1920x1080 | 1920x1080 | 1920x1080 (its own full screen) | 85 / 84 / 85 %, back 83 / 84 / 85 % | question 3 %, then 2 % |

Everything was right in all twelve games. Where the window is as big as the game's own picture, the desktop has no room for a bigger
one in that shape. The two Artemis novels close without a question, with and without us.

## 17. Cards from AMD and Intel, without having one

This laptop has one card, from NVIDIA. Two things can be tried anyway, and both found a fault.

**Mesa on NVIDIA's card.** AMD's and Intel's OpenGL is Mesa. It can also run on top of NVIDIA's Vulkan with full speed
(`engine/zink.sh`), or with the processor alone (`engine/mesa.sh`). The first way worked. The second way showed no picture of the
game (22 of 67 checks right), because the desktop's X server and the engine used two different drivers, and those can't share
pictures. On a computer with one card both use the same driver, but with two cards this can happen. Now the engine gets the picture
as a copy through normal memory in that case (`above/pictures.rs`): 101 of 101 right, on NVIDIA's Vulkan and with the processor
alone.

**The real drivers of AMD and Intel on a card that does not exist** (`~/vn-test/upscaler/pretend`). Mesa has a small library for its
own tests that pretends to one program that a card is there. Nothing in the system is changed for that. The driver that is installed
on this laptop runs on it for real and translates every filter as it would on a real card. Only the last step is missing: nothing is
drawn. So it answers whether the driver takes everything, how long loading takes, how good its programs are, and whether memory
grows. It can't show right pictures and the real speed.

| | AMD | Intel |
|---|---|---|
| Cards | 17, from the HD 7800 (2012) to the RX 9070 XT, with the Steam Deck | 21, from Haswell (2013) to Panther Lake, with the Arc cards |
| All 18 parts of `shiocore-screen check` | 17 of 17 cards | 21 of 21 cards |
| The default filter is ready after | 1 to 2 s | 2 s, before the repair 49 s |
| Memory after about 1.5 million pictures (7 hours of film) | no growth | no growth. With Arc it goes up and down |

**Intel needed a repair.** The files of the trained models are long rows of sums, up to 576 in one program for the card. NVIDIA's
and AMD's drivers make good programs out of them. Intel's works for minutes, and most numbers find no place in the fast memory of
the card. On the oldest cards it crashed. Now the engine writes the same sums as short loops when the card is from Intel
(`crates/filters/src/loops.rs`):

| Loading, driver for Tiger Lake (Iris Xe) | Before | Now |
|---|---|---|
| CuNNy fast | 2 s | 0.7 s |
| CuNNy 4x16 | 13 s | 1 s |
| **CuNNy 4x24** (default) | 49 s | 2 s |
| CuNNy 8x32 | 7 minutes | 7 s |
| ArtCNN C4F16 | 26 s | 2 s |
| ArtCNN C4F32 | not ready after 18 minutes | 5 s |

The driver's own guess is that each dot costs a quarter of the time now. The picture stays the same: with the loops switched on for
NVIDIA, at most 0.3 % of the numbers are other ones, and those by 1 or 2 of 255. For NVIDIA itself nothing changed, not one byte of
the picture, because loops are 3 to 7 times slower there.

**Too old** are Intel's chips before Haswell (Sandy Bridge, Ivy Bridge, Bay Trail): they have no OpenGL ES 3.1. The engine says so
before the game starts.

**What nobody knows yet:** whether the picture is right on a real card, how fast it is, and how the game's pictures come over from a
real driver. `shiocore-screen check` on such a computer answers the first two in a minute.

## 18. Magpie and Lossless Scaling beside ours

From 26 December 2026. Both need Windows, so neither was run. Magpie: read in its source (0.13.0). Lossless Scaling (3.3) is closed: only its
store page, its guides and reports of users.

| | Magpie | Lossless Scaling | Shiomi (27 December) |
|---|---|---|---|
| Clicks | hides the real pointer and puts it into the small window, so every program hears them | seems to do the same | passes them on, and gives the real mouse to programs that hear no others (part 20) |
| Turning the view with a held button | works, one report of Roblox where it does not (Magpie 722) | the same report | works, one rare kind only in full screen with a usual size (part 20) |
| Game in its own full screen | refused, unless a setting is changed | only windowed and borderless. Can make a borderless game smaller first | works: the game's own stretching is calculated back, and the filter takes its place |
| Delay of enlarging alone | takes the finished picture, so about one picture (concluded, no number found) | no number found | 1.3 to 2.3 ms over a running game, 0.6 to 1.5 ms on the small screen. Only measured on the hidden desktop |
| What is calculated again | the whole picture when anything changed | not known | only the changed part |

- CuNNy 4x16, 4x24 and 8x32 have the same trained numbers in Magpie and here. "CuNNy fast" is another version.
- Magpie's author measured 1.8 ms for CuNNy 4x16C on an RTX 4070 Laptop, ours needs 1.7 ms for 4x16. The size of the author's picture is
  not named, so this is only a rough comparison.
- Only Lossless Scaling makes extra pictures between the real ones, and has HDR. Magpie's author recommends it for 3D games (Magpie 1004).

## 19. What can still be better: clicks, full screen, delay, HDR

From 26 December 2026, about noon. All of this was tried with small programs and in a copy of our source (`~/vn-test/upscaler/slide` and
`speed2`). Everything except HDR was built afterwards, see part 20.

**The following window: real clicks for every program over a running game.** A small script in KWin moves the game's own window under our
picture with every movement of the mouse, so that the pointer always stands on the right dot of the game. Then the mouse really is
over the game, and nothing has to be passed on. KWin 6.8.4 does it in one step: first the window moves, then the game hears of the
movement (read in `pointer_input.cpp`, and seen). Tried on the hidden desktop without our picture above it, 1.5 times bigger:

| | Result |
|---|---|
| SDL 3 and GTK 3, on the X server and as windows of Wayland, and GLFW | 40 of 40 clicks each, all on the right dot. Dragging and wheel right |
| A click right after small steps | all 25 heard. SDL 3 and GTK 3 on the X server: 24 on the right dot, one beside it |
| Windows program in Proton: click, right, double, wheel, dragging, letting go outside, keys | all right |
| Windows program, raw mouse while a button is held | 994 of 1000 and 3994 of 4000 steps. Today: none |
| Windows program, raw mouse without holding the pointer | 500 of 500. Today: only with the switch "3D" |
| Windows program, place after small steps | 52 of 63 exact, at most 1.4 dots beside. After a big jump wrong until the next movement. **Today's way is exact here**. Both repaired in part 20 |
| Windows program that holds the pointer in a part of its window, or puts it back itself while a button is held | goes wrong. Repaired in part 20: the window stands still then |

So it does not replace today's way, it fills its gaps: programs that hear no passed-on clicks, and 3D games that turn the view while a
button is held. Not tried yet: our picture above it, menus and boxes, the game's title bar at the top edge of the screen.

**A game in its own full screen can be made sharper.** Many games draw small and stretch their picture in straight lines. That can be
calculated back, and then our filter gets the true picture. The mouse can go straight through to the game, so it is completely real.
Real games in their own full screen, 1920x1080 (`slide/fulls.py`, `slide/unstretch.py`):

| Game | Draws | Back and forth again |
|---|---|---|
| WHITE ALBUM2 | 1280x720 | 59.4 dB, all values within 1 of 255 |
| WHITE ALBUM2 Special Contents | 1280x720 | 56.2 dB, 99.99 % within 1 |
| second Artemis novel | 1600x900 | 57.5 dB, 99.99 % within 1 |
| Fate/stay night | 800x600 | 53.3 dB, 99.98 % within 1 |
| System 4 game | not found | 35.1 dB at best, so it is not simply stretched over the whole screen. Reason not looked for |
| ネコぱら After | 1920x1080 | nothing to gain on this screen, it draws every dot itself |
| 装甲悪鬼村正, ネコぱら vol.2 | not tested | Alt+Enter did not bring them to full screen |

With WHITE ALBUM2 the picture calculated back was laid beside the game's true picture of the same title: 99.66 % of the values within 1
of 255, the rest is mostly snow that moves. With CuNNy on both: 99.55 % within 2. The way back
needs 15 to 27 neighbouring dots in each direction, and the rounding of the colours grows to less than 1 of 255
(`slide/gain.py`, sizes from 640x360 to 2560x1440). Alt+Enter from outside takes WHITE ALBUM2 out of its full screen, ネコぱら After
does not listen to it.

**One picture less delay over a running game** (`slide/step.sh`, vkcube, two rounds in turns). The engine leaves out one single picture
at the start, and from then on it is in step with the game, as it already does on our own small screen:

| | From the game's picture to ours | From the game's picture to the screen |
|---|---|---|
| 60 Hz, today | 16.7 and 16.6 ms | 47.4 and 49.3 ms |
| 60 Hz, in step | 2.4 and 2.2 ms | 32.5 and 32.1 ms |
| 144 Hz, today | 6.9 and 6.9 ms | 20.1 and 20.2 ms |
| 144 Hz, in step | 2.2 and 4.5 ms | 13.5 and 17.0 ms |

Only on the hidden desktop. When a real screen collects its pictures is different, so it has to be tried there too.

**HDR: not now.** A program on the X server can't send HDR at all ("Apps running through Xwayland are strictly limited to sRGB", a developer
of KWin, https://zamundaaa.github.io/wayland/2023/12/18/update-on-hdr-and-colormanagement-in-plasma.html), so a game in Proton has to use
the experimental Wayland driver of Wine for it (Arch wiki, "HDR monitor support"). The second way does not see such windows. On our own small
screen we would have to offer Wayland's language for colours, which Smithay 0.7.1 does not have, and all steps would need finer numbers.
KWin's way to hand over a picture of a window knows only 8 bits for each colour (`screencaststream.cpp`, 6.8.4). This laptop's screen
can't show it (KDE: "HDR: incapable", 8 bits, no HDR in its EDID), so nobody could look at the result here. Magpie has none either: the
wish is open since 2021 (Magpie 55). Normal games on a desktop with HDR should look as they do without us, because our picture is an
ordinary one like the game's own. That is only read, not tested.

## 20. Real clicks, a game in its own full screen, less delay: built

From 26 December 2026, afternoon and evening. Everything ran on hidden desktops (1920x1080, two screens of 1280x800, 2560x1440, scales of
125 and 150 %). "Dot" means a dot of the game where nothing else is said.

### How the mouse gets into the game

The engine chooses by itself, and nothing of it can be seen:

| Way | When | How exact |
|---|---|---|
| Passed on (part 14) | always, unless the game needs more | exact |
| **The glass** (`above/glass.rs`): an invisible window over the whole X screen in a small screen mode. The real mouse goes to it, and Xwayland makes its way shorter | programs that hear no passed-on clicks, 3D games that turn the view while a button is held. Only in full screen, on the first screen, for sizes from Xwayland's list (1280x720, 1600x900, 1024x576 …), while the game is in front | exact, nothing moves |
| **The window goes along** (`above/follow.rs`, `above.js`): a script in KWin moves the game's own window under our picture with every movement of the mouse | the same games in every other case: other sizes, our own window, other screens, another program in front | exact when the mouse rests, and at most one step of the mouse behind for a few thousandths of a second |
| Straight through | the game is in full screen by itself, and our picture lies exactly on it | exact, nothing between |

A program is "deaf" when no window of it has `ButtonPress` in `all_event_masks`: SDL 3 and GTK 3. (Since part 23 this is not asked any more:
every program for Linux gets the real mouse.) Whether a game reads the raw mouse cannot
be asked from outside, so for 3D games the engine looks what the game does while a button is held, or the player says "3D".

**Results** (small programs with SDL 3, GTK 3 and GLFW, real clicks of a test mouse):

| | |
|---|---|
| Clicks after small movements of a hand, 300 with SDL 3 and 400 with GTK 3 | none lost. At once after the last step at most 4 dots beside, after 5 ms at most 0.8 |
| Clicks after a jump over the screen, four desktops at the same time | 1599 of 1600. The lost one: the graphics card of the whole computer stood still just then |
| Off and on, window and full screen, in 40 random orders, two sizes | the game's window came home each time |
| Our program is killed (`kill -9`) in any of these ways | the game's window is at home after 45 to 140 ms |
| Desktop at 125 and 150 % | 150 of 150 clicks |
| Menus, menus in menus, lists, a question, a hint (GTK 3) | 21 of 21, and lists with quick hands 28 of 28 |
| Another program in front, beside, above; a panel; two screens | right, also when both programs are clicked in turns |

### What had to be learnt about the desktop

**KWin 6.8.4**
- The quickest way to tell a script in KWin something is the name of a tiny window: a script hears of a new name after about 1 ms.
- Order inside KWin: the place of the mouse is new, the script hears it and moves the window, then the window under the mouse gets the
  movement. The X server hears of both over two different lines. When it is busy it reads the mouse first, and then its pointer stands
  beside. So 3 ms after the last step the engine puts it right.
- While a button is held, KWin gives the mouse to nobody else, wherever windows go meanwhile.
- KWin looks whose mouse it is only when the mouse moves or a window comes. After changes the engine lets a window of one dot come.
- A click on a window that is not in front makes it active at once, but raises it only when the button is let go.
- A window that was closed stays in KWin's order while it fades out.
- An object spread (`{ ...a }`) makes KWin refuse a whole script without a word.
- **A wish to move a window means another corner for each program** (ICCCM 4.1.2.3): the corner of the title bar for GTK, the inside for
  Wine and SDL. Without that, windows of GTK programs came to stand one title bar too low after each time. This was wrong in our first
  finished version too.
- When the scale of the desktop changes, KWin moves and resizes all windows of the X server, and with 150 % there is less room.

**Xwayland 26.1**
- It plays a small screen only on its first screen, and only for sizes of its list.
- When something holds its mice (`XIGrabDevice`), it forgets the picture of its pointer. If the pointer is moved then, it believes that
  the program wants to turn a view, and locks the player's mouse. Hiding and showing the pointer once makes it look again. Worse: if the
  pointer is hidden meanwhile and somebody moves it by naming a window, the X server crashes (part 23).
- It forgets that a program holds the mouse as soon as the mouse leaves that program's window. A change of the window's shape that changes
  nothing reminds it (part 23).
- It refuses to give the picture of a pointer whose program is gone (`BadAccess`). The pointer is there all the same.
- When a menu opened under a held button, it takes the mouse away and gives it back at the moment the button is let go. GTK closes a list
  because of that. Under the glass the list stays open after a short click, as on a plain X11 desktop.

**Programs**
- SDL 3 leaves out the click that brings its window to the front, and any click within 10 ms after that, also without us.
- GTK works out which line of a menu lies under the pointer only when the pointer moves. So after moving a menu the engine moves the
  pointer to where it is.
- Wine rounds the place of its window when a game asked for a small screen. Then the window cannot go along with the mouse, and the engine
  passes the mouse on. After a Windows menu in such a full screen GE-Proton itself sometimes loses the mouse (2 of 63 places, also without us).
- **A Windows game that holds its pointer in a part of its window (`ClipCursor`) says that place in dots of the screen**, and Wine keeps it like
  that. If the window moves, the place stays behind. So the window stands still as long as the game holds a pointer that can be seen, and
  the mouse is passed on.
- **Wine counts the place of the pointer with the window's place that it knows at that moment.** After a far step the message about the
  mouse can come before the one about the window, and nobody corrects that until the mouse moves again. A click is right all the
  same, because it brings its own place. The engine points once more after 3 ms, and again after 30 ms for a computer that is busy.

### Faults that only many tests showed

All of them are repaired. "Goes along" means the second way of the table above.

| What happened | Why | Now |
|---|---|---|
| The view of a 3D game jumped by up to 430 dots when a button was pressed | the game's window went home just when its pointer was hidden | the window stands still while the game shows no pointer |
| After turning the view, the game never got the real mouse again, or its pointer stood at a wrong place | a note "bring the pointer back" was kept for ever | our picture takes the mouse for 4 ms, puts the pointer to the game's dot, and gives it back |
| About one of six clicks on a box ("Quit?") went to the window behind it | when windows move under a mouse that rests, the X server only says "the pointer is in another window now", not "it moved" | every move of the game's windows counts as a step of the mouse |
| On a second screen four clicks in a row were not heard | the engine waited for an answer of the desktop, and the desktop for the engine | the engine never waits for the desktop any more |
| A game that opens a menu and holds its pointer in its window: clicks landed at the old place | see above, `ClipCursor` | the window stands still, the mouse is passed on |
| A view that ends while the button is still held: the next click went to a wrong place | the engine believed in the view until the button was let go | the view ends when the game shows its pointer |
| The game goes to its own full screen while the mouse moves: its window stood up to some hundred dots beside (6 of 50 times) | our script moved the window with the numbers of its old size | the script leaves a window alone that has another size. 100 of 100 right |
| After the game's own old full screen (800×600), our script and Wine put the window to different places again and again | Wine rounds the place | after five times in a second the engine gives this way up for that size, and passes the mouse on |
| After its own full screen the game's window did not always come home (once in about 100 times) | a game leaves its full screen in two steps: first the mark for that goes (`_NET_WM_STATE_FULLSCREEN`), and up to a second later its window gets the old size and place. In between it looked like an ordinary window in the corner of the screen, and the engine took that for its home | a window that covers its whole screen counts as full screen. 312 of 312 right |
| A program on a scaled desktop, a panel, a pulled edge, a stopped engine | see the list of results | right |

**What stays:** a button that is pressed within two thousandths of a second after a jump over half the screen can land at the old place, in a
Windows game whose window goes along. No hand does that. Under the glass, and when the mouse is passed on, that is right too. In our own
window, with the game's menu bar cut off, up to 19 dots of the game's real title bar can be seen above our window while the mouse is near its upper
edge (only programs that need the real mouse).

**A fault of the test and not of the engine:** the test mouse of the hidden desktop (KWin's own door for such programs, EIS) sometimes says "let go" up
to a second late, or not at all: 2 of 40 clicks, also without us. While a Windows game hides its pointer in its own full screen, a *jump* of the test mouse does not
move that pointer at all, also without us (`glass/novelplain.py`). The small steps of a hand do.

### A game in its own full screen

The engine finds out how the game stretches its picture, calculates that back and gives the true picture to the filter
(`shiocore/src/find.rs`, `stretch.rs`, `filters/src/undo.rs`). Every picture is checked in fields of 8x8 dots. Where the calculation does not
fit, the game's own dots stay. When the game draws every dot itself, nothing changes.

How programs stretch, seen with 14 ways of our test program and with real games:

| Program | Way |
|---|---|
| Direct3D 9 and OpenGL, one picture drawn on the whole window; DirectDraw `Blt` | straight lines, from the middle of the dots |
| A smaller screen with Direct3D 9 or 11 (GE-Proton) | soft at the edges of the dots, from the corner, mixed as light |
| A smaller screen with OpenGL or DirectDraw | straight lines, from the middle, mixed as light |
| A smaller screen with GDI, GDI `HALFTONE` | straight lines, from the corner |
| GDI `COLORONCOLOR`, Direct3D 9 with the point filter | whole dots repeated |
| A small Direct3D picture in a bigger window (DXVK) | blocks with soft edges |
| System 4 game | a curve (bicubic) |

Our test pictures against the true ones, 1920x1080: the game alone 28 to 37 dB, with ShioCore 45.6 to 46.5 dB. The way is found after 0.9
to 1.8 s, and all clicks were right. Filter and way back together take 2.4 to 4.4 ms.

### Quicker filters and less delay

| Filter, 1280x720 | before | now |
|---|---|---|
| CuNNy fast | 0.66 ms | 0.63 ms |
| CuNNy 4x16 | 1.66 ms | 1.36 ms |
| CuNNy 4x24 (the usual one) | 3.35 ms | 2.67 ms |
| CuNNy 8x32 | 23.7 ms | 9.45 ms |
| ArtCNN C4F16 | 2.78 ms | 2.63 ms |
| ArtCNN C4F32 | 22.2 ms | 18.9 ms |

Over a running game, from the game's new picture to ours: 16.7 → 1.3 to 2.3 ms at 60 Hz, 6.9 → mostly 1.1 to 2.3 ms at 144 Hz. Only measured on
the hidden desktop.

## 21. The choice of a graphics card

From 26 December 2026. This laptop has one card, so **two real cards were never tried**. What could be tried: the card with NVIDIA's software
(driver 620.85.02), and the processor as a second "card" with Mesa's software (26.3.3, `llvmpipe`), which takes the same way through EGL.

| Question | Answer |
|---|---|
| How are the cards listed? | EGL can say which devices there are (`EGL_EXT_device_enumeration`, `EGL_EXT_device_query`). The name comes from `EGL_RENDERER_EXT`, the lasting number from the place where the card sits (`pci-0000_01_00_0`). 50 to 70 ms, and longer when a card sleeps |
| How is one chosen? | the program names the device when it opens the desktop's display (`EGL_DEVICE_EXT` for `eglGetPlatformDisplay`) |
| Does the driver listen? | NVIDIA's does, with both of its Wayland parts (`egl-wayland` 1.1.24 and `egl-wayland2` 1.0.3). **Mesa does not** for a window on a Wayland desktop: it takes the desktop's card without a word. It listens to `DRI_PRIME=<number>`, so the library sets that too |
| The game's X server uses another card than the engine | the pictures go through memory (`above/pictures.rs`). Right, and a little slower |
| The chosen card is gone | a line in `engine.log`, and the desktop's card is taken |
| Measuring | `shiocore-screen measure CARD` measures only that card, and says so if it can't. The pictures of the settings page always come from the desktop's card |

147 checks right, none wrong (`cards/two.sh`, `cards/pick.sh`, `cards/jobs.sh`, `cards/page.py`), the page of the options with two pretended cards
in English and Spanish among them. Not known: what two real cards do with each other, and a real card from AMD or Intel.

## 22. Games from Steam on a small screen of their own

From 26 December 2026. Steam starts its games itself. With the line `shiomi --steam %command%` in a game's "Launch Options" it runs our program with its
own command behind it. That asks Shiomi, and becomes the game. Tested with Steam's own container (Steam Linux Runtime 4.0) and Proton 11.0, in
a folder of our own. **Steam itself was not started**, because it would have used the player's account. A small script takes its place and does
what Steam's log shows (`steam/like.sh`).

| Question | Answer |
|---|---|
| How long until the game is there? | 2.5 to 5.1 s from Steam's start to the picture |
| Do clicks land? | at most one dot beside |
| Does Steam see the end of the game? | yes, after 0.2 to 0.3 s |
| Shiomi does not run | it is started, hidden in the panel |
| Shiomi hangs, or its engine can't start | the game starts on the desktop. The longest wait is 18 s |
| The game is sent to Wayland by its own options | it is led back to the X server |
| Steam puts its old programs in front of `PATH` | they are not taken: Steam keeps the true `PATH` in `SYSTEM_PATH` |
| A program that the player added to Steam | has a number from 2^31 on, and Steam's links want it in a longer form. Both are known |
| Steam as a Flatpak | can't find Shiomi from inside its walls. Not solved |

72 checks right, none wrong (`steam/steam.py`).

## 23. How light it is, and what was found while measuring

From the night of 27 December 2026. The rule: whatever is added, the app stays light in every sense. So the version of 26
December, 06:07 ("before") was measured against the new one ("now"), each on a hidden desktop of its own, in the order before, now, now, before,
with no other test running. "%" is always of one processor core. The last measurement was on 27 December from 22:41 to 22:58, with the last version. Rows with a star are from the
version of 15:13 of the same day. What came after that has nothing to do with them, except the row about the card, see below the table.

| | before (26 December, 06:07) | now |
|---|---|---|
| engine, size of the program | 8.7 MB | 9.4 MB |
| app, size of the program | 37.1 MB | 37.1 MB |
| from the start to the first picture, six times | 198 to 269 ms, middle 243 | 205 to 295 ms, middle 226 |
| until the engine says that it is ready, two runs each | 217 and 227 ms | 222 and 221 ms |
| **picture stands still**: engine, KWin, X server | 0.0 / 0.01 / 0.0 % | 0.0 / 0.01 / 0.0 % |
| memory that only the engine uses, while it stands still | 42 MB | 42 MB |
| **quick mouse**: engine, KWin, X server | 1.6 / 4.2 / 1.3 % (another time 5.7 / 4.8 / 3.4, the computer was busy) | 1.8 / 4.8 / 1.4 % |
| **film** 1280x720, enlarged to full screen: engine | 9.0 and 10.4 % | 6.7 and 6.9 % |
| the same: KWin, X server | 3.3 to 3.7 / 3.9 to 4.9 % | 3.6 to 3.9 / 4.9 to 5.0 % |
| the same: time of the card for one picture | 1.9 and 2.5 ms | 2.1 and 2.2 ms |
| the same: from the game's picture to ours. The film makes 100 a second | 7.5 and 7.6 ms | 4.7 and 5.4 ms |
| the same: memory that only the engine uses | 53 MB | 53 and 57 MB |
| **our own small screen**, still: engine, its memory | 0.0 %, 42 to 45 MB | 0.0 %, 43 MB |
| the same, film: engine, its X server, memory of the engine | 4.7 to 4.9 / 2.7 to 3.1 %, 54 MB | 4.9 to 5.0 / 2.9 to 3.1 %, 54 MB |
| the same, memory of its X server after the film | 42 MB (another time 57 to 63) | 42 MB (another time 51 to 53) |
| * **WHITE ALBUM2** with falling snow in a window of 1914x1048, 6 to 18 s after the start, four runs each: engine | 7.8 to 9.3 %, average 8.3 | 8.0 to 10.9 %, average 9.7 |
| * the same, 14 to 28 s after the start, six runs each: engine | 7.3 to 8.1 %, average 7.7 | 5.6 to 6.4 %, average **5.8** |
| * the same: how busy the card is, all programs together, its power | 48 %, 35 W, with CuNNy 4x16 | **79 %**, 37 W, with CuNNy 4x24 |
| * WHITE ALBUM2 in its window of 1024x595, six runs each: engine | 8.0 to 11.8 %, average 9.2 | 6.8 to 8.1 %, average 7.3 |
| * WHITE ALBUM2 in its window of 1280x739, five runs each: engine | 8.9 to 12.6 %, average 11.0 | 7.2 to 12.3 %, average 10.3 |
| * the same: KWin, X server, average | 5.1 / 7.5 % | 5.8 / 8.4 % |
| * **delay**: from the game's picture to ours, vkcube, 60 Hz | 16.7 ms | 0.9 ms |
| * the same, 144 Hz | 6.9 ms | 0.8 ms |
| * the same until it is on the (hidden) screen, 60 / 144 Hz | 40 to 44 / 20 ms | 26 to 29 / 13 ms |
| **Shiomi** in the panel | 0.004 %, 20 MB | 0.003 to 0.004 %, 19 to 20 MB |
| Shiomi with its window open, and how long until it is there | 0.012 %, 74 MB (another time 92), 0.7 s | 0.010 to 0.011 %, 74 MB (another time 92), 0.7 s |

What is heavier now:
- **The first seconds.** The look for the true size of a stretched picture takes 2.4 % of a core in the first 6 to 18 s over a picture of 1914x1048, and 0.7 % over one of 1024x595.
  After that it is nearly nothing, and the new version is lighter than the old one.
- **The card, if the game's picture is nearly as big as the screen, but only for one day.** (Now it is lighter than before, see part 24.) The rule did not change: a filter may use 75 % of the time between two pictures (12.5 ms at 60 Hz). The old CuNNy 4x24
  was over that limit here and stepped back to 4x16. The new one is faster (12.2 ms) and stays. So the picture is the better one, and the card works more. In a film of
  1280x720 both use 4x24, and the card is equally busy (31 %, 15 W).
- **The X server.** The question whether a picture is finished costs it 0.4 % with a test program (see below), and over WHITE ALBUM2 it took 0.5 to 0.9 % more on average, in all three window sizes.
  KWin took 0.1 to 0.7 % more there. That is the price for the shorter delay. The engine itself became lighter by more than that in two of the three sizes, and by 0.6 % in the third one.

**The ways where the real mouse is in the game** did not exist on 26 December. They were measured from version to version, while the clicks were repaired (see "Clicks in 3D games that are slow"). The last version against the one of 20:09:
still 0.0 % in both. With the quick mouse 2.3 to 2.6 instead of 2.2 to 2.3 % (glass) and 8.2 to 8.3 instead of 8.0 to 8.3 % (window goes along), memory 42 to 45 MB in both. For a quick mouse the X server takes 9 % and KWin 15 % while the
window goes along, and 3 and 5 to 6 % with the glass.

**A trap:** the "share" of memory (`Pss`) can't compare two versions. It counts a library in parts, so it depends on how many other programs use it. In one hour it gave 53 to 110 MB for
the same engine. `light/light.py` and `light/real.py` count what only the program itself uses. Even that moves by some MB when another program begins or stops to use the same library. The only
number that nobody else can change is what the program has written itself: 25 MB while the picture stands still and 36 to 37 MB in a film, in both versions.

### What was too heavy or not smooth, and was repaired

| What was seen | Why | Now |
|---|---|---|
| Over a game with a moving picture the new version took 14 to 18 % of a core, the old one 10 % | the thread that finds out how a game stretches its picture compared the whole picture each time | it looks at a few places first, and closely only after 0, 10 and 60 s. The first minute costs 0.7 s of work instead of 2.0 s, each later one 0.07 s instead of 0.17 s. The same answer for 61 of 62 saved pictures, a better one for the last. One look takes 0.03 s, the longest 0.53 s, in a thread that lets everything else go first |
| In a film whose picture the game stretches, 20 % of the engine's work was waiting | the numbers of the check were read while the card still worked on them. NVIDIA's driver waits for that in a circle | only what the card says is finished is read |
| About once a second a film stood still for 8 to 39 ms | each picture of the game was made known to the driver anew (`EGLImage`). When NVIDIA's driver cleans up behind that, everything waits | a game draws into two to five places in turn. Each place is made known once and kept as long as the game uses it. In a minute of film one stop of 35 ms is left, and the X server has the same one without our engine (`light/xwait.sh`: 39 ms) |
| While the game's window goes along with the mouse, our picture was drawn 44 times a second although nothing changed | Wine paints its window again when it moves, and two pictures were only compared if they came from the same place of the screen | the place is counted from the game's window. 0 times, the engine takes 7.3 instead of 8.1 % |

### When is a picture of a running game finished?

With newer drivers ("explicit sync") a game hands its picture over **before** the card has drawn it. Xwayland puts it into the window at once
and passes the sign "finished" on to the desktop only. Whoever looks at the window, as we do, sees what lay in that place before: an older
picture of the game. Nobody noticed that with visual novels, because their pictures are finished at once. Over a test program that keeps the
card as busy as a big 3D game, 102 of 500 pictures were old ones, so the picture would jump back and forth.

What does not help: to wait some thousandths of a second; to ask the kernel (it says "finished" for each of these pictures); to look whether the
picture changed. `PresentCompleteNotify` comes one turn of the screen too late, `PresentIdleNotify` does not come for such pictures, and `Damage`
only tells of windows that can be seen, which would cost KWin work.

What does (`above/ready.rs`):
1. The X server's extension RECORD tells us of each picture that is handed over (`PresentPixmapSynced`), with its sign.
2. For each new picture we ask the X server for a copy of one dot in a window that nobody sees, "after this sign". The card then gives a sign of
   our own, and that wakes us. So nobody waits in a circle, and everything that the X server draws by itself is covered too.

The answer comes 0.13 ms after the picture is finished (0.84 ms at most while a second heavy program fills the card), and that is earlier than any
message of the X server. What it costs the X server: at 60 pictures a second 1.2 instead of 0.8 %, at 150 pictures a second 3.0 to 3.5 instead of
1.9 %. Only while the picture moves; a still picture costs nothing. If the X server or the driver can't do that, pictures are taken as before. The
engine tells it in its report (`"signs"`).

### Pictures that are too new

A game that waits for the screen draws up to four pictures in advance. It has up to five places, and nobody tells it that we still read one of
them. When **another** program keeps the card busy, our own work waits in line, up to 46 ms. Until then the game has drawn into the same place
again, and what we get is the picture from five turns later. After it everything would jump back.

- KWin itself never shows such a picture, because the game waits for KWin.
- A higher priority for our work on the card ("high" is granted by NVIDIA) changes nothing: a running piece of work is never interrupted.
- So the engine looks **after** the work. It leaves the picture out if all of this is true: the card needed longer than half a turn of the screen,
  the window shows another place by now, the game has used all its other places since, and none of the pictures in them is still unfinished. (The
  card makes the pictures of a game one after the other, so an unfinished one means that ours was not drawn over yet.) The next picture is
  shown instead. At most for 100 ms.
- The last condition came later. Without it a heavy OpenGL game at 144 Hz lost a third of its good pictures: 66 instead of 92 a second.

### How it was tested: the flash test

A test program changes its picture each time in a known order. A picture of the hidden desktop then says how far each shown picture is behind or
ahead (`light/kinds.sh`, `light/kinds_in.sh`). "Back" means that an older picture came after a newer one, which is what an eye would see.

| Over a running game | shown | back |
|---|---|---|
| before all this, Direct3D 9 with 3000 layers | 500 | 102 |
| 60 Hz: Direct3D 9 and 11, OpenGL, DirectDraw, with and without waiting for the screen, 0 to 3000 layers (15 kinds) | 243 to 463 each, gl with 3000 layers 154 | 0 |
| 144 Hz, the same kinds and GDI (20 runs) | 246 to 1158 each | 0 |
| with a second heavy program beside it | 394 | 0. Left out: 327 wrong ones and 81 right ones. 22 to 35 a second are left. Before: 20 to 55 of 60 a second were wrong |
| with slow filters (ArtCNN C4F32, CuNNy 8x32) | 320 to 773 | 0 |
| **on our own small screen**, 144 Hz, also beside a second heavy program (13 runs) | more than 28,000 | 0. There nothing can go wrong, because the game waits for us |

What is left: a game that draws far more pictures than the screen can show. Once in about 4,000 a picture is two pictures ahead. That is a few
thousandths of a second, and nothing jumps back. And a GDI game at 144 Hz: 2 of 1,000 pictures are half drawn. X11 itself sends such a picture
in parts, and it is the same on our own small screen.

### Other graphics drivers

- Mesa's own drawing with the processor (`engine/mesa.sh`): no signs there, so pictures are taken as before. All right.
- Mesa's "zink" on NVIDIA's driver (`engine/zink.sh`): the pictures of all games that use the card were **black** over a running game, in the version
  before too. The driver takes them without a word. Nobody has that by default, but it shows what a strange driver can do. So the engine now
  compares its first picture of each form with a copy from the X server, once, while it looks at the picture anyway. If it is another one, everything is
  copied from then on. The three programs that were black are right now, and on NVIDIA nothing changes.
- On our own small screen zink is right by itself, because Xwayland does not find it and copies.

### Pages with nothing but a few lines

The engine finds out from the picture itself whether a game stretches it, and from which size. A page that has only thin lines or tiles at regular
distances fits to many sizes by chance: dots that were only repeated do not show where everything is white anyway. The grid program in a window of 1280x720
was taken for a stretched 896x504, and a page of tiles in Luanti for 1024x576. Every dot is checked, so nothing broke. But the
picture was made bigger from too small a one, and lines of one dot become up to 40 % too thick then (calculated).

Now a piece of the picture only counts if something changes in a quarter of its dots or more, as in a drawing or in letters. Real games: 40 to 100 % of the pieces, the
plain title of Fate/stay night a third. Others only count if a soft way of stretching fits them exactly. And if dots were only repeated, the size has to fit at its own
place and at no other one between two repeated dots.

- 62 saved pictures: 60 answers are the same, 2 are right now and were wrong before (pages that are drawn dot for dot). One look takes as long as before
  (six pictures in turn, 25 times each: 337 instead of 333 ms together).
- 546 pages of lines, all sizes, all ways, only one direction: more than 11,000 wrong sizes fitted, and 840 are left. A size also needs the
  other direction and the shape of a picture.
- One long straight line runs through many pieces, and they are all the same. Such pieces only count once now. Before, the start page of the second Artemis novel (a white page with a
  sign on it) gave a wrong size, because one edge "said" the same six times. Now that page gives no answer, and the real pages after it the right one.
- For an old game with 800x600, Proton itself draws the picture in two pieces, each stretched a tiny bit differently. If such a page has only a few lines, its size
  can't be found, and the engine says so now instead of 1280x960.

### Traps of these ways

- Xwayland does all copies onto one window strictly one after the other. If a program is killed while it draws, its sign never comes, and all
  later answers wait behind it. The engine then takes a new window. Destroying the old one throws the waiting questions away.
- The number 0 on a line of signs is "given" from the start, and the X server does not take it.
- Before the X server answers anything, it writes down everything for RECORD. So after an answer the list only has to be read.
- A copy onto the game's **own** window would stop the direct way of its pictures. That is why the dot goes to a window of ours.
- A test that reads dots back from the card at once stops everything and makes the engine look worse than it is. The numbers here come from a
  way that reads later.
- Switched on and off 400 times: no file, thread or thing in the X server is left. The memory grows from 30 to 36 MB in the first 25 times and by
  0.2 MB in the next 75, in the version before too.

### The mouse, once more

- **The first turn.** A game that hides its pointer while a button is held and reads the raw mouse needs the real mouse. The engine learns that from the
  first such turn, which is lost. That happened again after each start. Now the engine tells the app after three turns (`Event::Turns`), the app
  remembers it and gives it back at the next start (`Options::turns`): the first turn is right, 1000 of 1000 (`LEARN=1 glass/ourscut.sh cut remember`).
  A novel that hides its pointer once is not remembered. The switch "Mouse" in the app overrules it, and touching it forgets what was learned.
- **On a desktop set to 125 or 150 %** Xwayland enlarges each step of the mouse and rounds it down, also without us (`glass/dragplain.sh`): pushed 750 and
  200, a game that puts its pointer back turns by 850 and 250, or by 1100 and 300. With our picture above it is the same. The raw mouse stays 750 and
  200, with and without us.
- **Slow turns with the switch on "Normal".** Each step of the mouse was rounded to whole dots of the game by itself, so turning one dot at a time gave
  73 to 146 % of the way. "Automatic" already added the parts up. Now both do: 99 to 100 % at 1 to 10 dots a step (`glass/slowturn.sh`).
- **The last step of a turn** sometimes reached the game only when the button was let go, in 2 to 3 of 100 turns. The engine put the pointer once
  more to the place where the game had just put it. So the game was told of two movements at the same moment, and Wine, which reads its messages while it
  writes, can leave the second one lying until something else comes. The rule since then: **one step of the mouse is one movement for the game.** 1 of
  700 turns is left (`glass/upplace.sh`), and each step costs the X server 3 instead of 6 questions.

### A crash of the desktop's X server

The worst fault of this part, found with a small 3D game for Linux (`others/look3d.c`). Every version before 27 December has it.

What happened: the game hides its pointer, puts it back to the middle, and the desktop's X server (Xwayland 26.1.0) ends with "Segmentation fault at
address 0x38". With it every program on that X server ends. It needs three things at once (`xwl_pointer_warp_emulator_maybe_lock` in
`hw/xwayland/xwayland-input.c`):

1. somebody holds Xwayland's mouse (`XIGrabDevice`), as we did over every running game,
2. the pointer is hidden,
3. somebody moves the pointer by naming a window, or by a distance. SDL, GLFW and every 3D game for Linux do that.

Xwayland then asks for the window below the player's pointer, and there is none, because the pointer is over our picture. It is a fault of Xwayland. But
nobody else holds its mouse for longer than a menu, so only we reach it.

**Games for Windows never reach it**, because Wine only ever names the whole screen (`XWarpPointer(root, root, …)`), and that is safe. So:

- The mice are only held over a window of Wine. Its sign is Wine's own driver `winex11` in the memory of the program (`/proc/PID/maps`), or the
  property `_WINE_HWND_STYLE` at the window. As long as the engine does not know the program, nothing is held.
- Every other program gets the real mouse (the glass, or its window goes along). That works for all of them, not only for the "deaf" ones.
- A distance (`XIWarpPointer` without a window) crashes it too. The engine never uses that.

A trap for tests: KWin starts a new X server at once, and a new connection then works as if nothing had happened. `glass/look3d.py` asks over a connection from
before, and counts "Segmentation" in the log of the hidden desktop.

### A real 3D game

Until this night only small programs of our own were 3D games. Now the free game Luanti 5.18.1 is one of the tests (LGPL, only in the test folder), both its
version for Linux and the one for Windows through Proton. A little world of ours writes down where the player looks, and which of 64 x 36 fields
of a page was clicked (`glass/luanti.py`). Without us one dot of the mouse is 0.2 degrees.

- **The version for Windows was right at once**, with the version of 26 December too: 0.2 in full screen and in the window, on our own small screen, at 1024x768 and
  1000x700, on a desktop set to 150 %.
- **The version for Linux turned by only 0.133 in full screen.** The small program `look3d` had not shown that, because it puts its pointer back. Real
  games for Linux (SDL) do something else: they hide the pointer, hold it in their window (`XGrabPointer` with `confine_to`), read raw steps and
  never put it back. And below the glass Xwayland makes the raw steps shorter too (`viewport_scale` in `dispatch_relative_motion`).

How the engine knows such a game now: its pointer is hidden, no button is held, and the X server refuses to give us the pointer (`AlreadyGrabbed`).
A menu does not look like that, because it shows its pointer. The engine asks 5 ms after the pointer was hidden, and again after 1, 2, 4, 8 … steps. Then the
mouse goes straight into the game's window, and each step counts in full.

**The X server forgets who holds the mouse.** As long as the game holds it, Xwayland locks the player's mouse in that window, so it never comes to an edge. But
each time the mouse leaves the window, and it does that for our picture, Xwayland forgets it. After that the mouse ran out at the edges of the game's own window, and up to
80 % of the steps were lost. There is a harmless way to remind it: a change of the window's input shape that adds nothing (`ShapeRectangles` with no
rectangle and "union"). The X server then looks at the hold once more. We send that 3, 30 and 300 ms after the mouse went into the game.

| Luanti for Linux, degrees for each dot | without us | before | now |
|---|---|---|---|
| full screen, 1280x720 | 0.2 | 0.133 | 0.2 |
| in our window | 0.2 | 0.2, sometimes 0.04 to 0.18 | 0.2 |
| on our own small screen | 0.2 | 0.2 | 0.2 |
| full screen and window, 1024x768 (another angle) | 0.2264 | not measured | 0.2264 |
| 1000x700 (another angle) | 0.2158 | not measured | 0.2158 |
| desktop set to 125 % | 0.2 | not measured | 0.2 |

### When our picture comes and goes

Three small faults, all only over programs for Linux. The first two were in full screen, because only for those programs the game's own window waits in the corner of the
screen below the glass:

- **A flash when the picture comes.** The game's window was moved into the corner 10 to 50 ms before our picture was there, so one could see it jump
  (`glass/flash.py`: at each of ten changes). Now it moves only after the desktop has drawn our picture (its message `frame`).
- **The mouse stayed behind when the picture went.** While the view turns, the mouse is hidden and locked in the game's window. That window went home,
  and the mouse did not. The first steps were lost, up to 100 %, and a click would have hit another program. Now our surface takes the mouse for a moment, puts
  it on the same dot of the game's window at home, and then the picture goes. The window is home before that too, so nobody sees it in the corner.
  It takes some thousandths of a second, and 100 at most. The same when the engine ends.
- **The mouse was moved a second time, to a wrong place** (found in the night to 28 December, in our window, not in full screen). A 3D game holds the pointer in its window. When that window goes home and the
  pointer would be outside of it then, the X server itself pushes it to the edge of the window. The engine took this for a movement of the game. It gives those on to the player's mouse, so the mouse went
  to a place beside the small window of the game, and the view did not turn any more until it was moved back. Now nothing but that one movement home may move the player's mouse while our picture goes away.

`LEAVES=26 python3 glass/luanti.py window full` switches the picture off again and again, or only closes the game's page, and turns the view right after it. With `EDGE=1` the mouse is near an edge of the picture
before, where the X server has to push. `glass/twice.py` reads in the engine's log how often it moved the mouse.

| | before | now |
|---|---|---|
| the mouse was moved twice, in our window, near the edges | 7 of 28 | 0 of 54 |
| the same, anywhere on the picture | not counted | 0 of 78 |
| the same, in full screen | 0 of 47 | 0 of 129 |
| all 110 steps of a turn were lost, game for Linux, both together | 2 of 88 | 0 of 212 |
| the same, game for Windows | 0 of 18 | 0 of 58 |

One run is not in this table: with four such tests at the same time, turns were lost in all four at the same second, also where our picture did nothing. A big job of another program had just begun, and for 15 seconds the whole
computer was slow. Since then `busy.py` notes in each long round how long programs had to wait, so that nobody has to guess.

When the engine is killed, the script in KWin brings the window home. The mouse can stay behind then.

### The last dot, when the game's window goes along with the mouse

Two of 947 checks of the long test were a dot or more beside the right place, both in our window. The reasons are all about order: the game's window and the
mouse reach the X server in two different ways, and the engine hears of both by a thread of its own. When the mouse rests, the engine puts the pointer
to exactly the dot that the picture shows. For that it has to know where the game's window stood **when the X server put the pointer there**.

- **An answer can come before an older message.** The engine asked "where is the pointer?", and the answer was there before it had heard of the last step.
  So it moved a pointer that was right already. Now the X server sends an echo right after its answer (a `ClientMessage` to ourselves). When the engine hears
  that, it has heard everything older. If something moved meanwhile, the answer is thrown away.
- **The mouse can go on before the pointer is moved.** Then it jumped back by some dots. Now the X server only moves the pointer if it still stands where
  the answer said. The plain request `WarpPointer` can check that. The newer `XIWarpPointer` forgets the right side (`xiwarppointer.c` compares with 0).
- **The mouse comes from our own title bar into the game with one jump** (a pen, a remote desktop, our tests; a hand makes many steps). The X server says exactly when it
  comes. But a timer of ours for the same thing came 2 ms later and noted the window's new place instead. In a picture that is only a little bigger
  than the game a wrong place looks right by chance: at 3 % bigger about 25 of 100 such clicks were beside, by up to 20 dots, at 11 % none.
- **The mouse comes back from another program that lies before our picture**, for example a small video window that always stays on top. The X server
  counted from where the game's window stood before, and could believe that the mouse was still on that program. The engine left the pointer
  alone then, and the click went to the video. But the script always puts the game's window where it belongs for the place of the mouse. So if it
  stands right for a mouse over the video, the mouse is really there, and if not, it only came from there.
- **A picture of 1278 or 1279 dots for a game of 1280** was the smallest size of our window, because our line around the picture hides a dot of the game's window as well.
  It only made the letters softer. Now the smallest size is the game's own.

All of this needs a desktop that is busy between two messages. `glass/busy.sh` makes that happen often: another program behind the game draws all the time.
| | before | now |
|---|---|---|
| 400 clicks, picture 1283 wide, busy | 7 beside | 0 |
| 300 clicks after small steps of a hand, busy: old answers that were noticed | none | 54, none was used |
| 200 jumps from our title bar, 1300 and 1318 wide, busy | 23 to 28 of 100 beside | 0 of 400 |
| jumps from a small window that stays on top to the picture beside it, busy | 1 of 200 went to that window | 0 of 280 |

It costs nothing more. With a mouse that sends 1000 steps a second the engine takes 7.3 to 7.7 % of a core while the mouse moves, before 7.5 to 8.4 %. With an ordinary mouse
(125 steps) it takes 4.2 to 4.4 instead of 4.3 to 4.5 %. KWin and the X server take the same. While the mouse rests, nothing runs.

### The corners of KDE

KDE opens an overview of all windows when the mouse is pushed into the upper left corner. That is switched on by default, also on this computer. A game in its own
full screen has peace from it, but over a running game our full screen had not: KWin only looks whether the window **with the keyboard** is in full screen
(`Edge::checkBlocking`), and that is the game's small window below our picture. No test had shown it, because a hidden desktop
without global keys (`--no-global-shortcuts`) never watches its corners. With `KEYS=" "` in front of `./lanes.sh` or `screen/up.sh` they are alive.

How a corner works (`screenedge.cpp` of KWin 6.8.4): it opens when the mouse touches its last dot twice, between 75 and 350 ms apart. After each touch KWin puts
the mouse back by one dot. If the mouse was more than 30 dots away meanwhile, the first touch is forgotten.

What we do (`above/corners.rs`): right after KWin has put the mouse back, our surface asks for "16 dots away" and "back again" in one go (`wp_pointer_warp_v1`). KWin does both
before it draws, so nobody sees anything, and it forgets the touch. The game never hears of it.

- KWin's own movements carry the time of the movement before. So a slow hand that goes one dot back is never taken for KWin.
- At an edge the mouse goes 31 dots along it and not into the picture. There it would belong to the game, and KWin would not let us bring it back.
- Where the mouse belongs to the game itself, we would hear nothing. So the 2x2 dots of each corner stay ours, and one more dot for each, 16 dots further inside, because
  KWin only lets us move the mouse as long as it is ours. Whoever comes into a corner is sent on to the dot beside those four. If KWin did not put the mouse back
  first, that corner does nothing, and it is given to the game for good. So after the first touch only the upper left one is left.
- The single dot only lets the mouse pass. At first it sent everybody one dot on, and a slow hand that moved exactly along the diagonal was sent back again and again and never came to
  the corner. Now that happens only if the mouse rests there for 0.02 seconds. A click there still reaches the game.
- While the mouse is on one of those dots, the X server's pointer stands where it was before. The engine must not take that for a mistake and "correct" it.
- **A click right on such a dot** was lost or landed wrong in about every third try if the button was pressed within 20 ms, or if the mouse had come there from the black edge beside the picture
  (`glass/helperdot.sh`). Two causes. The press was thrown away while the mouse "only passed". And when we did pass a click on, the mouse did not belong to the game any more, so
  the game's window went home between press and release. Wine counts the place of a click from where it last heard of its window, so (1587, 17) became (1276, 68). Now a press there counts like
  everywhere else, and **the game's window stands still as long as a button that we pass on is held**. That also protects the moment when our picture comes or goes: 180 clicks at
  a random moment within 0.7 seconds after switching, all right (`glass/switchclick.sh`). Left were presses 0 to 2 ms after a jump over half the screen. For games for Windows that is repaired too, see "Clicks in 3D games that are slow". For programs for Linux
  whose window goes along with the mouse, a press 1 or 2 ms after such a jump is still beside in 0 to 7 of 100. A hand can't do that: a mouse tells its step and its button in the same instant, and that is always right.
- On our own small screen nothing is needed. It is a real window in full screen with the keyboard, so KWin itself keeps quiet.

**Panels that hide themselves** use the same edges (`kde_screen_edge_v1`). `glass/hidden_panel.sh` with a small panel of our own (`hidepanel/`): over a game in full screen it is not seen, the mouse is
never over it, and all clicks near that edge reach the game, at the lower and at the upper edge, in all three ways of the mouse. In our own window it comes as always.

What is left: KWin draws a small blue glow, about 25 dots, while the mouse is near a corner that does something. It asks nobody. And an action that the player has put on a
whole edge, not a corner, can still open where the mouse belongs to the game itself. By default there is none.

### Pushed against the edge of the screen

Found while testing the corners, and older than them: with the glass (the real mouse in a small screen that Xwayland plays) a click was lost when the mouse was **pushed** against the right or
the lower edge before. A jump to the same dot was right, so no test had shown it.

While the mouse stands at the edge, KWin goes on telling the steps of the hand. Xwayland adds them to the place of the pointer without showing it, and the next click
goes to that place: pushed on by 275 dots it was 183 dots beside the game. On a real screen the end of the screen stops that counting. The small screen has no end of its own. Now it has one: a
fence for the pointer (`XFixesCreatePointerBarrier`) at its right and lower side. The X server only holds counted steps with it, never the real place of the mouse, and nobody has to be woken for that.

`glass/rimpush.py` tries all four corners and four edges by a jump, by pushing, by pushing and going back one dot, and by pushing and going away slowly. The mouse has to be exactly where the
hand has put it (at a corner that does something at most 2 dots beside), and the click has to reach that dot of the game. The other ways were right before too: while the game's window goes along, while we pass
the mouse on, and in the game's own full screen, with us and without us.

On our own small screen (`engine/inrim.py`) one click in 24 was lost at the lower edge. There the last step before the click was counted in the same way. Now the game is told its place once more
before a press, a release or a turn of the wheel, but only if the hand pushed and the mouse did not move.

### Clicks in 3D games that are slow

The long tests of 27 December had ten wrong clicks that nobody could explain: some dots beside or lost, and right when they were repeated. All were over programs of Wine, always shortly after something had changed, and
only when the computer was busy. Visual novels never had this, because there our picture has the mouse and nothing moves.

**The reason: Wine counts a click from where it believes that its window is.** The X server says where in the window the click was, and that is exact. A program for Linux takes it as it is. Wine makes a place on the screen of
it (plus the place of its window that it knows at that moment). When the game reads the message, Wine counts back (minus the place that it knows *then*). And it takes a new place of its window over only between two rounds of
reading. So:

> what the game hears = the right place + where Wine believed its window to be when it heard of the click − where it believes it to be when the game reads it

If the window is moved in the same round of reading as the click, **before or after it**, the click is beside by just that way. A test program that reads at once hides that. Real games read once for each of their pictures, and
not at all while they load something. So the grid program can be slow too since then (key S: it reads every 100, 33 or 16 ms), and with that the fault came each time: 7 of 25, 16 of 30 and 13 of 34 clicks were wrong, in situations
that had looked right before (`glass/moments.sh`).

What the engine does now (`knows.rs`, `clicks.rs`):

- **It asks the game's window whether it has read everything** (`_NET_WM_PING`, the question that desktops use to find programs that hang). Wine answers in the middle of a round, so it is asked twice. That only
  happens after the window was moved. While nothing moves, nothing is asked.
- **A click that we pass on waits** for the answer, and everything that comes after it waits behind it, so the order stays.
- **A click of the real mouse is held by the X server for us**: a passive `GrabButton` on the root window with a held pointer. When the answer is there, `AllowEvents(ReplayPointer)` gives the press to the game as if nobody had touched
  it. With a mouse that rests it takes 0.3 ms, because the game was asked long before.
- **After a click the window stands still** until the game has read that too.
- A game that does not answer for one second gets the click anyway.

**The second reason: Wine waits for the mouse itself.** When our picture had just come back, the game's window had the keyboard but was not the last one that came to the front. Then KWin tells it with the next click that it has
the keyboard (`Window::getMousePressCommand`, `isMostRecentlyRaised`). Wine takes that as a reason to stop until it can hold the mouse for a moment (`wait_grab_pointer`, a look every 10 ms), and it can't as long as the X server holds the
button for us. Now the script brings the game's window to the front by itself when our picture comes (`bringUp` in `above.js`), and KWin has nothing to tell any more.

**The third reason: for a moment nobody had the mouse.** Which parts of our surface take the mouse is a wish, and KWin only follows it when the graphics card has finished our newest picture. A tiny new window makes KWin look again whose
the mouse is. That could come too early, and then the mouse stayed where it was until the next step. In Luanti 6 pushes were lost in 3 of 96 changes. Now the engine asks again after 4, 8, 16, 32 and 64 ms, until the mouse has
come. Nine times in 96 the second question was needed, and nothing was lost.

**In the middle of a quick movement** (`glass/flick.sh`: 0.3 to 3.2 dots a millisecond, pressed and let go while the hand goes on). Without us, in visual novels, with the glass, and in all programs for Linux it was always exact.
But if the game's window goes along with the mouse, it is always moving at that moment, so in games for Windows **every** such click was beside. Now the press puts the window back to where it was at that moment, and the X server holds the
press until the game knows that. Once the game has the press, nobody can hold the letting go back. There the engine puts the window to where it was when the game read the last time, and that is right if the game does not read within
the next 2 ms.

**A click that is over before the game was ready for it.** While the X server holds a press, the window goes back to where it was, and so it may not lie under the mouse any more. If the button is let go in that time, KWin gives the mouse to
whatever is there now, and when the press was given on at last, it reached nobody: the click was lost (1 of 60 after a far jump). The X server's pointer can't tell us about it, because it is held too. But the mice behind it can (`XISelectEvents` for
each of Xwayland's own mice): they tell every step and every button at once. So if the button is up again when the game is ready, we do not give the press on. We take the click over (`AllowEvents(AsyncPointer)`: its end comes to us) and send
the game both parts, each at its own place. The X server tells the *newest* place of the mouse with the letting go and not the one from that moment, so the steps since then are taken off again. That is only done for a plain click with one
button. With a second one in it, the X server does it as before, and a button that is still down is always given on by the X server, so that a game can hold the mouse by itself.

A trap on the way: while we hold the button ourselves, the X server does not tell us a second time that it was let go (`FilterRawEvents`: "already delivered"). The engine believed for a while that the button was still down, and then it does not
change the way of the mouse. After a change to full screen the next click went to a wrong place in 7 of 26 tries. No test of single clicks showed it, only `glass/moments.sh early` with `SLOW=33`. So the end of such a click is now also taken
as "let go".

**Between press and letting go nothing moves without need.** If the mouse rests after a quick movement and its button is still down, the window stays at the old place until the mouse moves or the click is over. Before, it went to its new place in
between, and for about 4 ms the X server counted from a wrong one (1 of 50 clicks after a far jump: the letting go 273 dots beside).

**"I have read everything" comes a moment too early.** Wine answers the question while it is still reading. Once the window went on 1 ms after the answer, and the click that the game had not taken yet was 17 dots beside (1 of 40, the
computer was busy). Now the window waits 3 ms more.

**Only a program that understands the question is asked.** Such a question comes in the same way as "please close". All windows of Wine say that they understand it. A badly written program that does not could
take it for "close" and end: just that happened to a small test program of ours, which only pretends to be a game for Windows (`engine/fresh.py`). So the engine looks at what a window says about itself first
(`WM_PROTOCOLS`), once for each window. One that does not understand gets its clicks at once, as before.

**Pens and remote desktops tell places and no steps** (0 to 65535 across the screen). The engine took these for steps, so a click with a small movement counted as a long pull. Now it calculates the step from two places.

| the game's window goes along, game for Windows | noon of 27 December | now |
|---|---|---|
| pressed in a quick movement, game reads every 16 ms | 120 of 120 beside, 8 to 10 dots in the middle, worst 25 | 0 of 320 |
| the same, the game reads at once | 33 of 60 beside, worst 8 | 0 of 110 |
| let go in a quick movement, 60 ms or more after the press, game reads every 16 ms | nearly all beside, 8 to 10 dots in the middle | 19 of 108, most by 5 to 19 dots, two by 55 |
| the same, less than 45 ms after the press (hardly any hand is so quick) | the same | 51 of 67 |
| let go in a quick movement, the game reads at once | about half, worst 8 | 8 of 110, worst 7 |
| a far jump and the press in the same instant | 60 of 60 | 0 of 230 |
| the press 1 ms after a far jump | 56 of 60 | 0 of 100 |
| 2 or 3 ms after it | 3 of 60 | 0 of 100 |

**What stays:** letting go of the button *while the mouse is still flying* can land beside in such a game, by as much as the mouse moves in one of the game's pictures. If the mouse rests at that moment, as with every ordinary click,
it is exact. And a second button that is pressed while another one is held goes to the game at once, without that help.

And when the mouse goes over to the glass, once after each change to full screen and half a second after the last button, there are about 3 ms in which the X server counts it without the scale. A press in just these 3 ms lands
beside, and a single step in the same thousandth of a second is taken back. It came once in 26 tries, and then not once in 80 that were aimed at this moment, 40 of them with the version from before.

### Small things worth knowing

- **Wine keeps its pointer on the screen** when its window with the title bar covers the whole screen (a picture of 1920x1060 and a title bar of 20 on a desktop set to 150 %). The pointer
  then can't reach the black edge below the picture, in our full screen as without us. A test must not count that as a lost click.
- **A held turn in the "virtual desktop" of this computer's own Wine** runs away, exactly the same without our program. In an ordinary window of the same Wine it is as exact as with
  Proton (99 to 100 %, `glass/slowturn_wine.sh`).
- **What the toolkits do by themselves**, also without us: SDL leaves out the click that brings its window to the front. SDL 3 does not hear the first turn of a wheel that was only just plugged in. GLFW
  only tells of a movement when the place is another one.
- **One double click landed 46 dots beside**, 0.04 s after a jump, on a very busy computer (27 December, 14:29). It never came again in 240 double clicks and 1600 jumps. Most likely it was the reason from "Clicks in 3D games that are slow",
  which was only found that evening. Nobody saw it happen, so that is a guess.
- **A picture that is pulled out of its shape is not found.** A script gave the window of WHITE ALBUM2 a size that no player can give it, and 1024x576 became 1914x1029. The engine looks for smaller
  sizes only in their right shape, so it takes such a picture as it is. That is right and only costs more work for the card.

## 24. A picture that hardly gets bigger

The question was: if the game's picture is nearly as big as the screen already, is a lighter filter enough? The answer: yes, but only for "Automatic".

**The facts** (`filters/near.py`). Five real game pictures were made smaller by a small step, each filter made them big again, and the result was compared with the original. PSNR in dB and SSIM, higher is better.
The last two columns say how far the picture is from the one of CuNNy 4x24, of 255: the middle of all dots, and the one dot in 1000 that differs most.

| bigger by | filter | PSNR | SSIM | middle | 1 of 1000 |
|---|---|---|---|---|---|
| 1.0 | CuNNy 4x24 | 45.13 | 0.9986 | | |
| | none (Lanczos) | **the original itself** | 1 | 0.9 | 16 |
| 1.05 | CuNNy 4x24 | 41.53 | 0.9958 | | |
| | CuNNy 4x16 | 41.39 | 0.9955 | 0.7 | 9 |
| | CuNNy fast | 40.52 | 0.9950 | 1.0 | 16 |
| | Lanczos | 40.37 | 0.9934 | 1.2 | 20 |
| 1.1 | CuNNy 4x24 | 40.93 | 0.9954 | | |
| | CuNNy 4x16 | 40.79 | 0.9951 | 0.8 | 10 |
| | CuNNy fast | 39.85 | 0.9944 | 1.0 | 17 |
| | Lanczos | 39.33 | 0.9919 | 1.4 | 23 |
| 1.5 | CuNNy 4x24 | 36.23 | 0.9879 | | |
| | CuNNy 4x16 | 35.96 | 0.9869 | 1.1 | 17 |
| | Lanczos | 33.80 | 0.9728 | 2.3 | 41 |

- **Nothing gets bigger:** the game's own picture is the original, and every filter only moves away from it. So no trained model works then. That is also so if the place is smaller than the game's picture, for example a game that is bigger than the screen.
- **Up to 1.1 times:** 4x16 is as good as 4x24. Side by side, enlarged four times, nobody can tell them apart. It is 0.14 dB behind. The next lighter one, CuNNy fast, is 1.0 dB behind, so the rule stops at 4x16.
- **More than that:** as before.

**The rule** is `Filter::enough_for(times)`, one function without any graphics card in it. What counts is the picture that the filter really gets. If a game stretches a small picture over the whole screen by itself, that is
the small one (part 20), so there the full filter works although the game's window is as big as the screen. "Automatic" is `Filter::default()`; a filter that somebody chose by hand is never changed.

**Tested** (`engine/enough.py`, both ways, 25 checks each, all right): seven sizes from 1.0 to 1.5 times with "Automatic", five with a filter chosen by hand, three with another automatic one. At 1.0 times our window shows the game's picture dot
for dot, 0 values differ. A window that is pulled across the border thirty times stays right, and nobody is told that a lighter filter works, because nothing is wrong. Four tests with games that stretch their picture (`AUTO=1`): 57 of 57.
**What it saves** (`light/wa2big.sh`): WHITE ALBUM2 with its falling snow in a window of 1914x1048, made as big as the screen. Twice, in the order before, now, now, before:

| | before | now |
|---|---|---|
| time of the card for one picture | 6.1 to 6.4 ms | 3.2 to 3.5 ms |
| how busy the card is, all programs together | 45 to 52 % | 38 to 39 % |
| power of the whole card | 69 to 73 W | 37 to 46 W |
| engine, processor | 7.8 to 9.0 % | 8.0 to 9.2 % |

The card ran at its full speed that evening. In the afternoon it ran slower, and then the same work kept it 79 % busy, and 48 % with the lighter filter. A game with a still picture costs nothing in both, as before.

The bigger model is only loaded when it is needed for the first time. That takes 0.04 to 0.06 seconds, and until then the lighter one works.

## 25. Every desktop of Linux

Until 29 December our picture could only lie over a running game on KDE. What was found on the way to the others (`linux/desks` in the test folder starts each of them hidden, in a container):

**The picture**

- Desktops with layers (wlr-layer-shell) are nearly the same as KDE. GNOME and everything without Wayland get a window of the X server instead. It has to be `override_redirect`, stays on top by itself, and its
  part for the mouse has holes where the game's windows are, so that the X server still finds the game under the pointer.
- gpui stops drawing a window of the X server that is fully covered, also one whose shape is empty. Shiomi's bar then never came back. A shape of one dot helps.
- Hyprland and COSMIC call every window "tiled", also a floating one. Hyprland takes "not maximized" the other way round. So a size is only taken from the desktop after it has stayed the same for half a second.
- Behind niri every window stands at 0,0, and nobody knows its real place.
- **As a window** (since the evening of 29 December) our picture is still one surface over the whole screen, and what is not our window is see-through. A layer has to lie over the windows then, because only KWin can be asked to put a
  low one right above the game. Desktops without see-through windows (i3, Openbox) get a window that is cut to our frame. MATE does not draw again what was under the part that is cut away, so that is only done where nothing else works.
- **While another program is in front** (since the late evening of 29 December) the picture stays on GNOME and on every desktop without Wayland. Without Wayland our window is put right above the game's
  frame. Xfce draws the part named in `_NET_WM_OPAQUE_REGION` above everything, whatever the order is, so nothing is named there meanwhile, and one dot aside and back makes it paint anew. GNOME keeps
  a window that looks after itself above all others, so there the picture moves into a window that belongs to the game's one (`WM_TRANSIENT_FOR`). That one may not reach under GNOME's bar: GNOME would
  push it down by the height of the bar. Marked as full screen it stands right, but then GNOME lifts it together with the game above the program in front. So it only fills the rest of the screen, and
  our picture lies in it as an inner window that is cut off at its edge. Sway puts such a window in the middle, and on Sway and labwc an engine that draws as a window of the X server hides the program
  in front, so there and on the others with layers it still goes away. Cinnamon's window manager (Muffin, alone and without a graphics card) keeps the first kind above all others too, and
  with the second kind the whole screen is white, although our window has the right picture in it. Why is not known, so there it goes away as well. i3 does not lift the window in front above its neighbours, and then the picture goes away too (`Above::would_hide_others`).

**The mouse**

- While the engine holds the mice (`XIGrabDevice` for each of them), the X server tells only the engine where they are, and the pointer that the game sees stands still until the engine moves it.
- Xwayland adds the last step of the mouse to the new place when the pointer comes into another window. So the place is told twice.
- Wine gives a click to the window that last heard of the pointer. Where the order of the windows is wrong (niri, Wayfire) it has to hear of a movement first.
- At the edges of the holes GNOME says that the mouse left and came. The engine waits 3 ms before it believes that.
- **Clicks for programs of Linux:** SDL 3, GTK, Qt and Electron only believe the devices of the X server. XTEST presses the buttons of such a device. But Xwayland passes the presses of its first pointer on to the
  desktop, and GNOME asks the player about it. A pointer that a program adds (`XIChangeHierarchy`) stays inside the X server, and its XTEST device can be named directly in the request. SDL 3 only listens to
  the newest pointer, so it has to be moved along from the beginning, and it may not stay behind: the X server does not take it away when its program is gone.
- **Pulling with a held button** in such a program ended at the edge of the hole on Sway: there the pointer goes from our window to the game's, Sway says so although a button is held, and Xwayland lets all
  buttons go when a pointer comes in. So our window has no hole as long as a button is held that was pressed beside it. The game does not need one then, because the X server keeps a pressed pointer with its window.
- `sprite_check_lost_focus` in Xwayland: as long as the player's pointer is over a surface of Wayland, the first pointer of the X server is over nothing, wherever it is put. That is why this only works under a window.
- Xwayland's crash of part 23 needs a moment without any window under the mouse. With our picture as a window there is one, except when the mouse leaves. A program of Linux that hides its pointer gets the mouse back at once then.

- **A click that brings the game back** (told by a player on Linux Mint, 30 December 2026). On Cinnamon our picture goes away while another program is in front. The click on the game's own title bar brought it back in the
  middle of that click, and the engine took the mice. So the desktop never heard that the button was let go, and the window hung on the mouse. The same with a click in the game: 7 of 20 presses of 90 ms or more. Now our
  picture waits until the button is let go (`Above::is_pressed_elsewhere`).
- **Screenshot tools and menus** take the keyboard and the pointer of the X server for themselves. But that pointer stands where the game has it, so the box of `gnome-screenshot -a` was drawn somewhere else and too small. When
  a program takes the keyboard, the game's window is told (`FocusOut` with the mode "grab"), and then the engine lends it the mice (`Above::lend_mice`). If a game takes the keyboard for its own window, nothing is told.

- **A menu over the whole desktop** (KDE, seen with a menu made with Quickshell). It lies above everything, also above the panel, and takes the keyboard. So a click on the panel only closes the menu, the game is in front again
  at once, and our picture was above the panel 30 to 50 ms later. A second click on the panel was never possible. A game in its own full screen without us does the same. Now `above.js` remembers that such a menu was in front. If
  it goes while the mouse is over the panel, the panel stays above our picture until the mouse leaves it.

**The keys** (without Wayland Shiomi asks the X server for its keys)

- A menu on the Super key makes them deaf. Cinnamon holds the whole keyboard while Super is down and hands the next key on, but only to the window in front. So Shiomi asks for its keys there too. Xfce with the menu
  on Super gives the next key to nobody at all. Only the raw keys (`XI_RawKeyPress`) still come, so with XInput 2.1 those count, and nothing but our own four is looked at.
- Ctrl is no good for a key of ours: visual novels skip their text as long as it is held.
