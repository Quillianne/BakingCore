# Above the game

On the *Overlays* page, *Show on the game* shows an overlay in a transparent window above
Rocket League, and clicks go through it.

Ctrl+Shift+O opens a menu above the game, with the panels of the plugins and the
choice of the overlay, which can be edited in place. The match goes on, but the mouse
and the keyboard go to the menu until Escape or the same shortcut. The shortcut can
be changed on the *Overlays* page. Without an overlay, the menu needs a game that the
app is connected to, and a plugin with a panel.

These windows only look at where the game's window is. They add nothing to the game
and never open its process.

| System | What to expect |
| --- | --- |
| Windows, *Borderless* or *Windowed* | Follows the game's window |
| Windows, *Fullscreen* | The overlay may stay hidden, and the menu does not open: the app then asks to choose *Borderless* |
| Linux, X11 | Follows the game's window |
| Linux, Wayland with KDE, Sway and others that have layer-shell | Covers the screen of the game. Needs the library `gtk-layer-shell` |
| Linux, Wayland with GNOME, or without this library | Goes through XWayland, without guarantee |
| macOS | Covers the screen during a simulated match, to try it |

On Wayland, the shortcut works while the game runs through XWayland, as it does with
Proton. If it does not, give the desktop a shortcut of its own that runs
`BakingCore --in-game-menu`. `--edit-in-game` edits the overlay without the menu.

Nothing here was tried with the real game yet, only with a window that stands in for
it, on Windows, X11 and Sway.
