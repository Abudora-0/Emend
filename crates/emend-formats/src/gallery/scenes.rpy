
# The scenes gallery, for games that have none. Its styles leave the game's own
# out, so it reads the same in any game.
style zz_emend_scenes_frame is empty:
    background "#0d1015"
    padding (56, 40)

style zz_emend_scenes_text is empty:
    font "DejaVuSans.ttf"
    size int(config.screen_height / 46)
    color "#e6e8ee"

# Not bold: Ren'Py 7.4 looks for a bold DejaVu file that it does not ship.
style zz_emend_scenes_title is zz_emend_scenes_text:
    size int(config.screen_height / 20)

style zz_emend_scenes_note is zz_emend_scenes_text:
    size int(config.screen_height / 58)
    color "#8b93a7"

style zz_emend_scenes_cell is empty:
    background "#171b24"
    hover_background "#2a3140"
    padding (6, 6)

style zz_emend_scenes_button is empty:
    background "#2a333d"
    hover_background "#41515f"
    padding (22, 8)

style zz_emend_scenes_button_text is zz_emend_scenes_text:
    color "#e6e6e6"

style zz_emend_scenes_vscrollbar is empty:
    xsize 8
    unscrollable "hide"
    base_bar "#1d2230"
    thumb "#4a5570"

screen zz_emend_scenes():
    tag menu
    modal True
    style_prefix "zz_emend_scenes"

    $ gallery, entries = zz_emend_gallery.scenes()
    # Four cells, with the padding, the gaps and the scroll bar taken off.
    $ wide = int((config.screen_width - 112 - 3 * 22 - 28) / 4) - 12
    $ high = int(wide * 9 / 16)

    key "game_menu" action Return()

    frame:
        xfill True
        yfill True

        vbox:
            spacing 6
            text "Scenes" style "zz_emend_scenes_title"
            text "%d of %d scenes open" % (zz_emend_gallery.scenes_open(), len(entries)) style "zz_emend_scenes_note"
            null height 14

            if not entries:
                text "No pictures were found in this game's script."

            vpgrid:
                cols 4
                spacing 22
                xfill True
                ysize int(config.screen_height * 0.7)
                mousewheel True
                draggable True
                scrollbars "vertical"

                for entry in entries:
                    # None while the scene is locked, which makes the button inert.
                    $ opens = gallery.Action(entry["button"])
                    $ note = ("%s | %d pictures" % (entry["who"], entry["count"])) if entry["who"] else "%d pictures" % entry["count"]
                    button:
                        style "zz_emend_scenes_cell"
                        action opens
                        xsize wide + 12
                        vbox:
                            spacing 6
                            fixed:
                                xysize (wide, high)
                                if opens and entry["thumb"]:
                                    add Transform(entry["thumb"], xysize=(wide, high), fit="cover")
                                else:
                                    add Solid("#0d1015")
                                    text ("Video" if opens else "Locked") style "zz_emend_scenes_note" align (0.5, 0.5)
                            text entry["title"] substitute False
                            text note style "zz_emend_scenes_note" substitute False

            null height 14
            textbutton "Return" action Return() style "zz_emend_scenes_button"

screen zz_emend_scenes_open():
    layer "overlay"
    zorder 2000
    style_prefix "zz_emend_gallery"

    frame:
        align (1.0, 0.0)
        offset (-16, 16)
        textbutton "Scenes" action ShowMenu("zz_emend_scenes")

init 999 python:
    config.interact_callbacks.append(zz_emend_gallery.update_opener)
