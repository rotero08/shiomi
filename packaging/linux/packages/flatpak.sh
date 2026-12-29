#!/bin/sh
# What starts in Shiomi's Flatpak. Shiomi has to see the windows of the games and the programs that made them, and it starts
# games. All of that is outside of a Flatpak's own box, so the program runs outside too, as one from any other package.
here=$(sed -n 's/^app-path=//p' /.flatpak-info)
exec flatpak-spawn --host --watch-bus "$here/lib/shiomi/shiomi" "$@"
