# Outfit

The display face for headings and the wordmark. Static instances of
[Outfit](https://github.com/Outfitio/Outfit-Fonts) taken from
[google/fonts `ofl/outfit`](https://github.com/google/fonts/tree/main/ofl/outfit):

- `Outfit-Regular.ttf` (wght 400)
- `Outfit-Medium.ttf` (wght 500)
- `Outfit-SemiBold.ttf` (wght 600)

They are instanced from `Outfit[wght].ttf` with
`fonttools varLib.instancer --update-name-table`, then the family name is set to
`Outfit` in all three so GPUI/font-kit matches weights inside one family. GPUI
loads them through `fonts::install` (`cx.text_system().add_fonts`).

Licensed under the SIL Open Font License 1.1; the full text is in `OFL.txt`
next to these files.
