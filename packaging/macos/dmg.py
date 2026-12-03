# dmgbuild settings for Holtty's disk image: the app and a link to Applications side by side on
# dmg-background, so installing is one drag. `task package` on macOS runs it as
#   dmgbuild -s packaging/macos/dmg.py -D app=dist/Holtty.app -D background=… Holtty out.dmg
# dmgbuild writes the window layout itself, without driving Finder, so it works on CI.

import os

app = defines["app"]  # noqa: F821 (dmgbuild provides `defines`)
name = os.path.basename(app)

format = "UDZO"
filesystem = "HFS+"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = os.path.join(app, "Contents", "Resources", "Holtty.icns")

background = defines["background"]  # noqa: F821
window_rect = ((200, 140), (600, 400))
default_view = "icon-view"
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
icon_size = 128
text_size = 13
icon_locations = {name: (160, 190), "Applications": (440, 190)}
