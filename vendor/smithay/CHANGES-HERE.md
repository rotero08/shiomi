# What is changed in this copy

This is Smithay 0.7.1 from crates.io (MIT, see LICENSE.txt) without its examples and tests, with seven changes.

The first three and the last two are repairs in `src/xwayland/xwm/mod.rs`. They are already right in Smithay's own newer source
(numbers 6 and 7 seen there on 21 December 2026), but not released.

1. `_NET_ACTIVE_WINDOW` named the window that lost the keyboard. Wine follows this name, so after a closed dialog the game did
   not get the keyboard back. Now it only changes when one of the game's windows gets the keyboard.
2. A window that asks to become the active one was ignored. Now it reaches us as `XwmHandler::active_window_request`.
3. When a program pasted for the second time, it first got the message that its earlier, finished request had failed. Wine
   took that for the answer. Now only a request that still runs is called failed.

Numbers 4 and 5 are in `src/backend/renderer/gles/mod.rs`, against memory that is never given back while a film runs. Smithay's newer
source (of 21 December 2026) does not have them:

4. The renderer makes a sign of OpenGL (`glFenceSync`) for each texture that it reads or draws into. They are only needed when
   several threads draw with the same textures. NVIDIA's driver keeps a line in a table for every sign that was ever made, so the
   program grows as long as a film runs. Now a renderer that was made without `Capability::Fencing` makes no signs, and it
   does not wait for the card instead, if the card knows OpenGL ES 3. ShioCore makes its renderer that way.
5. The renderer gave the numbers of each rectangle to the card as a pointer into its own memory. NVIDIA's driver copies them into a
   storage of its own then, and at the slow and steady pace of a game it takes a new storage again and again: 512 KB for every 2000
   pictures. Now they go through a small buffer on the card (`give_vertices`).

Again in `src/xwayland/xwm/mod.rs`, both in what happens when a window goes away:

6. Every window that was hidden was moved back to the root window, also a free one that was never moved into a frame. If the program
   had shown it again already, the move hid and showed it, and that brought us to the same place again, without an end. Wine holds
   the pointer with such a window (`ClipCursor`), and lost its hold with every turn: old games in their own full screen heard no
   click. Now only what was moved into a frame is moved back.
7. A window that was hidden never heard that it is withdrawn (`WM_STATE`). Wine waits for this word before it shows the window
   again, so a game that hid its window never got it back. Now it is told.

When a release has numbers 1, 2, 3, 6 and 7 and a way to do 4 and 5, delete this folder and the `[patch.crates-io]` lines in the
workspace.

Besides that, `X11Surface::input_model` in `src/xwayland/xwm/surface.rs` is public here, as in the newer source. It tells whether a
window knows the message "you may take the keyboard". And one line in `src/lib.rs` keeps our compiler quiet about unused imports.
