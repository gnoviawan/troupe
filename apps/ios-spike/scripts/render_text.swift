// Renders a text file to a PNG (monospaced, white background) so text evidence can sit beside
// the simulator screenshots. Usage: swift render_text.swift <in.txt> <out.png>
import AppKit

let arguments = CommandLine.arguments
let text = try String(contentsOfFile: arguments[1], encoding: .utf8)
let attributes: [NSAttributedString.Key: Any] = [
    .font: NSFont.monospacedSystemFont(ofSize: 13, weight: .regular),
    .foregroundColor: NSColor.black,
]
let string = NSAttributedString(string: text, attributes: attributes)
let bounds = string.boundingRect(with: NSSize(width: 1600, height: 100_000), options: [.usesLineFragmentOrigin])
let margin: CGFloat = 24
let size = NSSize(width: ceil(bounds.width) + margin * 2, height: ceil(bounds.height) + margin * 2)
let scale = 2
guard let bitmap = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: Int(size.width) * scale, pixelsHigh: Int(size.height) * scale,
    bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
    colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
) else { fatalError("no bitmap") }
bitmap.size = size
NSGraphicsContext.saveGraphicsState()
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
NSColor.white.setFill()
NSRect(origin: .zero, size: size).fill()
string.draw(in: NSRect(x: margin, y: margin, width: size.width - margin * 2, height: size.height - margin * 2))
NSGraphicsContext.restoreGraphicsState()
try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: arguments[2]))
