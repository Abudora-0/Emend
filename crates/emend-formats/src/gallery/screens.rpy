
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

# The buttons over the game's own gallery.
style zz_emend_gallery_button is empty:
    hover_background zz_emend_art.skin(zz_emend_art.HOVER, 9)
    selected_background zz_emend_art.skin(zz_emend_art.ACCENT, 9)
    padding (zz_emend_art.px(12), zz_emend_art.px(6))

style zz_emend_gallery_button_text is empty:
    font "DejaVuSans.ttf"
    size zz_emend_art.px(14)
    color zz_emend_art.TEXT
    selected_color zz_emend_art.INK
    yalign 0.5

screen zz_emend_gallery_bar():
    layer "overlay"
    zorder 2000

    frame:
        style "default"
        background zz_emend_art.skin("#1d2027f2", 13)
        padding (zz_emend_art.px(4), zz_emend_art.px(4))
        align (1.0, 0.0)
        # Below the walkthrough mod's own button.
        offset (-zz_emend_art.px(14), zz_emend_art.px(64))
        hbox:
            spacing zz_emend_art.px(4)
            use zz_emend_gallery_choice("unlock", "Unlock all", True)
            use zz_emend_gallery_choice("lock", "Lock unseen", False)

screen zz_emend_gallery_choice(name, words, value):
    $ on = bool(persistent.zz_emend_gallery_unlock) == value
    button:
        style "zz_emend_gallery_button"
        action Function(zz_emend_gallery.switch, value)
        selected on
        hbox:
            spacing zz_emend_art.px(8)
            add zz_emend_art.icon(name, 16, zz_emend_art.INK if on else zz_emend_art.TEXT) yalign 0.5
            text words style "zz_emend_gallery_button_text"
