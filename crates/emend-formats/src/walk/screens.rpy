
# The game's own styles are left out, so the menu reads the same in any game.
style zz_emend_text is empty:
    font "DejaVuSans.ttf"
    size int(config.screen_height / 46)
    color "#e6e8ee"

style zz_emend_title is zz_emend_text:
    size int(config.screen_height / 34)
    bold True

style zz_emend_group is zz_emend_text:
    color "#ffe28a"
    bold True

style zz_emend_note is zz_emend_text:
    size int(config.screen_height / 58)
    color "#8b93a7"

style zz_emend_button is empty:
    background "#2a3140"
    hover_background "#3d4860"
    selected_background "#ffe28a"
    padding (14, 6)

style zz_emend_button_text is zz_emend_text:
    xalign 0.5
    selected_color "#14171f"

style zz_emend_tab_button is zz_emend_button:
    background None
    hover_background "#232a38"
    selected_background "#ffe28a"
    padding (16, 9)
    xfill True

style zz_emend_tab_button_text is zz_emend_button_text:
    xalign 0.0

style zz_emend_vscrollbar is empty:
    xsize 8
    unscrollable "hide"
    base_bar "#1d2230"
    thumb "#4a5570"

screen zz_emend_walkthrough():
    layer "overlay"
    zorder 999
    style_prefix "zz_emend"

    $ zz_emend_walk.tidy()

    if zz_emend_walk.in_menu() and not persistent.zz_emend_hints_off and not zz_emend_walk.UI["open"]:
        add zz_emend_walk.Hints()

    if zz_emend_walk.UI["open"] and not _in_replay:
        use zz_emend_menu
    elif not _in_replay:
        hbox:
            align (1.0, 0.0)
            offset (-12, 12)
            spacing 8
            $ status = zz_emend_walk.status()
            if status:
                frame:
                    style "default"
                    background "#171b24"
                    padding (14, 6)
                    text status substitute False
            if zz_emend_walk.TOUR["stack"]:
                textbutton "Next" action Function(zz_emend_walk.skip_one)
                textbutton "Stop" action Function(zz_emend_walk.stop_all)
            elif zz_emend_walk.in_menu():
                textbutton ("See all: on" if persistent.zz_emend_see_all else "See all: off"):
                    action ToggleField(persistent, "zz_emend_see_all")
            textbutton "Walkthrough" action Function(zz_emend_walk.ui, "open", True)

screen zz_emend_menu():
    style_prefix "zz_emend"
    $ tab = zz_emend_walk.UI["tab"]
    $ tabs = (("People", "Characters"), ("Story", "Story flags"), ("Names", "Names"))

    # Swallows clicks and keys meant for the story behind.
    button:
        style "default"
        xfill True
        yfill True
        background "#000000b8"
        action NullAction()
    key "dismiss" action NullAction()
    key "rollback" action NullAction()
    key "rollforward" action NullAction()
    key "game_menu" action Function(zz_emend_walk.ui, "open", False)

    frame:
        style "default"
        align (0.5, 0.5)
        xysize (int(config.screen_width * 0.74), int(config.screen_height * 0.82))
        background "#171b24"

        hbox:
            frame:
                style "default"
                background "#10131a"
                xsize int(config.screen_width * 0.18)
                yfill True
                padding (12, 20)

                fixed:
                    vbox:
                        spacing 4
                        text "Walkthrough" style "zz_emend_title" xpos 16
                        null height 16
                        vbox:
                            style_prefix "zz_emend_tab"
                            spacing 4
                            for name, shown in tabs:
                                textbutton shown:
                                    action Function(zz_emend_walk.ui, "tab", name)
                                    selected tab == name
                    vbox:
                        style_prefix "zz_emend_tab"
                        yalign 1.0
                        spacing 4
                        textbutton ("Hints: off" if persistent.zz_emend_hints_off else "Hints: on"):
                            action ToggleField(persistent, "zz_emend_hints_off")
                            selected False
                        textbutton ("Choice colours: off" if persistent.zz_emend_colours_off else "Choice colours: on"):
                            action Function(zz_emend_walk.toggle_colours)
                        textbutton ("See all: on" if persistent.zz_emend_see_all else "See all: off"):
                            action ToggleField(persistent, "zz_emend_see_all")
                            selected False

            frame:
                style "default"
                xfill True
                yfill True
                padding (28, 20)

                vbox:
                    spacing 14
                    fixed:
                        ysize int(config.screen_height / 18)
                        text dict(tabs)[tab] style "zz_emend_title" yalign 0.5
                        textbutton "✕":
                            align (1.0, 0.5)
                            action Function(zz_emend_walk.ui, "open", False)

                    if tab != "Names":
                        hbox:
                            spacing 8
                            textbutton "Open all routes" action Function(zz_emend_walk.open_routes)
                            if zz_emend_walk.undoable():
                                textbutton "Undo" action Function(zz_emend_walk.undo)

                    viewport:
                        mousewheel True
                        draggable True
                        scrollbars "vertical"

                        vbox:
                            spacing 6
                            xfill True
                            if tab == "Names":
                                for var in zz_emend_walk.name_variables():
                                    frame:
                                        style "default"
                                        background "#1f2532"
                                        padding (14, 7)
                                        xfill True
                                        hbox:
                                            spacing 16
                                            use zz_emend_cell(zz_emend_walk.name_label(var), 0.18)
                                            use zz_emend_cell(zz_emend_walk.get(var), 0.18)
                                            textbutton "Change" action Function(zz_emend_walk.rename, var)
                                if not zz_emend_walk.name_variables():
                                    text "This game has no name you can change."
                            else:
                                for who, rows in zz_emend_walk.variables():
                                    if bool(who) == (tab == "People"):
                                        if who:
                                            null height 6
                                            text who substitute False style "zz_emend_group"
                                        for label, var in rows:
                                            use zz_emend_row(zz_emend_walk.short(label, who), var)

screen zz_emend_row(label, var):
    style_prefix "zz_emend"
    $ value = zz_emend_walk.get(var)
    frame:
        style "default"
        background "#1f2532"
        padding (14, 7)
        xfill True
        hbox:
            spacing 8
            use zz_emend_cell(label, 0.2)
            if value is True or value is False:
                textbutton ("yes" if value else "no"):
                    xminimum int(config.screen_width * 0.06)
                    action Function(zz_emend_walk.change, var, not value)
                    selected value
            else:
                use zz_emend_cell(str(value), 0.04)
                use zz_emend_cell(zz_emend_walk.goal(var), 0.07, "zz_emend_note")
                for step in (-5, -1, 1, 5):
                    textbutton ("%+d" % step) action Function(zz_emend_walk.change, var, value + step)

# Text in a column of a set width, so rows line up.
screen zz_emend_cell(shown, wide, look="zz_emend_text"):
    frame:
        style "default"
        xsize int(config.screen_width * wide)
        yalign 0.5
        text shown substitute False style look

init 999 python:
    config.overlay_screens.append("zz_emend_walkthrough")
