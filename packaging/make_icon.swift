// Renders a 1024x1024 Kora app icon PNG: liquid-glass indigo/cyan gradient with a white chat bubble.
import AppKit
let size = 1024.0
let img = NSImage(size: NSSize(width: size, height: size))
img.lockFocus()

let bgRect = NSRect(x: 64, y: 64, width: size - 128, height: size - 128)
let bg = NSBezierPath(roundedRect: bgRect, xRadius: 210, yRadius: 210)
NSGradient(
    starting: NSColor(red: 0.34, green: 0.45, blue: 0.98, alpha: 1.0),
    ending: NSColor(red: 0.14, green: 0.62, blue: 0.94, alpha: 1.0)
)!.draw(in: bg, angle: -55)

// Subtle top glass sheen + crisp luminous inner border
NSColor(white: 1.0, alpha: 0.14).setFill()
NSGraphicsContext.saveGraphicsState()
bg.addClip()
NSBezierPath(ovalIn: NSRect(x: 120, y: 580, width: 784, height: 480)).fill()
NSGraphicsContext.restoreGraphicsState()

NSColor(white: 1.0, alpha: 0.35).setStroke()
let rim = NSBezierPath(roundedRect: bgRect.insetBy(dx: 8, dy: 8), xRadius: 202, yRadius: 202)
rim.lineWidth = 10
rim.stroke()

// White chat bubble
NSColor(white: 1.0, alpha: 0.96).setFill()
let bubble = NSBezierPath(roundedRect: NSRect(x: 232, y: 330, width: 560, height: 400), xRadius: 140, yRadius: 140)
bubble.fill()
let tail = NSBezierPath()
tail.move(to: NSPoint(x: 330, y: 360))
tail.line(to: NSPoint(x: 280, y: 230))
tail.line(to: NSPoint(x: 450, y: 340))
tail.close()
tail.fill()

// Three dots inside the bubble
NSColor(red: 0.28, green: 0.48, blue: 0.95, alpha: 1.0).setFill()
for x in [380.0, 512.0, 644.0] {
    NSBezierPath(ovalIn: NSRect(x: x - 42, y: 488, width: 84, height: 84)).fill()
}

img.unlockFocus()
let rep = NSBitmapImageRep(data: img.tiffRepresentation!)!
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
