
# The game's own styles are left out, so the menu reads the same in any game.
style zz_emend_text is empty:
    font "DejaVuSans.ttf"
    size zz_emend_art.px(15)
    color zz_emend_art.TEXT

style zz_emend_title is zz_emend_text:
    size zz_emend_art.px(21)

style zz_emend_note is zz_emend_text:
    size zz_emend_art.px(12)
    color zz_emend_art.MUTED

style zz_emend_value is zz_emend_text:
    size zz_emend_art.px(19)

style zz_emend_button is empty:
    background zz_emend_art.skin(zz_emend_art.RAISED, 10)
    hover_background zz_emend_art.skin(zz_emend_art.HOVER, 10)
    selected_background zz_emend_art.skin(zz_emend_art.ACCENT, 10)
    padding (zz_emend_art.px(14), zz_emend_art.px(7))

style zz_emend_button_text is zz_emend_text:
    size zz_emend_art.px(14)
    xalign 0.5
    yalign 0.5
    selected_color zz_emend_art.INK

# A button of the toolbar: only the toolbar itself has a background.
style zz_emend_tool is zz_emend_button:
    background None

style zz_emend_tool_text is zz_emend_button_text

style zz_emend_tab is zz_emend_button:
    background None
    selected_background zz_emend_art.skin(zz_emend_art.TEXT, 9)

style zz_emend_tab_text is zz_emend_button_text

style zz_emend_primary is zz_emend_button:
    background zz_emend_art.skin(zz_emend_art.ACCENT, 10)
    hover_background zz_emend_art.skin("#a5b6ff", 10)

style zz_emend_primary_text is zz_emend_button_text:
    color zz_emend_art.INK

# The four buttons around a number, joined into one control.
style zz_emend_step is zz_emend_button:
    background zz_emend_art.skin(zz_emend_art.RAISED, 2)
    hover_background zz_emend_art.skin(zz_emend_art.HOVER, 2)
    xsize zz_emend_art.px(40)
    ysize zz_emend_art.px(32)
    padding (0, 0)

style zz_emend_step_text is zz_emend_button_text:
    size zz_emend_art.px(13)

style zz_emend_first is zz_emend_step:
    background zz_emend_art.skin(zz_emend_art.RAISED, 9, "1001")
    hover_background zz_emend_art.skin(zz_emend_art.HOVER, 9, "1001")

style zz_emend_first_text is zz_emend_step_text

style zz_emend_last is zz_emend_step:
    background zz_emend_art.skin(zz_emend_art.RAISED, 9, "0110")
    hover_background zz_emend_art.skin(zz_emend_art.HOVER, 9, "0110")

style zz_emend_last_text is zz_emend_step_text

style zz_emend_option is empty:
    hover_background zz_emend_art.skin(zz_emend_art.RAISED, 8)
    padding (zz_emend_art.px(4), zz_emend_art.px(2))

style zz_emend_vscrollbar is empty:
    xsize zz_emend_art.px(6)
    unscrollable "hide"
    base_bar zz_emend_art.skin(zz_emend_art.RAISED, 3)
    thumb zz_emend_art.skin("#4b5264", 3)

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
        frame:
            style "default"
            background zz_emend_art.skin("#1d2027f2", 14)
            align (1.0, 0.0)
            offset (-zz_emend_art.px(14), zz_emend_art.px(12))
            padding (zz_emend_art.px(5), zz_emend_art.px(5))
            hbox:
                spacing zz_emend_art.px(4)
                $ status = zz_emend_walk.status()
                if status:
                    frame:
                        style "default"
                        yalign 0.5
                        padding (zz_emend_art.px(10), 0)
                        text status substitute False
                if zz_emend_walk.TOUR["stack"]:
                    textbutton "Next" style "zz_emend_tool" text_style "zz_emend_tool_text" action Function(zz_emend_walk.skip_one)
                    textbutton "Stop" style "zz_emend_tool" text_style "zz_emend_tool_text" action Function(zz_emend_walk.stop_all)
                elif zz_emend_walk.in_menu():
                    use zz_emend_tool("eye", "See all", ToggleField(persistent, "zz_emend_see_all"), bool(persistent.zz_emend_see_all))
                use zz_emend_tool("book", "Walkthrough", Function(zz_emend_walk.ui, "open", True), False)

screen zz_emend_tool(name, words, does, on):
    button:
        style "zz_emend_tool"
        action does
        selected on
        hbox:
            spacing zz_emend_art.px(8)
            add zz_emend_art.icon(name, 17, zz_emend_art.INK if on else zz_emend_art.TEXT) yalign 0.5
            text words style "zz_emend_tool_text" yalign 0.5

screen zz_emend_menu():
    style_prefix "zz_emend"
    $ tab = zz_emend_walk.UI["tab"]
    $ tabs = (("People", "People"), ("Story", "Story"), ("Names", "Names"))
    $ wide = max(zz_emend_art.px(480), int(config.screen_width * 0.36))
    $ tall = config.screen_height - zz_emend_art.px(24)
    $ inner = wide - zz_emend_art.px(44)
    $ rows_wide = inner - zz_emend_art.px(16)
    $ rows_tall = tall - zz_emend_art.px(312 if tab != "Names" else 268)

    # Swallows clicks and keys meant for the story behind.
    button:
        style "default"
        xfill True
        yfill True
        background "#00000066"
        action NullAction()
    key "dismiss" action NullAction()
    key "rollback" action NullAction()
    key "rollforward" action NullAction()
    key "game_menu" action Function(zz_emend_walk.ui, "open", False)

    frame:
        style "default"
        background zz_emend_art.skin("#1d2027fa", 18)
        align (1.0, 0.5)
        xoffset -zz_emend_art.px(12)
        xysize (wide, tall)
        padding (zz_emend_art.px(22), zz_emend_art.px(18))

        vbox:
            spacing zz_emend_art.px(10)

            fixed:
                xysize (inner, zz_emend_art.px(34))
                text "Walkthrough" style "zz_emend_title" yalign 0.5
                textbutton "✕":
                    align (1.0, 0.5)
                    action Function(zz_emend_walk.ui, "open", False)

            frame:
                style "default"
                background zz_emend_art.skin(zz_emend_art.RAISED, 12)
                padding (zz_emend_art.px(4), zz_emend_art.px(4))
                hbox:
                    spacing zz_emend_art.px(4)
                    for name, shown in tabs:
                        textbutton shown:
                            style "zz_emend_tab"
                            text_style "zz_emend_tab_text"
                            xsize (inner - zz_emend_art.px(16)) // 3
                            action Function(zz_emend_walk.ui, "tab", name)
                            selected tab == name

            if tab != "Names":
                hbox:
                    spacing zz_emend_art.px(8)
                    textbutton "Open all routes" style "zz_emend_primary" text_style "zz_emend_primary_text" action Function(zz_emend_walk.open_routes)
                    if zz_emend_walk.undoable():
                        textbutton "Undo" action Function(zz_emend_walk.undo)

            viewport:
                xsize inner
                ysize rows_tall
                mousewheel True
                draggable True
                scrollbars "vertical"

                vbox:
                    spacing zz_emend_art.px(2)
                    if tab == "Names":
                        for var in zz_emend_walk.name_variables():
                            fixed:
                                xysize (rows_wide, zz_emend_art.px(48))
                                vbox:
                                    yalign 0.5
                                    text zz_emend_walk.name_label(var) substitute False style "zz_emend_note"
                                    text zz_emend_walk.get(var) substitute False
                                textbutton "Change":
                                    align (1.0, 0.5)
                                    action Function(zz_emend_walk.rename, var)
                        if not zz_emend_walk.name_variables():
                            text "This game has no name you can change."
                    else:
                        for who, rows in zz_emend_walk.variables():
                            if bool(who) == (tab == "People"):
                                if who:
                                    null height zz_emend_art.px(8)
                                    hbox:
                                        spacing zz_emend_art.px(10)
                                        fixed:
                                            xysize (zz_emend_art.px(30), zz_emend_art.px(30))
                                            add zz_emend_art.dot(zz_emend_walk.face(who), 30)
                                            text zz_emend_walk.initial(who) substitute False align (0.5, 0.5)
                                        text who substitute False yalign 0.5
                                for label, var in rows:
                                    use zz_emend_row(zz_emend_walk.short(label, who), var, rows_wide)

            frame:
                style "default"
                top_padding zz_emend_art.px(8)
                vbox:
                    spacing zz_emend_art.px(2)
                    use zz_emend_option("Hints beside choices", not persistent.zz_emend_hints_off, ToggleField(persistent, "zz_emend_hints_off"), inner)
                    use zz_emend_option("Colour the choices", not persistent.zz_emend_colours_off, Function(zz_emend_walk.toggle_colours), inner)
                    use zz_emend_option("See all answers", bool(persistent.zz_emend_see_all), ToggleField(persistent, "zz_emend_see_all"), inner)
                    use zz_emend_option("Keep every path's progress", not persistent.zz_emend_keep_off, ToggleField(persistent, "zz_emend_keep_off"), inner)

screen zz_emend_option(words, on, does, wide):
    button:
        style "zz_emend_option"
        xsize wide
        action does
        selected False
        fixed:
            ysize zz_emend_art.px(28)
            text words style "zz_emend_text" yalign 0.5
            fixed:
                align (1.0, 0.5)
                xysize (zz_emend_art.px(38), zz_emend_art.px(22))
                frame:
                    style "default"
                    background zz_emend_art.skin(zz_emend_art.ACCENT if on else zz_emend_art.LINE, 11)
                    xysize (zz_emend_art.px(38), zz_emend_art.px(22))
                add zz_emend_art.dot(zz_emend_art.INK if on else "#c6ccd8", 16) xpos zz_emend_art.px(19 if on else 3) ypos zz_emend_art.px(3)

screen zz_emend_row(label, var, wide):
    style_prefix "zz_emend"
    $ value = zz_emend_walk.get(var)
    $ goal = zz_emend_walk.goal(var)
    $ share = zz_emend_walk.share(var)
    frame:
        style "default"
        xsize wide
        top_padding zz_emend_art.px(4)
        bottom_padding zz_emend_art.px(4)
        vbox:
            spacing zz_emend_art.px(3)
            fixed:
                xysize (wide, zz_emend_art.px(40))
                vbox:
                    yalign 0.5
                    xmaximum wide - zz_emend_art.px(230)
                    text label substitute False
                    if goal:
                        text goal style "zz_emend_note"
                hbox:
                    align (1.0, 0.5)
                    spacing zz_emend_art.px(2)
                    if value is True or value is False:
                        textbutton ("yes" if value else "no"):
                            xsize zz_emend_art.px(72)
                            action Function(zz_emend_walk.change, var, not value)
                            selected value
                    else:
                        textbutton "-5" style "zz_emend_first" text_style "zz_emend_first_text" action Function(zz_emend_walk.change, var, value - 5)
                        textbutton "-1" style "zz_emend_step" text_style "zz_emend_step_text" action Function(zz_emend_walk.change, var, value - 1)
                        fixed:
                            xysize (zz_emend_art.px(56), zz_emend_art.px(32))
                            text str(value) substitute False style "zz_emend_value" align (0.5, 0.5)
                        textbutton "+1" style "zz_emend_step" text_style "zz_emend_step_text" action Function(zz_emend_walk.change, var, value + 1)
                        textbutton "+5" style "zz_emend_last" text_style "zz_emend_last_text" action Function(zz_emend_walk.change, var, value + 5)
            # How near the number is to the most the story asks of it.
            if share is not None:
                fixed:
                    xysize (wide, zz_emend_art.px(4))
                    frame:
                        style "default"
                        background zz_emend_art.skin(zz_emend_art.RAISED, 2)
                        xysize (wide, zz_emend_art.px(4))
                    frame:
                        style "default"
                        background zz_emend_art.skin(zz_emend_art.ACCENT, 2)
                        xysize (max(zz_emend_art.px(4), int(wide * share)), zz_emend_art.px(4))

init 999 python:
    config.overlay_screens.append("zz_emend_walkthrough")
