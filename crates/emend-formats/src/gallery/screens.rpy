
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

# The buttons wear the game's own button and text styles, so they look like part
# of its gallery. The frame behind them keeps them readable on any picture.
style zz_emend_gallery_frame is empty:
    background "#000000c0"
    padding (10, 8)

style zz_emend_gallery_text is text:
    size int(config.screen_height / 48)

style zz_emend_gallery_button is button:
    padding (12, 5)

style zz_emend_gallery_button_text is button_text:
    size int(config.screen_height / 48)
    selected_color "#ffffff"
    selected_underline True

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
