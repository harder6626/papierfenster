# Aufbau des DMG-Fensters für dmgbuild
app = defines["app"]
files = [app]
symlinks = {"Programme": "/Applications"}
hide_extension = ["Papierfenster.app"]
icon = defines["symbol"]
background = defines["hintergrund"]
format = "ULFO"
filesystem = "HFS+"
window_rect = ((240, 180), (660, 440))
default_view = "icon-view"
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
icon_size = 128
text_size = 13
icon_locations = {"Papierfenster.app": (165, 205), "Programme": (495, 205)}
