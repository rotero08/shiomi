# What is still open

Begun on 28 December 2026. Each line says what happens, when, and what is known about it. What is open on Windows stands at the end.

## Found in the last long test round

The round of the night of 28 December, 01:49 to 04:39, with exactly the programs of the package from 01:48: 3,189 checks right, 11 wrong, and the twelve real games all right in
both ways. On our own small screen (the way for Shiorin) nothing was wrong. All 11 belong to the way over a game that already runs. Except for the turned screen each part ran once
more and was right then, so these come rarely. **Why they come is not known**, nobody has looked into it.

| Part | What was wrong | Once more |
|---|---|---|
| `m-g3` | 1 of 63 places in our window was 24 dots of the game off | right |
| `m-g4` | 1 of 63 places in full screen was 65 dots off | right |
| `m-g5` | 1 of 63 places in our window, with a cut menu bar, was 19 dots off | right |
| `m-learn-whole` | 1 of 63 places in full screen was 547 dots off, while the engine was learning the game | right |
| `m-gtk-full` | 1 of 300 clicks in a GTK 3 program was wrong | right |
| `m-views-glass` | 1 of 12 views turned by a wrong amount | right |
| `m-monkey-glass` | 1 of 211 random actions: a click while the view was turned with small steps (it says so twice). The number of the order was 11479 | right, with another order |
| `b-scale15` | desktop at 150 %: 1 of 50, a click at the edge while the game holds the pointer and reads the raw mouse | right |
| `b-turn` | the screen turned by 90°: 2 clicks. Once more on 28 December at 07:03: 5 wrong, and after turning back Wine had lost the game's window for good. Both are known and happen without us too (`FINDINGS.md`, "The desktop's screen changes") | wrong, as always |

To look at one again: `python3 busy.py read out/busy.txt FROM TO` says whether the computer was busy at that moment, `python3 glass/twice.py LANE` whether the mouse moved twice.

**After others tried it (30 December 2026)**

- Linux Mint, once: "the game was on top of the screenshot tool". Not seen again on a whole Cinnamon with `gnome-screenshot` (its window, the whole screen, an area) and Flameshot. What was wrong with an area is repaired, see `FINDINGS.md`.
- KDE, a menu over the whole desktop (not KDE's own), then a click on the panel: repaired where our picture lies over the game, see `FINDINGS.md`. The first click still only closes the menu, because the menu takes it. On our own
  small screen nothing is done about it: that is an ordinary window in full screen, and there every program behaves like this.
- Without Wayland a click that comes 80 ms after another program was clicked can be lost. It was so before too.

## Known, with a reason

**The mouse, over a game that already runs**

- A slow 3D game for Windows, in the way where its window follows the pointer: if the player lets go of the button while the mouse is still flying, the last place can be some dots off.
- A second button that is pressed while another one is held goes to the game at once, not at the exact place of the first.
- When the engine changes from the following window to its own glass, there are about 3 ms in which a click can go to the wrong of the two.
- Programs for Linux in the following way: a press 1 to 2 ms after a far jump of the mouse is off in up to 7 of 100 cases. No hand does that.
- "Mouse: Automatic" without the glass: the first one or two steps of a turning view are shorter, until the engine has learned the game. The first held turn is lost once for each new game. On Windows that was so again after
  every rest of the mouse, and it is repaired there (`crates/windows/src/engine/turning.rs`). **Whether it is the same here was not measured**, and the same small part could be used.
- A film that a game shows in a window of its own (KiriKiri Z) only gets the plain filter over a running game. On Windows it gets the same one as the picture.
- A Windows game that holds its *visible* pointer and reads the mouse directly while a button is held only turns with the glass.
- A game that reads the mouse directly and never holds the pointer needs "Mouse: 3D".
- For programs for Linux "Hide the pointer after …" and "Size of the pointer" do nothing.
- If our program is killed, the mouse can stay behind until the game lets go of it.

**The picture**

- With a cut menu bar in a window, up to 19 dots of the game's own title bar can be seen.
- A game that draws far more pictures than the screen can show: about once in 4,000 pictures one is two pictures ahead.
- Old games that draw without the graphics card, at 144 Hz: 2 of 1,000 pictures come half finished. The X server gives them like that.

**The desktop**

- KDE's live corners: the blue glow is drawn above our picture, and 2×2 dots in such a corner belong to the desktop. An action on a whole edge can open.
- On Sway, Hyprland, labwc, Wayfire, niri, COSMIC, Cinnamon and with a Plasma older than 6.5 the picture goes away while another program is in front, also as a window. On desktops that put windows side by side (i3) too, if it would hide that program. On KDE, GNOME, Xfce, MATE and Openbox it stays.
- As a window behind niri a part of the game can be seen beside our picture, because niri tells nobody where a window stands.
- The Linux download needs a processor of Intel or AMD with 64 bit, and the usual C library (glibc 2.30 or newer, from 2019). So it does not start on Alpine or on ARM. NixOS needs its own helper (`nix-ld`) for such files, as for every downloaded program.
- On niri programs for Linux that run already need the small screen of their own. The engine says so.
- Outside of KDE: a program for Linux that asks where the pointer is while a button is held (`XQueryPointer`) gets the right place, but hears of no button there.
- Outside of KDE: if the engine itself crashes over a program made with SDL 3, that program does not hear the first click afterwards.
- Programs that open a Wayland window of their own are not seen at all.
- A screen that is turned by 90°: Wine itself puts its windows wrong there, without us too.
- Games in the "virtual desktop" of this computer's Wine.
- A game from Lutris with "a small screen of its own", while Lutris is open already: the open Lutris starts it, so it may come up on the desktop instead. Not tried.

## Never tested

- The real screen: the true delay, and a screen with a variable rate.
- AMD and Intel cards. Only their drivers were tried, without the cards. Two real cards in one computer.
- Steam itself. Its container and Proton were tried without it. Steam as a Flatpak can't find Shiomi.
- Other desktops than KDE with a real screen, a real mouse and on a real login. They were only tried hidden, each without its panels, with
  test programs. On those without Wayland the graphics card was only tried for films, not together with the mouse.
- "The screen does not turn off" on Xfce, MATE and Cinnamon: we ask the X server for it, which counts for the screen itself. Their own programs that lock the screen may not care.
  On GNOME it was tried with a stand-in for its session, and it ended when it should.
- A rootful Xwayland (a whole X screen in one window) ends when our engine holds its mice. It is a fault of Xwayland, and nobody plays in one, so only our tests have to know: they use a
  real X.Org server.
- Japanese typing with IBus. Touch screens and pens.
- Many real 3D games. Only one was played (Luanti), the others were test programs.
- Hours of real play.

## Windows

**Known, with a reason**

- In our own window: a window of another program that always lies on top of a corner of ours can leave a small strip of the game where clicks do nothing, if there is no place at all where the game's own window is hidden and free. Since
  28 December, 20:00 it goes to such a place when there is one.
- A question box that the player pushes over the edge of the screen stays at the edge in our picture, but its real window goes on. When they take it again there, it only follows the hand after that way back.
- When our window hangs deep under the taskbar, up to two rows of dots directly above the taskbar do not hear the mouse.
- Two screens of different height: our window can hang over a place that is on neither of them. If the game's own window comes to lie there, the pointer cannot reach that part of the game.
- Two screens with different sizes of the desktop: on the way from one to the other an old game's own window can be seen beside ours for a moment, because Windows does not let it stand everywhere (`WINDOWS.md` part 10).
- An old game of 1280×720 on a laptop with only one screen of 1920×1080 at 150 %: Windows lets no window be higher than the desktop and cuts its lowest 39 rows off. Seen without us too (`vm/look/cut.py`), and not at 100 or 125 %. WHITE ALBUM2 goes
  to its own full screen there, and ネコぱら makes its picture smaller, so both lose nothing. In every such case the game's window is as big as the screen, so our picture is always the full screen and never a window. Ideas: start such games with
  `__COMPAT_LAYER=HIGHDPIAWARE`, then Windows leaves them as they are and we make them bigger (but without our picture the game is small then, so that is not decided). Or give the window its missing rows back (`SWP_NOSENDCHANGING`), but nobody
  knows for sure how high it wanted to be.
- A first screen of 1920×1080 at 175 %: an old game of 1280×720 is wider than all of it (1097×617 dots are left), with and without us. Clicks land right, but a game that stands still never draws what hangs out of the screen.
- Two screens, and a program that only knows the size of the first one, on a second one with a smaller size (125 % and 100 %): Windows makes its window smaller than the game's picture (1024 dots for 1280). So about every fifth dot of the game
  cannot be hit, the click is heard one dot beside. Without us it is the same.
- A desktop with 125 % and more: while the mouse moves, an old game can hear the dot beside. Windows does the same without us. Each click is exact, and 30 ms after the mouse has stopped the game knows the exact place.
- A game whose picture is as big as the screen cannot hear a place outside of it, because the real pointer stops at the edge of the screen. Without us too.
- The first two or three movements of a tablet that says places but does not call itself a pen can jump.
- A game that runs as an administrator needs the engine as an administrator too. It says so.
- A game with a menu bar of Windows that was made as big as the screen with its own button: its picture is not made sharp, because Windows has stretched it by itself.
- While somebody types Japanese, a click on a dot of the game whose real place lies under the list of suggestions goes to that list.
- In games that draw their text field themselves, the list stands at the wrong place for the first letter of the first word, because nobody knows the place before.
- With "bar always" the small number in the corner takes the clicks at its place, and so does a note of ours while the bar is open.
- An account name of Windows with very many Japanese letters can make the way to the socket longer than Windows allows (108 bytes).

- **A game that takes the screen for itself** (the old kind of full screen) cannot be made bigger, because Windows shows nothing else meanwhile. The app tells the player to choose "window" in the game. Magpie cannot do it either.
- A game that only gives the screen another size, for example 800×600, stays under our picture, but then the monitor makes it bigger and not our filter. Idea, not built: give the screen its size back and enlarge the game's small window.
- With a 3D game that puts its pointer back, the first two answers of the game are needed to know it. So in the very first turn up to four movements count less than the hand moved.
- A game that could not be made big still gets into the app's list of games.
- `remove.exe` leaves itself (0.3 MB) in the folder for temporary files, because Windows does not delete a program that runs. The version number in Windows' list of apps stays the one of the first installation when Shiomi updates itself.

- **Four minutes that are not explained** (29 December, 02:24:47 to 02:28:45, a test Windows that had run for exactly 15 minutes): two groups of tests went wrong. Our program did not answer for 5 seconds, twice, the test game showed no clicks and no
  turning, and one of my tests waited for 200 seconds. Each group had a new engine and a new game, and the test computer had to wait for the laptop only 16 seconds in that whole hour. After that everything was right again, also the same groups. The best guess is the disk of the test computer: the engine,
  the game and the test all write or read their records there. That is only a guess: Windows wrote its summary about the disk at 02:24:52, and nothing in its records names a fault. `look/fifteen.sh` watches the disk around the 15th minute, but it has not come that far yet (its parts before that need the old engines, which are cleared away). If the disk is not
  the reason, look at our main thread.

**Never tested**

- A real graphics card, so nothing about speed, also not of films. A real screen, a quick one. Games that take the screen for themselves may behave in another way there.
- The full screen of 装甲悪鬼村正: its settings speak of one, but no key and no click brought it. A game made with System 4 and a novel made with Artemis do not react to Alt+Enter either.
- Windows 10 on a real computer. What was seen in a test Windows 10 stands in `WINDOWS.md`, part 9. Its list of suggestions is another program and may stand elsewhere, and it cannot switch off
  the yellow line around a window that is being recorded (that window lies hidden below our picture). Windows 11's round corners (the test Windows shows none).
- Other programs for typing Japanese than the one of Windows (Google's, ATOK).
- Notes in the corner and the display of the volume over our picture: the test Windows shows neither. The list of suggestions is the same kind of window, and there clicks land right.
- Pens, touch, Remote Desktop.
- Three screens. Real several screens (two were tried in a test Windows, `WINDOWS.md` part 10).
- Two screens with a program that knows the size of each screen and makes its own window bigger by itself when it goes to the other one.
- **Windows, the big key twice at once (seen 30 December 2026, not explained):** in the test Windows, the second press sometimes did nothing when it came right after the game got big (4 of 12 runs of the test `starts`, mostly on a hot and busy computer). Pressing it again was not tried. It is not new: the version before did the same.
