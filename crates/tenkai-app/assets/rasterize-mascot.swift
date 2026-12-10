import AppKit

// Rasterize docs/mascot/ready.svg to crates/tenkai-app/assets/bintik-ready.png.
// GPUI's svg() element only paints a monochrome alpha mask, so the coloured
// mascot is drawn as a normal image from this PNG. The SVG stays the source.
//
//   swift crates/tenkai-app/assets/rasterize-mascot.swift \
//     docs/mascot/ready.svg crates/tenkai-app/assets/bintik-ready.png

let src = CommandLine.arguments[1]
let dst = CommandLine.arguments[2]
guard let image = NSImage(contentsOfFile: src) else {
    print("could not read \(src)")
    exit(1)
}
let side = 256.0
let size = NSSize(width: side, height: side)
guard let rep = NSBitmapImageRep(
    bitmapDataPlanes: nil,
    pixelsWide: Int(side),
    pixelsHigh: Int(side),
    bitsPerSample: 8,
    samplesPerPixel: 4,
    hasAlpha: true,
    isPlanar: false,
    colorSpaceName: .deviceRGB,
    bytesPerRow: 0,
    bitsPerPixel: 0
) else {
    print("could not create bitmap")
    exit(1)
}
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
image.draw(in: NSRect(origin: .zero, size: size))
NSGraphicsContext.restoreGraphicsState()
guard let png = rep.representation(using: .png, properties: [:]) else {
    print("could not encode PNG")
    exit(1)
}
try png.write(to: URL(fileURLWithPath: dst))
print("wrote \(dst)")
