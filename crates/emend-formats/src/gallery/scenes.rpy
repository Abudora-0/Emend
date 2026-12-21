
# The scenes gallery, for games that have none.
style zz_emend_scenes_text is empty:
    font "DejaVuSans.ttf"
    size zz_emend_art.px(15)
    color zz_emend_art.TEXT

style zz_emend_scenes_title is zz_emend_scenes_text:
    size zz_emend_art.px(30)

style zz_emend_scenes_note is zz_emend_scenes_text:
    size zz_emend_art.px(12)
    color zz_emend_art.MUTED

style zz_emend_scenes_cell is empty:
    background zz_emend_art.skin(zz_emend_art.PANEL, 12)
    hover_background zz_emend_art.skin(zz_emend_art.HOVER, 12)
    padding (zz_emend_art.px(7), zz_emend_art.px(7))

style zz_emend_scenes_button is empty:
    background zz_emend_art.skin(zz_emend_art.RAISED, 10)
    hover_background zz_emend_art.skin(zz_emend_art.HOVER, 10)
    selected_background zz_emend_art.skin(zz_emend_art.ACCENT, 10)
    padding (zz_emend_art.px(14), zz_emend_art.px(7))
    xminimum zz_emend_art.px(36)

style zz_emend_scenes_button_text is zz_emend_scenes_text:
    size zz_emend_art.px(14)
    xalign 0.5
    yalign 0.5
    selected_color zz_emend_art.INK
    insensitive_color "#5d6475"

screen zz_emend_scenes():
    tag menu
    modal True
    style_prefix "zz_emend_scenes"

    $ gallery, entries = zz_emend_gallery.scenes()
    $ shown, current, pages = zz_emend_gallery.page()
    $ opened = zz_emend_gallery.scenes_open()
    $ full = config.screen_width - zz_emend_art.px(72)
    $ gap = zz_emend_art.px(14)
    # Four across and three down, whatever the shape of the screen.
    $ wide = min(int((full - 3 * gap) / 4) - zz_emend_art.px(14), int((config.screen_height - zz_emend_art.px(392)) / 3 * 16 / 9))
    $ high = int(wide * 9 / 16)

    key "game_menu" action Return()
    key "K_PAGEUP" action Function(zz_emend_gallery.turn, current - 1)
    key "K_PAGEDOWN" action Function(zz_emend_gallery.turn, current + 1)

    # The game's own menu backdrop when it has one.
    if hasattr(gui, "game_menu_background") and gui.game_menu_background:
        add gui.game_menu_background
    else:
        add Solid("#0d1015")
    add Solid("#000000a8")

    vbox:
        xpos zz_emend_art.px(36)
        ypos zz_emend_art.px(26)
        xsize full
        spacing zz_emend_art.px(16)

        fixed:
            xysize (full, zz_emend_art.px(62))
            vbox:
                spacing zz_emend_art.px(6)
                text "Scenes" style "zz_emend_scenes_title"
                hbox:
                    spacing zz_emend_art.px(10)
                    fixed:
                        yalign 0.5
                        xysize (zz_emend_art.px(220), zz_emend_art.px(6))
                        frame:
                            style "default"
                            background zz_emend_art.skin(zz_emend_art.LINE, 3)
                            xysize (zz_emend_art.px(220), zz_emend_art.px(6))
                        if opened:
                            frame:
                                style "default"
                                background zz_emend_art.skin(zz_emend_art.ACCENT, 3)
                                xysize (max(zz_emend_art.px(6), int(zz_emend_art.px(220) * opened / len(entries))), zz_emend_art.px(6))
                    text "%d of %d open" % (opened, len(entries)) style "zz_emend_scenes_note" yalign 0.5
            hbox:
                align (1.0, 0.5)
                spacing zz_emend_art.px(8)
                textbutton "Unlock all":
                    action Function(zz_emend_gallery.switch, True)
                    selected bool(persistent.zz_emend_gallery_unlock)
                textbutton "Lock unseen":
                    action Function(zz_emend_gallery.switch, False)
                    selected not persistent.zz_emend_gallery_unlock
                textbutton "Return" action Return()

        if not entries:
            text "No pictures were found in this game's script."
        elif not zz_emend_gallery.marked():
            text "This game does not mark its special scenes, so every scene is listed." style "zz_emend_scenes_note"

        grid 4 3:
            xalign 0.5
            spacing gap
            for entry in shown:
                # None while the scene is locked, which makes the button inert.
                $ opens = gallery.Action(entry["button"])
                $ note = "%d pictures" % entry["count"]
                if entry["who"]:
                    $ note = "%s, %s" % (entry["who"], note)
                button:
                    style "zz_emend_scenes_cell"
                    action opens
                    xsize wide + zz_emend_art.px(14)
                    vbox:
                        spacing zz_emend_art.px(5)
                        fixed:
                            xysize (wide, high)
                            if opens and entry["thumb"]:
                                add Transform(entry["thumb"], xysize=(wide, high), fit="cover")
                            else:
                                add Solid("#12141a")
                                if opens:
                                    text "Video" style "zz_emend_scenes_note" align (0.5, 0.5)
                                else:
                                    add zz_emend_art.icon("lock", 26, zz_emend_art.MUTED) align (0.5, 0.5)
                            if entry["video"] and opens:
                                frame:
                                    style "default"
                                    background zz_emend_art.skin("#000000b0", 8)
                                    padding (zz_emend_art.px(8), zz_emend_art.px(2))
                                    pos (zz_emend_art.px(6), zz_emend_art.px(6))
                                    text u"▶ Video" style "zz_emend_scenes_note" color "#ffffff"
                        text entry["title"] substitute False
                        text note style "zz_emend_scenes_note" substitute False
            for i in range(12 - len(shown)):
                null

    if pages > 1:
        hbox:
            align (0.5, 1.0)
            yoffset -zz_emend_art.px(20)
            spacing zz_emend_art.px(6)
            textbutton "Previous" action Function(zz_emend_gallery.turn, current - 1) sensitive current > 0
            for n in zz_emend_gallery.numbers(current, pages):
                if n is None:
                    text "..." style "zz_emend_scenes_note" yalign 0.5
                else:
                    textbutton str(n + 1) action Function(zz_emend_gallery.turn, n) selected n == current
            textbutton "Next" action Function(zz_emend_gallery.turn, current + 1) sensitive current < pages - 1

screen zz_emend_scenes_open():
    layer "overlay"
    zorder 2000

    button:
        style "zz_emend_scenes_button"
        background zz_emend_art.skin("#1d2027f2", 12)
        align (1.0, 0.0)
        offset (-zz_emend_art.px(14), zz_emend_art.px(12))
        action ShowMenu("zz_emend_scenes")
        text "Scenes" style "zz_emend_scenes_button_text"

init 999 python:
    config.interact_callbacks.append(zz_emend_gallery.update_opener)
