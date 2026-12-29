# Shiomi for Windows

Begun on 28 December 2026. Three words are used with care: **tested** = seen running. **read** = found on a page or in source code,
not run. **idea** = nobody checked it. "Test Windows" is a real Windows 11 in a virtual machine (24H2, for tests, 90 days). It has no real graphics card. There are two of them, so
that two tests can run at the same time.

## 1. What it should be

It works like Magpie: the game already runs, and a key makes it bigger. The player should hardly notice it, as if the game simply ran like this. The engine is a part of its own without the app, everything is
our own code in Rust, it stays light, and it should be at least as good and as quick as Magpie. The app looks the same as on Linux.

**The version for Linux must not suffer.** It is built and tested as before, with the same files. What both systems need stays in one place.

## 2. The parts, and what happens to them

| Part | On Windows |
|---|---|
| `crates/shiocore`, the library | the same. Only the socket and the start of the engine have two versions, in `system.rs` |
| `crates/filters`, the filters | the same models, the same steps, the same order. Only the part that talks to the graphics card is written a second time, for Direct3D 11 |
| `crates/screen`, the engine | only for Linux (Wayland and X11). Windows gets an engine of its own: `crates/windows`, the program `shiocore-windows.exe` |
| `crates/look`, buttons and texts | the same |
| `crates/shiomi`, the app | the same pages. The key, the panel, the start of games, the folders and "Start with the computer" get a second version |

**There is one way instead of two.** On Linux a game can run on a small screen of its own, or it is already open and our picture lies over it. Windows has nothing like the
first one, and nobody needs it there: every game is an ordinary window, and the player's real mouse can be used (see below). So Windows only has the second way, the one of
Magpie. "Start the game" in Shiomi starts it and makes it big as soon as its window is there.

## 3. How it will work

| | How | Known from |
|---|---|---|
| The game's picture | Windows.Graphics.Capture, one for each window of the game. From Windows 10 version 2004 on without the pointer in it, from Windows 11 on without the yellow edge. On 10 our picture covers that edge | tested on 10 and 11 |
| If a game does not allow that | the old way (`BitBlt`). Slower, but it works for old games | read |
| The filters | Direct3D 11. Every Windows 10 and 11 has it. CuNNy's files are already written in its language (HLSL) | tested |
| Our picture | a window above the game that takes neither keyboard nor mouse, shown by DXGI's quick way (flip model) | tested |
| The mouse | the real pointer stays inside the game's own window, at the dot that belongs to the place in the big picture. Windows does not show it, we draw it. So every click is a real click, for every kind of program | tested |
| Boxes and menus of the game ("Quit?") | they get bigger too and stand where they belong, as in our version for Linux | tested that each one can be captured. Magpie leaves them small |
| Keys | `RegisterHotKey`, by the engine itself, and only while the game is in front | tested |
| Between app and engine | the same lines of JSON over the same kind of socket. Windows has it since 2018 | tested |

**The mouse is where we can be better than Magpie.** Magpie changes the speed of the mouse in the settings of Windows while the picture is big, so that the hand does not feel a
difference. That setting only has twenty steps, so it never fits exactly, and when Magpie crashes it stays changed. Two ideas without this setting, to be proved on a real Windows:

1. We hear every movement before Windows does it (a "low-level mouse hook"), count it in dots of the screen, and put the real pointer exactly there. The question: do 3D games,
   which read the mouse directly, still hear everything?
2. The same, but we let the movement through and hold the pointer at the right dot at the same time (`ClipCursor`). Then the direct way stays open in any case.

With both our pointer moves in dots of the screen. In Magpie it jumps in dots of the game, so with a small game you see it hop.

**The first idea works, and the second does not** (part 4). So that is the way.

**After a crash** nothing may stay changed: no hidden pointer, no held mouse. Windows does that by itself (tested), so the second process that was planned here is not needed.

## 4. What must be proved first, on a real Windows

As with Linux: small test programs, then the numbers go into this document. Only then we build.

| | Question | Why it matters |
|---|---|---|
| 1 | Both ideas for the mouse: exact at five sizes? Do 3D games still turn? What does a quick mouse (1000 and 8000 reports a second) cost? | "as if the upscaler was not there" |
| 2 | Does the capture bring the picture of old games (GDI, DirectDraw, Direct3D 9) and new ones? More than 60 pictures a second? How late? | every game needs it |
| 3 | Games made with KiriKiri (ネコぱら and many others): their window belongs to an invisible one, and the capture refuses such windows. Magpie changes a sign on the window for that | many novels are made with it |
| 4 | A desktop set to 125 % or 150 %: Windows itself makes old games bigger and blurs them. Do we get their own small picture? If not: Shiomi can start a game with this switched off (`__COMPAT_LAYER`) | most laptops are set like that |
| 5 | Boxes and menus of the game: can each be captured and shown at the right place? | visual novels ask all the time |
| 6 | Games in their own full screen | as on Linux |
| 7 | A game that was started as administrator: Windows keeps us away from it. Shiomi has to say so, and offer to start itself like that | old games often do it |
| 8 | We are killed: is everything as before? | nobody may lose the mouse |
| 9 | The window toolkit (GPUI) on Windows 10 and 11 | the app |

### The answers, seen in the test Windows on 28 December 2026

The programs lie in `~/vn-test/upscaler/windows/proof`, the tests in `…/windows/vm/*_test.py`. These first tests ran as an administrator. Only the mouse (three sizes, 45 of 45) and the boxes were done again as
a normal user. The engine itself, which does all of this now, has only been tested as a normal user (part 10), except where an administrator is named.

| | Answer |
|---|---|
| 1, exact | **Yes, with the first idea.** At five sizes 79 of 79 clicks hit exactly the right dot, and after every movement the pointer stood where it belonged. The second idea (hold the pointer with `ClipCursor` and open it again) fails: Windows moves the pointer only after the fence is open again, and 3 of 79 clicks were right |
| 1, 3D games | **Yes.** What the hand moved arrived complete in a program that reads the mouse directly (`WM_INPUT`): sent 32/234, heard 32/234, the same in all cases |
| 1, quick mouse | 1000 reports a second: 29 millionths of a second each. 8000: 3 each, nothing got lost. In the virtual machine. Not measured on a real one |
| 2, how many | 62 pictures a second of a film with 64, but only with `MinUpdateInterval`, which exists since 24H2. Without it 31. A still game sends exactly one picture |
| 3 and 5 | **All can be captured**: question, file window, name window, menu, even the small yellow helps. Windows refuses them at first ("Could not capture the given window"). With the sign `WS_EX_APPWINDOW` on the window it works, and the sign can be taken away again right after the start of the capture. So nothing stays behind |
| 4 | Windows blows an old game up and blurs it before anybody can take a picture (at 150 % the picture is 1922×1099 instead of 1282×772, and a part of the game does not even fit on the screen). With `__COMPAT_LAYER=HIGHDPIAWARE` at the start of the game it stays sharp, 1280×720. **Since noon our engine takes Windows' stretching back by itself**, see part 10 |
| 6 | A window as big as the screen: yes, that is what nearly all games do. The old kind, where a game takes the screen for itself: our picture cannot be seen above it, so the engine steps aside as long as that lasts (part 10) |
| 7 | **Yes, it can be told exactly.** Windows refuses any message to such a program ("access denied"), so the engine asks once and says a clear sentence. If the engine is an administrator too, everything works |
| 8 | **Yes.** Killed while the pointer was hidden: it is back at the first movement of the mouse |
| 9 | Yes, on both. Windows 10 does not know the colour of our title bar, there it is black |

**The filters:** all of them work. On the RTX 4070 (in Wine, with the finished shaders) 25 of 32 pictures are the same as on Linux, dot for dot. The other seven differ by 1 to 3 of 255 in at most a quarter percent
of their dots. In the test Windows a program draws instead of a graphics card. It rounds in another way: up to 4 of 255 for one filter, up to 15 where four work one after the other.

**The filters load at once.** Microsoft's compiler needs very long for them, so all 71 shaders are finished before, with that same compiler, and are a part of the program (`crates/filters/finished/windows.bin`). Each one is
found by a number that comes from its text. After a change of a shader `examples/finish.rs` has to run again in a Windows (`finished.sh`, 30 seconds), and a small test says so. A shader that is missing there would be
compiled as before.

| Filter | compiled when it was needed | finished |
|---|---|---|
| CuNNy fast | 0.5 to 0.8 s | 0.001 s |
| CuNNy 4x16 | 2.5 to 3 s | 0.006 s |
| CuNNy 4x24 (the default) | 7 to 10 s | 0.013 s |
| CuNNy 8x32 | 29 to 40 s | 0.039 s |
| ArtCNN C4F16 | 15 to 23 s | 0.008 s |
| ArtCNN C4F32 | 74 to 79 s | 0.028 s |

The price: the engine's file has 6.8 instead of 4.5 MB on the disk. Packed for a download these shaders have 0.8 MB.

## 5. Steps

1. **Light parts, here on Linux, without any Windows.** Done.
2. **A Windows in a virtual machine.** Done: two of them. They have no real graphics card, so they show what works, not how fast.
3. **The engine**, in small steps, each one tried in the virtual machine with test programs and with visual novels. The steps: the common part of both engines, the loop with capture and window, the mouse, boxes and
   menus, our own window with its bar, keys and going away, the taskbar, a new start after a fault, desktops with 125 % and more, Japanese typing. All of these are done, also films and
   the old kind of full screen, and six visual novels run. **Still to do:** the speed on a real card, several virtual desktops.
4. **Finished shaders** as a part of the program. Done.
5. **The app**, with its key, its place beside the clock, and the start of games. Runs in the test Windows with all its pages. Shiomi's keys there: Win+Shift with U (big), F (full screen or window), B (bar) and
   I (picture), because Windows keeps nearly all keys with Win alone for itself. `crates/shiomi/src/main.rs` chooses the folder `linux` or `windows` for everything that differs.
   The icon beside the clock has one colour: white on a dark bar, dark on a light one, and it changes when the player changes the colours of Windows (`tray.rs`).
6. **A real computer with Windows** and a real graphics card, later: speed, delay, a quick screen, several screens, real games side by side with Magpie.

## 6. Building for Windows from Linux

`packaging/windows/build.sh` does everything, see below. For single steps on the computer of the tests: `. ~/vn-test/upscaler/windows/env.sh`, then `light cargo check -p shiocore` and so on. The target is `x86_64-pc-windows-gnu`: Rust brings what it needs for it, so nothing
from Microsoft has to be downloaded or agreed to. The helpers are LLVM's (`clang`, `lld`, `llvm-windres`, `llvm-dlltool`), Windows' own libraries come from Rust's package
`rust-mingw` (fixed version and checksum, as in Shiorin's `crates/hook/build.sh`).

| What | State |
|---|---|
| `crates/shiocore`, `crates/filters` | tested: they build without a fault. The filters still speak to the graphics card in the Linux way |
| the window toolkit GPUI 0.3 | tested: all of it builds, with its parts for Windows and Direct3D 11 (check in 73 seconds with two jobs) |
| its small shaders | a finished version has to be compiled with Microsoft's compiler. It is in every Windows (`d3dcompiler_47.dll`), and Wine has one of its own |

**The file to download** (since 30 December 2026: the user wanted "just a .exe that installs itself so people can just search it normally"). `packaging/windows/build.sh FOLDER` makes two files. `Shiomi-Setup.exe` is the one for people. The zip has the same files, for Steam and
for the updates (`update.py`), with the licences and a short note in English and Spanish (`read-me.txt`).

**What `Shiomi-Setup.exe` does** (`crates/setup`, our own, 0.3 MB, with the packed files behind it). It asks nothing. It puts the files into `%LOCALAPPDATA%\Programs\Shiomi`, so no administrator is needed and Shiomi can update itself there. It writes one entry into the start menu, where the search of Windows
finds it, with the same name for the task bar that the app has, and one into the list of apps in Windows' settings. Then it opens Shiomi. A Shiomi that runs is asked to end first, as Windows does it when the person logs out. If the version there is the same or newer, it only opens it, because people start their
old download again. A download that did not arrive whole says so and changes nothing: everything is unpacked in memory before the first file is written. `remove.exe` in that folder is the same program without the files. Windows' settings start it, it asks whether the settings of Shiomi shall go too, and it takes
away everything else that is ours. Itself it can only move to the folder for temporary files, 0.3 MB, because Windows does not delete a program that runs. With the word `--quiet` both ask and open nothing.

Windows' own libraries (`rust-mingw`) are fetched once from Rust's server, with a fixed checksum. The finished shaders of the window toolkit lie in
`packaging/windows/gpui-shaders`. They were made in the test Windows with `crates/filters/examples/finish.rs` and have to be made again after every new version of GPUI. It takes the name of the home folder out of the programs and stops if it is still in there: without that,
it stood 1,160 times in both programs. The same programs give the same contents. The file itself can differ by some bytes, because the compression of this computer (zlib-ng) has two ways to write one of them. Since 29 December only what has changed is built
again: before, a folder with a new name each time stood in the settings of the build, and so all 400 parts were built each time (4 minutes, and a laptop at 98 °C).

Three things that happen to the zip, which people unpack themselves, and what Shiomi does:

- Somebody starts `shiomi.exe` right out of the zip. Windows then unpacks only this one file. Shiomi says that `shiocore-windows.exe` is missing and that the whole folder has to be unpacked. The same sentence comes when a virus scanner
  has taken the second program away.
- The folder is moved later. "Start with the computer" is a line with the full path, so at each start Shiomi puts the new path there, but only if the line exists.
- Somebody switches Shiomi off in Windows' own list of start programs. Windows leaves our line and only makes a mark beside it (`Explorer\StartupApproved\Run`, an odd first number). Our switch shows "off" then, and switching it on
  takes the mark away.

## 7. What people see when they start it

Read on 28 December 2026:

- A file without a signature: "Windows protected your PC". One has to choose "More info" and "Run anyway". Windows forgets this only when many people have used *exactly this file*, "several weeks and hundreds of clean installs", and
  each new version begins again at zero ([Microsoft](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation)).
- With a paid signature the same question comes at the beginning, only with the name of the maker. The expensive kind (EV) does not help any more. But the good name goes on to the next version.
- On some new Windows 11 computers "Smart App Control" is on. It does not start such a file at all.
- Signing costs: Microsoft's own service $9.99 a month, but single people only from the USA and Canada
  ([Microsoft](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart)). SignPath Foundation signs free programs for nothing, with its own name as the maker and with conditions: a free licence for every part, two-step
  sign-in, a page about signing, and the program must already be published ([conditions](https://signpath.org/terms)). **Recommended:** publish first without a signature, then ask SignPath.

## 8. What Magpie does

Read in version 0.13.1 of 27 December 2026 (commit 6964bacf712ecf9bda8778db73f986fc262e3697, GPL-3.0). **Only facts, no code of it goes into ours.**

- **The mouse:** the real pointer is put into the game's window and hidden (`ShowSystemCursor`, a function that Microsoft does not describe, otherwise the one of the magnifier). While the game holds
  the mouse, nothing is changed. `SetCursorPos` is not reliable: an older movement that still waits puts the pointer back. Magpie holds the pointer for 8 ms with `ClipCursor` instead.
- **Under the pointer** it asks which window is there, once for the place in the big picture and once for the real place. If another window covers one of them, it lets go of the pointer.
- **3D games** have a switch of their own: the pointer then never leaves the game's window. Nothing finds it out by itself, as ours does.
- **Capture:** four ways to choose from. Windows.Graphics.Capture only gives more than 60 pictures a second in Windows 11 24H2 if one asks for it (`MinUpdateInterval`).
- **KiriKiri:** the window belongs to one of the size zero. Magpie gives the game's window the sign `WS_EX_APPWINDOW` for the time, and tidies up the entry in the taskbar.
- **Equal pictures** are found by comparing them on the graphics card, now and then less often to save work. Ours compares too and knows also which part is new.
- **Showing:** the quick way of DXGI with the newest picture only. While the player pulls at the window it changes to DirectComposition, because the edge flickers otherwise.
- **A game started as administrator** can't be enlarged unless Magpie runs like that too.
- **A game that takes the screen for itself:** its source never asks Windows for that.
- **Old games on a desktop with 125 % and more:** Magpie gets the picture that Windows has already made bigger, so it is soft. Its start page names a way out: in Windows, for each such game, "High DPI scaling override" set to "Application".
  Two of its four ways to take the picture get the game's own dots, but it advises against one of them ("unstable performance"), and both cannot take every program.
- **A question of the game:** Magpie's picture goes below it (`_CalcTopmostState` in `ScalingWindow.cpp`), so the box keeps its own small size.
- **Seen in the test Windows on 29 December** (`vm/look/magpie.py`, with the settings it has at the start):
  - Six novels in full screen, the same steps as with ours (title, a button under the pointer, settings, back, the question at the end, "no"): right in five of them. ネコぱら vol.1 makes itself as big as the screen, so Magpie does not come up, and
    ours gains nothing there either. The question of a game that is a window of Windows (WHITE ALBUM2) stays small on top of the big picture.
  - A name box of Windows and Japanese typing in it: right, only small. In a field that the game draws itself the list of suggestions stands beside the field (about 130 dots to the left), because it follows the game's hidden window, and
    the half typed letters are not seen when they lie in the small window of Windows.
  - A picture that stands still is drawn 10 times a second (`minFrameRate`, it can be changed). In the test Windows, where the processor does the work of a graphics card, that was 2.4 to 4.2 processor cores. Ours: none.
  - On a desktop with 125 % an old game is softer than with ours. With the setting from its start page both are equally sharp.
  - It leaves the menu bar of a game out, so 1280×720 fills 1920×1080 completely. Ours shows the bar, and the picture gets a little smaller. Our own way for that: "cut", in the settings of the game.
- **What it has and ours has not:** 46 entries of filters, which can be put together freely, one picture over several screens, touch, a light and a dark look, many languages. Windows 10 from version 1903 on.

## 9. State

Written at the end of each step, with what was really seen.

**28 December 2026, 02:45.** The facts of parts 7 and 8 are read. `crates/shiocore` has a file `system.rs` with everything that differs between the two systems, and it builds for
both. Nothing ran on Windows yet, and nothing in Wine.

**28 December 2026, noon.** The engine `shiocore-windows.exe` (4.5 MB) runs in the test Windows, in full screen and as a window with a bar. What both engines share went into `crates/engine`. Seen working with test programs:
exact clicks, the wheel, dragging, typing, menus, questions, a file window, a name window, 3D games that turn their view, moving and pulling our window, its three buttons, the game's own full screen, small and back, keys of
our own, the picture for the app, switching all the time, a program that is killed. A still picture needs 0.00 % of the processor and about 20 MB (with the light filter, without a graphics card). How it is tested stands in part 11.

**28 December 2026, 13:30.** The filters are finished shaders now and load at once. On a desktop with 125 % or 150 % an old game knows the exact place of the mouse too, also at the edges.

**28 December 2026, 17:00.** Five visual novels with five different engines run right, in full screen and as a window: ネコぱら vol.1 (KiriKiri Z), WHITE ALBUM2 (Leaf), 装甲悪鬼村正 (Nitro+), one made with Artemis and
one made with System 4. Compared step by step with the same game without us: title, a button under the pointer, settings, back, the question at the end, "no". Japanese typing works in text fields of Windows and in those that a
game draws itself, at 100, 125 and 150 %. The app Shiomi runs with all its pages.

**28 December 2026, 19:00.** A sixth novel: Fate/stay night (KiriKiri), with its opening film, small in its frame and over the whole window. Films come in the right order, none are mixed by us, the last picture always stays. Games
that take the screen for themselves in the three old ways: our picture steps aside, the pointer and the clicks are right, and it comes back by itself. A 3D game turns its view by exactly as much as the hand moves, from the second turn on.

**29 December 2026.** Old games are sharp and exact on desktops from 125 to 300 %, also on two screens with different sizes, and also while the game lies on both of them. The same six novels run right on a small laptop screen (1920×1080 at
150 %). The last long round (28 December, 20:07) had 2,480 checks right and 5 wrong: two were a mistake of the test, two came from the test game itself, which turns its view a little too far without us too, and one never came
again in four repeats. After the repairs of that night a short round ran at 100, 125 and 150 % (its numbers stand in part 11).

**29 December 2026, 02:05.** A click on our picture is heard too while the Start menu, the search, the notifications, the quick settings (volume) or a message of Windows itself is open (`door.rs`, the rule stands in part 10). Before,
the click was lost and the thing stayed open.

**30 December 2026.** The download is one file that installs itself (`Shiomi-Setup.exe`), and Shiomi updates itself. Both ran in the test Windows 11 and, for the first time, in a test Windows 10 (version 22H2): installing, finding it
with the search of the start menu, a newer download over an older one, removing it with and without the settings, an update that comes by itself, a damaged and a changed one that are refused. Nothing new goes in while a game runs
through Shiomi. On Windows 10 the picture, all clicks, all four corners, the keys and the bar were tried with the test program, no real novel. Two faults were seen there and repaired: the title bar stayed white until the window lost the
front once, and the buttons of the bar moved sideways when the time of the filter arrived a moment after the bar (on every system). Not tried: a real computer with either Windows, and what SmartScreen shows for the download.

## 10. What Windows does, measured

Everything here was seen in the test Windows (24H2) with test programs. The code follows these rules, and most of them stand nowhere in Microsoft's pages.

**The picture of a window**

- A still game sends exactly one picture. The first one comes after 40 to 60 ms.
- After a change of size, `ContentSize` already says the new size while the texture still has the old one. Who copies by that number reads behind its end, and **the graphics card is lost** (`0x887A0005`). `Recreate` alone
  brings no new picture, a new session always does.
- A lost card kills our whole program, because `GraphicsCapture.dll` throws a fault in a thread of its own. And Windows then keeps the dead picture on the screen for up to 13 seconds, while it writes its report. So the
  engine catches the fault and ends at once, and the library starts a new one (part "a new start").
- No picture can be captured of a window that was made small.
- The captured picture is the visible frame of the window, without its invisible edge.

**Windows and their order**

- Our picture lies right above the game in the ordinary order. `MarkFullscreenWindow` (`ITaskbarList2`) also works for the window of *another* program: then the taskbar goes below it while it is in front. When that game goes to
  its own full screen and back, the taskbar forgets it, so it is said again. Taking the mark away while the game covers the screen brings the taskbar over the game.
- A changed order is told by `EVENT_OBJECT_REORDER` of the desktop's window.
- When a game takes its frame off, its visible corner jumps by the width of the invisible edge, although nobody moved it. So places are compared with that edge.
- A window that comes back after it was small still stands at −32000 for a moment.
- `SetForegroundWindow` works after an empty movement of the mouse was sent. For a moment between two windows nobody is in front.
- Notices of Windows itself lie above our picture and get the mouse there. That is right so.
- `EnumWindows` keeps some windows out of its list: notes in the corner, the display of the volume, the start menu, the suggestions for Japanese. And half typed letters stand at its end although they lie on top. Going from window to
  window with `FindWindowExW(None, last, None, None)` gives all of them in their true order (about 110, in 0.3 ms). A whole look at the desktop takes about 1 ms.
- `GetMenuBarInfo` tells a wrong place for the menu bar of an old program: 5 dots too far to the right and down with WHITE ALBUM2. Who asks for a part of a captured picture that lies outside of it never gets a picture. So
  the engine takes the bar to be right above the inside, and only copies what the picture has.
- At 150 % an old window stands a dot or two beside the wished place. So the engine never moves one to gain so little. It went to and fro 1,800 times in 1.4 seconds before that, and clicks got lost.
- A question box of Windows (`MessageBox`) opens in the middle of the *screen*, not of the game.
- Each screen has a taskbar of its own (`Shell_TrayWnd`, `Shell_SecondaryTrayWnd`), and both always lie on top. For a game in full screen only the one of *its* screen goes away. Until 29 December the engine took the other one for a taskbar
  that does not want to go, and put our picture above everything, also above the bar of Shiomi. Now only a taskbar that lies over our picture counts.
- While the player pulls a box at its title bar, a small loop of Windows moves it, and that loop can go on for a moment after the button was let go. `GetGUIThreadInfo` says it: `GUI_INMOVESIZE`. The engine does not touch the box before that has ended.

**Japanese typing**

- The letters that are not finished yet stand in a small window of their own (`MSCTFIME Composition`) above the game's text. The engine makes it bigger like every other box of the game.
- The list of suggestions is a window that belongs to Windows, and it always has the size that Windows gives it. It cannot be moved from outside. But Windows puts it beside the *real* line of text, so the engine puts the hidden
  real window to where its line ends exactly at the end of the big one.
- The rule for that list, exact at 100 and 150 %: what one sees of it begins where the line ends, 24 dots before the letters. If `end of the line + height of its window` is more than the lower edge of the *screen* (not of the
  part without the taskbar), it stands above the line. Its window has 18 empty dots above and below and 10 at the sides, is 263 high while the letters are not finished, and stays inside of the screen.
- When the game's window moves, the list only follows with the next letter.
- Where the line is: at the half typed letters, or at the text cursor (`GetGUIThreadInfo`, an old program tells it in its own dots). A game that draws its letters itself tells neither. There the engine takes the place of the list
  itself, turns the rule around, and corrects itself with the next letters. A small test plays that for 4,180 places.
- The Japanese keyboard only works when Windows has its part `Language.Basic~~~ja-JP`.

**A film in a window of its own**

- Games made with KiriKiri Z show a film in a second window without a frame (class `TVPMainWindow`), exactly over their picture or a part of it. So does the test game (Shift+F8).
- It belongs into the picture and gets the same filter, and its pictures count like the game's own ones. A film is told from a question box by this: it has no edge and
  no title, all of it is inside of the game's picture, it covers at least a quarter of that, and no other box of the game lies below it (`family.rs`).
- In the test Windows some screenshots show a picture mixed from two. That happens without our program too.

**A game that takes the whole screen for itself**

There are three old ways: Direct3D 9, DirectDraw, and `SetFullscreenState` of DXGI. The test game `old.exe` knows all three.

- `SHQueryUserNotificationState` answers "a Direct3D game runs in full screen" for all three, only while that game is in front. A game with a window as big as the screen gets another answer. The question takes 0.04 ms, but **it hangs as
  long as the Explorer hangs**, so it is asked from a thread of its own, twice a second, and only while a game in front is as big as the screen.
- With Direct3D 9 and DXGI our picture cannot be seen, although every other answer of Windows says that it lies on top. With DirectDraw it can.
- So the rule is the same for all three: as long as the game holds the screen, our picture goes away and the mouse is not touched. The game's window is never moved then. `View::held` tells the app.
- Never decide by the window `D3DProxyWindow` (DXGI makes it): it is only there while something lies above the game, so whoever goes away because of it makes it disappear.
- DirectDraw needs three seconds to take the screen and to give it back, without us too.
- A game that only makes the *screen* smaller (for example to 800×600) keeps our picture, but then the monitor makes it bigger and not our filter.
- ネコぱら vol.1, WHITE ALBUM2 and Fate/stay night only make a window as big as the screen.

**A game that turns its view**

- A 3D game hides its pointer and puts it back after every step. Two such answers of the game, and the engine lets the mouse straight into it. Until then a step counts less than the hand moved, because our picture is bigger.
- That was so after every rest of the mouse: of six small movements of 180 dots together, as somebody aims, 111 arrived. Now the engine remembers with which buttons held the game turned its view (`turning.rs`), and the next
  time the first step counts in full. If the game does not answer within 0.15 seconds of movement, it is a pointer again.
- When that button is let go, it is a pointer again at once. Before, a pointer that the game draws itself went twice as far as the hand for 0.4 seconds.

**Another size of the desktop**

- While the picture is on, the desktop can get another size (a laptop on its dock, a game that changes it). Everything finds its new place within a second and a half.
- A game that is bigger than the new screen gets no window of ours, because that could not hide it, but always the whole screen. If only its *place* decided that, it swung to and fro.

**The app's window toolkit (GPUI 0.3)**

- A small window above everything is `WindowKind::PopUp`. `set_input_region` does nothing on Windows, and a click on such a window brings it to the front. The app answers that message itself.
- The name of a screen there is a number made from Windows' own name of it. The icon of a window is the icon number 1 of the program. `visible_bounds()` is the screen without the taskbar.
- A finished program needs `GPUI_SHADERS_DIR`, a folder with GPUI's shaders, compiled before (`packaging/windows/gpui-shaders`). `build.sh` sets it.
- Keys that Windows leaves to programs: with Win only Y. With Win+Shift: A B C D E F G H I J K L N O Q U X Y Z. With Ctrl+Alt, Alt+Shift and Alt: all. Shiomi takes Win+Shift with U, F, B and I.

**The mouse**

- The hook hears where the pointer *would* go. It puts the real pointer to the game's dot (`SetCursorPos`) and eats the movement. Programs that read the mouse directly still hear everything.
- A mouse makes steps. Tablets and remote desktops say places. The hook does not tell which one it was. Guessing it from the size of the step was wrong for quick hands (the pointer was pulled back for a moment). Now a big step
  only raises the doubt, and then raw input is asked for one second, because it knows the truth.
- `SendInput` may never be called from the thread of the hook.
- `ClipCursor` only counts for the real pointer. Ours is held in the same part.
- A press has to wait while it would hit something else: another program is still in front, the game's own window is just on its way to another place, or a window that always lies on top covers the real place of this dot. The
  engine keeps the press and its place, puts that right, and presses once more for the game (at most one second later).
- While the Start menu, the search, the notifications, the quick settings or a message of Windows itself (`OpenWith.exe`) is in front, Windows refuses `SetForegroundWindow`, also right after a real press that our hook has heard, and
  `SwitchToThisWindow` changes nothing. Only a click that really reaches a window counts. So a small window of ours that nobody can see comes under the pointer and gets one (`door.rs`). Then it is in front itself and may give
  that place to the game. The Start menu needs about 0.2 seconds to go away, and its window (as big as the screen without the taskbar) can come between once more after the game was already free. So the engine looks a second time in the
  moment when the press for the game goes through the hook, and keeps it if anything else would hear it (`Hand::comes_again`).
- A window that always lies on top takes the mouse at its place of the screen, also where the player sees another dot of the game. So the game's own hidden window goes to a place beside it. If there is none, it goes where at
  least the dot under the pointer is free, and again when the pointer comes to another covered dot.
- `MagShowSystemCursor(false)` hides the pointer, and it comes back by itself when our program is killed.
- Hooks for events only come reliably while their thread waits for nothing but messages.

**A desktop that is set to 125 % or more, and an old program**

Such a program (`GetDpiForWindow` says 96) knows nothing of it, and Windows makes its window bigger. `times` is the scale of the screen, `L` a place in dots of the program.

- Its window can only stand at `round(L × times)`.
- For the real place `p` of the pointer it hears `round((p − corner of the screen) / times) − round(corner of its inside / times)`: 588 of 588 right.
- Each step of a mouse is `times` dots long. Windows cuts that to whole dots and **remembers the rest** for the next step. When our hook has eaten a movement and has put the pointer to `p`, Windows adds that rest as soon as
  the hook has ended. So the program hears the dot of `p + rest`, often the one beside (57 of 57 movements were explained by that). Inside of the hook nothing of it can be seen.
- Putting the pointer to the place where it already is changes nothing and tells the program nothing. Only inside of the hook, just before a press, it takes the rest away.
- If two changes come at nearly the same time, the program is sometimes never told the last one.
- So the engine puts the pointer once more **before each press and each release** (120 of 120 clicks hit the dot that one sees), and **30 ms after the mouse has stopped** it goes one dot aside and back. Then the program knows
  the exact place (168 of 168 pushes against all four edges, at 125 % and 150 %. Before, more than half were one dot beside). Only programs that Windows makes bigger get this.
- Its picture is stretched in the plainest way (linear), and at 200 and 300 % each of its dots simply becomes a block of 2×2 or 3×3. Both can be taken back: **the engine tells the filters the exact factor and the exact place, and they work with the game's own dots again.** Every picture is checked as
  before, and where that does not fit, Windows' picture stays.
- **Where the picture begins, Windows does not tell.** Measured with a small program that shows a pattern without repeats (`try/raster`; `look/raster2.py`: ten kinds of windows, both ends of the picture, `look/raster3.py`: eight kinds
  at 125, 150, 175, 200, 225, 250, 300 and 350 %):
  - If Windows draws title and edge (`DWMWA_NCRENDERING_ENABLED`), the inside begins `dots before it × times`, **always rounded up**, after the corner of the *window*, and is `round(its size × times)` big. `ClientToScreen` says `round(place × times)`
    instead, and that is one dot less at about half of all places. `GetClientRect` can say one dot less than the size, too.
  - Without that edge all of the window is made bigger in one piece, `round(whole size × times)`. With a thin line of its own around it, the inside can begin between two dots.
  - The exact own numbers of the program come from asking in its own way of counting: `SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window))`. The menu bar is told right there, too.
  - Rounded to the nearest, as the engine did until 29 December, it is right for 125 and 150 % with the usual edges, but not for 175 % (54.25 dots become 55) and not for a sunken edge (`WS_EX_CLIENTEDGE`) at 125 %. There the game stayed soft.
    Now all 16 neighbouring places are right at 125, 150, 175, 200, 225, 250 and 300 % (`look/raster.py`), and so are the clicks (175, 200 and 250 %: at most half a dot of the game beside).
  - Until 28 December, 20:00, the engine believed `ClientToScreen`. At 150 % it gave the small picture up at 12 of 16 neighbouring places, and the game stayed soft without a word. Now it is right at all of them, and so is the mouse:
    `look/truth.py` searches the marks of the test game in the picture on the screen and clicks on their last dot (28 of 28 right).
- Each window of the same program is rounded for itself. So a film in a window of its own can be drawn one dot beside the game, and the engine puts its picture where its dots belong.
- When only a part of such a window is drawn again, Windows leaves thin lines of the old picture at the borders of that part. They are there without us, too.
- A game that turns its view by putting its pointer back turns too far there, also without us: asked for 200 dots it turned 250 to 299.

**Two screens with different sizes of the desktop, and an old program**

Windows always draws all of such a window for *one* screen, and when that one changes, it gives the window another size and also another place than the asked one. The code stands in `border.rs`. Measured without our engine at 1,582
places in eleven arrangements (`look/border.py`), and every one is explained by this:

- Asked in the program's own dots (`SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window))`, then `SetWindowPos`). `least` is the smallest scale of all screens, `knows` the one that the program knows (1 for an old one),
  `own` the asked place, `size` all of the window in its own dots, `corner` that of a screen. A window that is asked to go to `own` first counts as if it stood at `small = own × least / knows`.
  1. The *first* screen is the one with most of the window in small numbers: the window is `size × least` big at `small`, and each screen is `its size × least / scale` big at its own corner.
  2. For a screen the window would stand at `corner + round((small − corner) × scale / least)` and be `size × scale` big.
  3. Windows takes that place for the first screen and looks once more which screen has most of it. *That* one it is, and there it stands with the place and the size for that one.
- Where it came from makes no difference. Asked in dots of the screen, `small` is worked out from the screen that is nearest to the place, and then some places cannot be reached at all. So the engine asks in the program's own dots.
- Near the border a window can be drawn for the *other* screen than the one with most of it. The mouse counts for the one for which it is drawn: the program hears `round((p − corner) / scale) − round((its corner − corner) / scale)`,
  with the numbers of that screen (2,700 of 2,700 right).
- `GetMenuBarInfo`, asked in dots of the screen, tells a wrong place for the menu bar as soon as the window touches the second screen, also when the first one has 100 %. In the program's own dots it is right.
- The engine works out where the window would come to stand *before* it asks, and only takes a place where it stays hidden below ours. On the way over the border the game's window changes its size once, and ours with it, but ours stays in the
  hand: the same part of its bar stays under the pointer (`Moved::hold`). The size only changes when it has to, or when all of ours is on the other screen. Before that rule it swelled and shrank up to three times on one way.
- In front of the border there can be a part of the way where Windows lets the window stand at no hidden place at all: a few dots when ours is hardly bigger than the game's own window, up to 460 dots when the game would be as big as the
  other screen (1280×720 on a laptop of 1920×1080 with 150 %). While the player drags, the game's own window waits there and can be seen. When they let ours go just there, ours goes back to the last place where it hid the game (`Above::good`).
- An old game with a menu bar can be higher than such a small screen (1110 dots of 1080). In full screen its lower end is on the screen then, and when the pointer needs the upper end, its window goes there (`Moved::needed`). An old game never
  draws the rows that hang out of the screen, so it is asked to draw everything once more. On a computer with only that one screen this does not happen: there Windows cuts the window to the height of the screen when it is made, and
  the lowest rows of the game are lost, without us too.
- A question or another box of the game follows the same rule, but for itself: near the border Windows can draw it for the other screen than the game. So it goes along in the dots of the program (`border::along`), is shown as big as the game's
  picture asks for (`Family::place_at`), and goes below its big picture with the same look ahead (`border::way_into`). Before 28 December, 22:50, it ended up beside our window and heard no click.
- Windows moves the windows of a game a little after we asked, one after the other, and we ask for the next step before that. So the engine remembers for each box where it *belongs* and where it was sent (`boxes.rs`), and never works that out
  from where it stands on the way. Before that rule a question slid through the picture while our window was dragged, up to 240 dots, also on ordinary desktops.
- Windows moves the pointer by `step of the mouse × scale of the screen where the real pointer is` (`look/speed.py`). The player can see their pointer on the other screen, so the engine multiplies each step with what is missing.
- Windows holds the pointer in the corners of a screen. From one screen to the other it goes only where both have a common edge.
- The same rule holds for programs that know the scale of the first screen only (`knows` is that one then), and Windows also makes their windows smaller. Programs that know every screen stay as big as they are, there is nothing to do.
- Not measured: three screens.

**Our window, and the game's own one below it**

- The game's own window has to be hidden below ours, and every dot that the player *sees* needs a place that the real pointer can reach: on the screen, and not under the taskbar. More is not needed. So our window can go anywhere, half
  out of the screen and far under the taskbar, as every other window (`below.rs`). At least 180 dots of its bar stay in reach.
- Before 28 December, 19:30, the *whole* window of the game had to be reachable. On the usual small laptop (1920×1080 at 125 %) an old game of 1280×720 nearly fills the screen, and then our window could hardly be moved.
- When ours hangs deep under the taskbar, at most two rows of dots directly above it are lost, because the title of the game's window is 3 dots higher than our bar.
- A window that always lies on top may not cover a dot that one sees. A place where nothing at all is lost is always worth the way, a slightly better one is not (the game's window would never come to rest).
- `look/out.py` drags our window out of the screen on all sides, looks at the picture and clicks (100, 125 and 150 %). `look/up.py` drags it down to its bar and up again.

**The end**

- What another program has not read yet from a socket is lost when the writer ends. So the engine closes its side first and waits up to half a second until everybody has gone.
- When the game's program is gone, the engine ends 0.2 seconds later.

**A new start after a fault.** The library starts a new engine if the old one breaks, at most 6 times in 10 minutes. The big picture is away for about 0.3 seconds, the game goes on, and the app hears nothing of it (`INTERFACE.md`).
Tested: killed twice, and the driver of the screen started again (that took 2.3 seconds until Windows told us).

**The download that installs itself, and updates**

- A question box of a program that did not give the last input opens *behind* the window in front, even with `MB_SETFOREGROUND` and `MB_TOPMOST`, and only its icon in the taskbar blinks. After one empty movement of the
  mouse (`SendInput`) it opens in front.
- A program that Windows has never seen is held back by its scanner before the first line runs. In the test Windows, which cannot reach Microsoft, that took 15 seconds to more than two minutes. The next start of the same file is quick.
- Nothing new goes in while a game runs through Shiomi: while it is big, and for a minute after it went back to its normal size. Then its engine ends, and the game has nothing to do with Shiomi any more. The app does not even look for a new version then, and `Shiomi-Setup.exe` asks to close the game first. It knows
  it by the engine's folder `engine-…`: an engine at work holds its `engine.log` open.
- A program file cannot be moved while a scanner reads it, or in the moment after its program ended (error 32). The first version online gave up then and lost the download for a day. Now the update and the installer try again for
  three seconds.
- `Get-CimInstance` and `tasklist` ask the same slow service (WMI) and can hang for minutes meanwhile. `query process` answers at once, so the tests use that.
- A double click does not need the rights of an administrator for `%LOCALAPPDATA%\Programs`. The search of the start menu knows the new link after a second or two.

## 11. How it is tested

The test tools (`~/vn-test/upscaler/…`) lie on the computer of the tests and are not in this repository.

**First of all: never without the limits.** On 29 December 2026 the laptop's screen went black while two test computers ran (the graphics driver hung in a change of the brightness). So everything heavy
goes through `~/vn-test/upscaler/air.py`: all of it together gets 4 of the 16 processor threads and 6 GB, it does not start at 85 °C or when less than 3.5 GB would stay free, it is paused at 88 °C, and it ends when the graphics driver
reports a fault. When the driver only finds no piece of memory (`NV_ERR_NO_MEMORY`), everything waits for 20 seconds, and at the third time in ten minutes it ends: this message also came one to three times a day from 20 to 24
December 2026, before this work began. `keep.sh`, `vm.py up`, the build scripts and the tests for Linux use it by themselves. **Only one test computer at a time**, and it is switched off when the check is done (`touch disk/stop-1; VM=1 python3 vm.py down`).

`~/vn-test/upscaler/windows/vm`. `VM=1 ./keep.sh` runs the first test Windows (without a window, without any network) and starts it again when this test version has switched itself off after an hour, `VM=2` the second one. `W=2560 H=1440` gives it a bigger screen. `forms.py "full PART…" "window PART…"`
spreads parts of `over_win.py` over both, `look/all.sh VM SCALE` runs all of them, and `SCALE=125` sets the desktop to 125 %. The test program is the same `grid.exe` as on Linux. More: `lib_test.py` (the library, a killed engine, a
restarted driver), `high.py` (a game that is an administrator), `win-tests.sh` (the small tests of the crates, in the test Windows), `one-test.sh` (only those of the engine, quick).

- **The folder was cleared on 29 December 2026, 03:11** (from 72 to 11 GB, `tidy/tidy.py` says exactly what went). What is gone comes back like this: a used test Windows (`disk/run-N.qcow2`) is made anew by `keep.sh` from the clean
  `disk/windows.qcow2`, and `VM=1 ./fresh.sh` puts the test programs, typing Japanese, the old DirectX and the helper with more rights into it. Each of its steps ran on 28 December by hand, the script as a whole has not run yet. The disc of Windows
  is only needed if that clean copy breaks (`get-windows.sh`). The build folders come back with the next build (some minutes, and it gets hot). Old engines to compare with: from the zip, or built from
  `backup/source-history.tar.zst`, which holds the 52 older source copies (`zstd -dc --long=27 source-history.tar.zst | tar -xf - source-27-dec-0428`). For Linux: the builds with something special (`hammer/build.sh`), and Steam's
  container with Proton 11.0 for `steam/like.sh`, which has to be fetched again.
- **Old full screens:** `look/old3.py d3d9|ddraw|dxgi full|window WIDE HIGH own`, in `forms.py` as `"full old d3d9"`. `held.py` does the same with the app. For another size of the screen and for the desktop's size (`look/size.py`) the
  two test computers cannot help, because their screen only knows one size. A third one can: `VM=3 SCREEN=virtio` with a disk of its own (a copy of the second one) and the driver `viogpudo` of the Fedora project (signed by Microsoft, only in there).
  All three together need more memory than this laptop has free, two of them can run at the same time.
- **Turning the view:** the part `aim`: long turns, small movements with rests between them, and the pointer of the game afterwards.
- **Visual novels:** `game_in.py NAME FOLDER -without WORD…` brings one into a test Windows, `novels.py NAME…` plays the same steps without the engine, in full screen and as a window, and compares the pictures. The test Windows
  needs three things for them that every computer of a Japanese learner has: Microsoft's DirectX runtime of 2010, Japanese as the language for old programs, and a sound card.
- **Typing:** the parts `typing` (a field of Windows) and `writes` (three ways in which games draw it themselves). `look/rule.py` measures where Windows puts its list.
- **The app:** `app.sh` builds it, `app_win.py` tests it, `look/pages.py` takes a picture of every page.
- **Where the picture of an old program really begins** (part 10): `raster.exe` makes windows of ten kinds, `look/raster2.py SCALE` measures them, `look/raster.py` tries 16 places on the desktop, `look/film150.py` a film in its own
  window at eight places, `look/truth.py` compares marks in the real picture and clicks on their last dot.
- **The bigger sizes:** only in the third computer with a first screen of 3840×2160 (`desk.exe place`, then `desk.exe scaleof` for both screens, always first the second one). `look/raster3.py SCALE,SCALE` measures without us where Windows
  draws the picture and whether it mixes the dots, `look/raster.py` tries 16 neighbouring places with us, `forms.py` with `VMS=3 SCALE=175` the clicks and boxes. After a change of the size back to 100 % the test's own hand stands up to
  14 dots beside at its next step (`look/afterwards2.py`), so the last line "a click on the game itself" is wrong there and means nothing.
- **A small laptop:** `look/cut.py` shows without us how Windows cuts an old game of 1280×720 on 1920×1080 at 150 %. `SCALE=150 novels.py` plays the real games there. The parts `window bar`, `window window` and two lines of
  `window ontop` cannot be right at this size, because the game fills the screen.
- **Question boxes that are pulled:** `look/pulls.py N` pulls one quickly N times at places chosen by chance.
- **Beside Magpie:** `look/magpie.py put GAME… typing still` plays the same steps with Magpie 0.13.1 over the game. Its files come from its own page on GitHub and are only used there, nothing of it is in our program.
- **Our window anywhere:** `look/out.py` pulls it out of the screen on all four sides and under the taskbar, `look/up.py` down to its bar and up again.
- **Two screens:** only in the third computer, `W=1920 H=1080 VM=3 SCREEN=virtio SECOND=2560x1440 ./keep.sh`. `look/two.py PART…` tries eleven arrangements, `ONLY=0:1` only the first. Its part `cross` drags our window over the
  border in 17 steps and back, looks each time whether the game's own window is hidden, and clicks. `box` does it with an open question of the game, `tight` with a first screen that the game would fill. `KIND=system` takes a game that
  only knows the scale of the first screen, `KIND=monitor` one that knows all. `desk.exe` places the screens and gives each its scale. `look/border.py` measures where Windows puts an old window without us, and
  `look/fit2.py`, `fit5.py` and `fit7.py` compare that with the rule of part 10. `look/speed.py` measures how far one step of the mouse goes there, `look/low.py` clicks into the lowest rows of a game that is higher than the screen.
- **The buttons of the test's mouse:** the test computer has two pointing devices, and QEMU gives the buttons to the one that Windows woke up last. So `vm.py` looks before each press. Before 28 December, 23:09, one whole run heard no
  click at all because of that.
- **Old against new:** `look/weigh.py FILE…` measures the start, the processor and the memory of several engines. `look/turnplain.py` turns the test game's view without us: it turns up to 4 % too far by itself.
- **The short round of 29 December, 00:12** (thirteen groups of `forms.py`, one test computer, 9 minutes for each size): 100 %: 399 right, 0 wrong. 125 %: 395 and 0. 150 %: 396 and 2, both the case where the game fills the screen.
  175, 200 and 250 %: picture and clicks right. Two screens with 125 and 175 %, in both orders: 81 right, 1 wrong (for one second one row of dots of the game's hidden window was seen above ours, while it was dragged over the border).
- **The download of 29 December, 02:09** (10,672,205 bytes, `shiocore-windows.exe` 6,984,704, `shiomi.exe` 19,125,760), tried with exactly these programs: the download itself 14 of 14, the small tests of the engine 55 of 55. The Start menu opened 20 times: every click beside it was heard, and once the
  engine had to keep the press. A short round of 18 groups at 100 % (`look/final3.sh` and the ones before it): 472 right, 0 wrong. **The app's keys and bar: 46 of 46 right** (03:02, inside the limits).
  Before that there were four disturbed runs: 45 right and 1 wrong, 44 and 2, and two that the limits cut off, after 41 right ones and after 29 right and 1 wrong. Wrong were: "Normal size" ends it, the camera saves a picture, the bar goes away,
  Win+Shift+I takes a picture. The reason is most likely the test and not the program: the limits stop the test computer for some seconds, and the test went on counting. Since 03:00 such a wait starts again (`stood_since` in `app_win.py`). In the
  good run that happened twice, and both checks were right afterwards. The download of 01:03 under the same limits: 20 right, then it stood at "the bar goes away", so the last repair is not the reason. That run was ended there, because a game
  was started on the laptop. The weight of the engine of 01:03 against the one of 02:09, twice in turns: start 309 and 249 ms against 302 and 255, nothing moves 0.00 % against 0.00 %, the mouse moves 1.6 and 1.6 % against 1.6 and 1.1, a film 366 and 291 %
  against 351 and 364 % of a processor thread (there is no graphics card in there), memory 27 and 29 MB against 26 and 26.
- **The download of 29 December, 01:03** was the same without `door.rs` and the second look in `Hand::comes_again`. These ran with it and were not repeated: starting games and a crash 34 of 34, a new start of the computer and logging off 19,
  the ways to start it 15, the icon beside the clock 18. The library as an app uses it, with a killed engine and a graphics driver that starts again: 12 of 12, the picture is back after 0.3 seconds. A laptop with 150 % beside a screen with
  100 %: 30 of 30. The six novels, alone, with us and with Magpie. The tests of the app need the arrow for hidden icons at x 1690 and nothing else open: a question of Windows that another test had left on top made nine checks wrong.
- **What spoils a test:** a question of Windows that is left open (it is in front then, and the game is not), and a test computer that is paused by the limits just while a test waits. The app's tests need `LIGHT=smooth` inside the limits: without
  a graphics card the big filter keeps all processors busy, and the waits of the test are too short then.
- **Windows' own things in front:** `look/special.py start search notes quick message` opens each one and clicks beside it at three places (`FORM=window` for the other form, without `ONLY_US=1` also without us), `look/startagain.py start 20`
  does it again and again and shows the log of every click that was lost or had to wait. 29 December, 02:00: 24 of 24 checks right in full screen and 24 of 24 as a window, and none of 41 clicks beside the Start menu lost. Before the second look it was 1 of about 20.
- **A whole round:** `look/last.sh VM SCALE…` runs everything of `all.sh` and then these ones. Two computers beside each other need about 25 minutes for each size of the desktop.
- **The download:** `zip_test.py FILE.zip` unpacks it with Windows' own explorer, with the mark of a browser on it, and makes a game big with these programs. `RELEASE=FOLDER/ app_win.py` tests other programs than the newest ones.
