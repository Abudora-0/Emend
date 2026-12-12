
# The game's own styles are left out, so the menu reads the same in any game.
style zz_emend_text is empty:
    font "DejaVuSans.ttf"
    size int(config.screen_height / 46)
    color "#e6e6e6"

style zz_emend_button is empty:
    background "#2a333d"
    hover_background "#41515f"
    padding (12, 5)

style zz_emend_button_text is zz_emend_text:
    hover_color "#ffe28a"
    selected_color "#ffe28a"

screen zz_emend_walkthrough():
    layer "overlay"
    zorder 999
    style_prefix "zz_emend"

    if zz_emend_walk.in_menu() and not persistent.zz_emend_hints_off and not zz_emend_walk.UI["open"]:
        add zz_emend_walk.Hints()

    if zz_emend_walk.UI["open"] and not _in_replay:
        use zz_emend_menu

    hbox:
        align (1.0, 0.0)
        offset (-12, 12)
        spacing 8
        if zz_emend_walk.in_menu():
            textbutton ("Hints: off" if persistent.zz_emend_hints_off else "Hints: on"):
                action ToggleField(persistent, "zz_emend_hints_off")
        if not _in_replay:
            textbutton "Mods":
                action Function(zz_emend_walk.ui, "open", not zz_emend_walk.UI["open"])

screen zz_emend_menu():
    style_prefix "zz_emend"
    $ tab = zz_emend_walk.UI["tab"]

    # Swallows clicks and keys meant for the story behind.
    button:
        style "default"
        xfill True
        yfill True
        background "#000000b0"
        action NullAction()
    key "dismiss" action NullAction()
    key "rollback" action NullAction()
    key "rollforward" action NullAction()

    frame:
        style "default"
        align (0.5, 0.5)
        xysize (int(config.screen_width * 0.7), int(config.screen_height * 0.8))
        background "#14181df7"
        padding (28, 22)

        vbox:
            spacing 16
            hbox:
                spacing 8
                for name in ("People", "Story", "Scenes", "Names"):
                    textbutton name:
                        action Function(zz_emend_walk.ui, "tab", name)
                        selected tab == name
                null width 24
                textbutton "Open all routes" action Function(zz_emend_walk.open_routes)
                if zz_emend_walk.undoable():
                    textbutton "Undo" action Function(zz_emend_walk.undo)
                textbutton "Close" action Function(zz_emend_walk.ui, "open", False)

            viewport:
                mousewheel True
                draggable True
                vbox:
                    spacing 10
                    if tab in ("People", "Story"):
                        for who, rows in zz_emend_walk.variables():
                            if bool(who) == (tab == "People"):
                                if who:
                                    text who substitute False color "#8ce99a"
                                for label, var in rows:
                                    use zz_emend_row(label, var)
                    elif tab == "Scenes":
                        for title, state, needs, found in zz_emend_walk.scene_rows():
                            hbox:
                                spacing 16
                                text title substitute False yalign 0.5 min_width int(config.screen_width * 0.14)
                                text state yalign 0.5 min_width int(config.screen_width * 0.07) color "#a5d8ff"
                                if found["label"]:
                                    textbutton "Play" action Function(zz_emend_walk.play, found)
                                text needs substitute False yalign 0.5 min_width int(config.screen_width * 0.36) color "#b0b8c0"
                        if not zz_emend_walk.scene_rows():
                            text "No replay scenes were found in this game."
                    else:
                        for var in zz_emend_walk.name_variables():
                            hbox:
                                spacing 16
                                text zz_emend_walk.name_label(var) substitute False yalign 0.5 min_width int(config.screen_width * 0.2)
                                text zz_emend_walk.get(var) substitute False yalign 0.5 min_width int(config.screen_width * 0.2)
                                textbutton "Change" action Function(zz_emend_walk.rename, var)
                        if not zz_emend_walk.name_variables():
                            text "This game has no name you can change."

screen zz_emend_row(label, var):
    style_prefix "zz_emend"
    $ value = zz_emend_walk.get(var)
    hbox:
        spacing 8
        text label substitute False yalign 0.5 min_width int(config.screen_width * 0.22)
        if value is True or value is False:
            textbutton ("yes" if value else "no") action Function(zz_emend_walk.change, var, not value)
        else:
            text str(value) yalign 0.5 min_width int(config.screen_width * 0.04)
            for step in (-5, -1, 1, 5):
                textbutton ("%+d" % step) action Function(zz_emend_walk.change, var, value + step)

init 999 python:
    config.overlay_screens.append("zz_emend_walkthrough")
