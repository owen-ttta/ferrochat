// Renders a 1024x1024 app icon PNG: orange rounded square with a white chat bubble.
import AppKit
let size = 1024.0
let img = NSImage(size: NSSize(width: size, height: size))
img.lockFocus()
let bg = NSBezierPath(roundedRect: NSRect(x: 64, y: 64, width: size-128, height: size-128), xRadius: 200, yRadius: 200)
NSGradient(starting: NSColor(red: 0.95, green: 0.48, blue: 0.22, alpha: 1), ending: NSColor(red: 0.75, green: 0.30, blue: 0.12, alpha: 1))!.draw(in: bg, angle: -90)
NSColor.white.setFill()
let bubble = NSBezierPath(roundedRect: NSRect(x: 232, y: 330, width: 560, height: 400), xRadius: 140, yRadius: 140)
bubble.fill()
let tail = NSBezierPath()
tail.move(to: NSPoint(x: 330, y: 360)); tail.line(to: NSPoint(x: 280, y: 230)); tail.line(to: NSPoint(x: 450, y: 340)); tail.close(); tail.fill()
NSColor(red: 0.85, green: 0.38, blue: 0.16, alpha: 1).setFill()
for x in [380.0, 512.0, 644.0] { NSBezierPath(ovalIn: NSRect(x: x-42, y: 488, width: 84, height: 84)).fill() }
img.unlockFocus()
let rep = NSBitmapImageRep(data: img.tiffRepresentation!)!
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
