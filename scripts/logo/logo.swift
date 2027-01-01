// Malt das App-Symbol und den Hintergrund des DMG: swift scripts/logo/logo.swift <Ordner>
import AppKit
let out = CommandLine.arguments[1]
func c(_ h: Int, _ a: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(h >> 16) / 255, green: CGFloat(h >> 8 & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: a)
}
func png(_ name: String, _ w: Int, _ h: Int, _ scale: CGFloat = 1, _ draw: () -> Void) {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8, samplesPerPixel: 4,
                               hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    NSGraphicsContext.current!.cgContext.scaleBy(x: scale, y: scale)
    draw()
    NSGraphicsContext.restoreGraphicsState()
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(out)/\(name).png"))
}
func round(_ r: NSRect, _ radius: CGFloat) -> NSBezierPath { NSBezierPath(roundedRect: r, xRadius: radius, yRadius: radius) }
func shadow(_ blur: CGFloat, _ dy: CGFloat, _ a: CGFloat) {
    let s = NSShadow(); s.shadowBlurRadius = blur; s.shadowOffset = NSSize(width: 0, height: dy); s.shadowColor = c(0x04150c, a); s.set()
}
func saved(_ f: () -> Void) { NSGraphicsContext.saveGraphicsState(); f(); NSGraphicsContext.restoreGraphicsState() }

/// Ein Blatt Papier mit Eselsohr schaut durch ein Fenster mit vier Scheiben.
func symbol() {
    let tile = round(NSRect(x: 100, y: 100, width: 824, height: 824), 186)
    saved { shadow(28, -12, 0.35); c(0x1f6b47).setFill(); tile.fill() }
    NSGradient(starting: c(0x3fa873), ending: c(0x14492f))!.draw(in: tile, angle: -90)
    let paper = NSBezierPath()
    paper.move(to: NSPoint(x: 300, y: 220)); paper.line(to: NSPoint(x: 300, y: 804)); paper.line(to: NSPoint(x: 590, y: 804))
    paper.line(to: NSPoint(x: 724, y: 670)); paper.line(to: NSPoint(x: 724, y: 220)); paper.close()
    paper.lineJoinStyle = .round; paper.lineWidth = 28
    saved { shadow(40, -16, 0.45); c(0xfbfdfb).setFill(); c(0xfbfdfb).setStroke(); paper.fill(); paper.stroke() }
    c(0xfbfdfb).setFill(); paper.fill()
    let ear = NSBezierPath()
    ear.move(to: NSPoint(x: 590, y: 812)); ear.line(to: NSPoint(x: 590, y: 670)); ear.line(to: NSPoint(x: 732, y: 670)); ear.close()
    ear.lineJoinStyle = .round; ear.lineWidth = 12
    c(0xb9dcc8).setFill(); c(0xb9dcc8).setStroke(); ear.fill(); ear.stroke()
    // Fenster mit vier Scheiben auf dem Blatt
    let frame = NSRect(x: 372, y: 300, width: 280, height: 280)
    c(0x1f7a50).setFill(); round(frame, 44).fill()
    let pane: CGFloat = 104
    for (x, y, tone) in [(396, 452, 0xd9f2e4), (524, 452, 0xbfe6d0), (396, 324, 0xbfe6d0), (524, 324, 0x9fd8b8)] as [(CGFloat, CGFloat, Int)] {
        c(tone).setFill(); round(NSRect(x: x, y: y, width: pane, height: pane), 18).fill()
    }
}
for (name, px) in [("icon_16x16", 16), ("icon_16x16@2x", 32), ("icon_32x32", 32), ("icon_32x32@2x", 64), ("icon_128x128", 128),
                   ("icon_128x128@2x", 256), ("icon_256x256", 256), ("icon_256x256@2x", 512), ("icon_512x512", 512), ("icon_512x512@2x", 1024)] {
    png(name, px, px, CGFloat(px) / 1024, symbol)
}
for (name, scale) in [("hintergrund", 1), ("hintergrund@2x", 2)] as [(String, CGFloat)] {
    png(name, Int(660 * scale), Int(440 * scale), scale) {
        NSGradient(starting: c(0xf6fbf8), ending: c(0xd8ebe0))!.draw(in: NSRect(x: 0, y: 0, width: 660, height: 440), angle: -90)
        let p = NSMutableParagraphStyle(); p.alignment = .center
        ("Papierfenster" as NSString).draw(in: NSRect(x: 0, y: 372, width: 660, height: 36), withAttributes: [
            .font: NSFont.systemFont(ofSize: 24, weight: .semibold), .foregroundColor: c(0x17472f), .paragraphStyle: p])
        ("Symbol auf „Programme“ ziehen  ·  Drag the icon to the folder" as NSString).draw(
            in: NSRect(x: 0, y: 40, width: 660, height: 20), withAttributes: [
                .font: NSFont.systemFont(ofSize: 13), .foregroundColor: c(0x3c6350), .paragraphStyle: p])
        let arrow = NSBezierPath(); arrow.lineWidth = 7; arrow.lineCapStyle = .round; arrow.lineJoinStyle = .round
        arrow.move(to: NSPoint(x: 282, y: 235)); arrow.line(to: NSPoint(x: 378, y: 235))
        arrow.move(to: NSPoint(x: 354, y: 259)); arrow.line(to: NSPoint(x: 378, y: 235)); arrow.line(to: NSPoint(x: 354, y: 211))
        c(0x2f8a5c).setStroke(); arrow.stroke()
    }
}
