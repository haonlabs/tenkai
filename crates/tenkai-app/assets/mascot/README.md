# Bintik, the Tenkai mascot

One image per state, named after the state:

| File | State | Meaning |
|---|---|---|
| `ready.png` | ready | this computer, nothing in flight |
| `waiting.png` | waiting | a pairing request is out, or an update is waiting |
| `paired.png` | paired | the boundary closed, the two devices are linked |
| `offline.png` | offline | declined, gone, or unreachable |
| `searching.png` | searching | listening on the network for devices |

The source art is `docs/mascot/<state>.svg` (square 64×64 viewBox, full colour).
GPUI's `svg()` element only paints a monochrome alpha mask, so each SVG is
rasterized to a 256×256 PNG and drawn with `img()` from `views/mark.rs`. The
checked-in PNGs keep the build free of a rasterizer dependency; regenerate any
state with:

```sh
swift crates/tenkai-app/assets/rasterize-mascot.swift \
  docs/mascot/ready.svg crates/tenkai-app/assets/mascot/ready.png
```

A missing or unreadable image is not fatal: `Mascot` falls back to the Lingkar
rings mark, which is also what this computer uses everywhere else. To drop in
new art, either replace a PNG or point the slot at another file and keep the
state names above.
