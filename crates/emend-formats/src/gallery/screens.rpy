
init 999 python:
    def zz_emend_open_galleries():
        # The button and image classes are private, so a throwaway gallery hands them over.
        probe = Gallery()
        probe.button("zz_emend")
        probe.image("zz_emend")
        button = probe.buttons["zz_emend"]
        swap = zz_emend_gallery.swap
        swap(type(button), "check_unlock", lambda self: bool(self.images))
        swap(type(button.images[0]), "check_unlock", lambda self, all_prior: True)
        swap(MusicRoom, "is_unlocked", lambda self, filename: True)
        swap(Replay, "get_sensitive", lambda self: True)

    zz_emend_open_galleries()
    zz_emend_gallery.open_records()
    zz_emend_gallery.open_functions()
    config.interact_callbacks.append(zz_emend_gallery.update_bar)

# The game's own styles are left out, so the buttons read the same in any game.
style zz_emend_gallery_frame is empty:
    background "#14181df2"
    padding (10, 8)

style zz_emend_gallery_text is empty:
    font "DejaVuSans.ttf"
    size int(config.screen_height / 48)
    color "#b0b8c0"

style zz_emend_gallery_button is empty:
    background "#2a333d"
    hover_background "#41515f"
    selected_background "#ffe28a"
    padding (14, 6)

style zz_emend_gallery_button_text is zz_emend_gallery_text:
    color "#e6e6e6"
    selected_color "#1a1a22"

screen zz_emend_gallery_bar():
    layer "overlay"
    zorder 2000
    style_prefix "zz_emend_gallery"

    frame:
        align (1.0, 0.0)
        # Below the walkthrough mod's own button.
        offset (-16, 64)
        hbox:
            spacing 6
            textbutton "Unlock all":
                action Function(zz_emend_gallery.switch, True)
                selected bool(persistent.zz_emend_gallery_unlock)
            textbutton "Lock unseen":
                action Function(zz_emend_gallery.switch, False)
                selected not persistent.zz_emend_gallery_unlock
