import AppKit
import CoreImage

// Drives the real app on a Mac: shows codes in a window, presses the shortcut,
// clicks, and checks the clipboard. Start Screen Code first, then run:
//   swiftc tests/e2e/mac.swift -o /tmp/e2e && /tmp/e2e <folder for screenshots>
// The program that runs it needs the Accessibility permission.
let out = CommandLine.arguments[1]
let app = NSApplication.shared
app.setActivationPolicy(.regular)

func code(_ filter: String, _ text: String, _ scale: CGFloat) -> NSImage {
    let f = CIFilter(name: filter)!
    f.setValue(text.data(using: .utf8)!, forKey: "inputMessage")
    let ci = f.outputImage!.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
    let rep = NSCIImageRep(ciImage: ci)
    let img = NSImage(size: rep.size); img.addRepresentation(rep); return img
}
let codes: [(String, NSImage)] = [
    ("https://example.com/qr?id=42", code("CIQRCodeGenerator", "https://example.com/qr?id=42", 4)),
    ("ABC-000123", code("CICode128BarcodeGenerator", "ABC-000123", 1.5)),
    ("AZTEC TICKET 7", code("CIAztecCodeGenerator", "AZTEC TICKET 7", 4)),
    ("PDF417 on screen", code("CIPDF417BarcodeGenerator", "PDF417 on screen", 1.5)),
    ("small one", code("CIQRCodeGenerator", "small one", 1)),
]
// Not seen when the overlay opens; only a click there finds it.
let blurry = NSImage(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("blurry.png"))!
let pixels = blurry.representations[0]
let scale = NSScreen.screens[0].backingScaleFactor
blurry.size = NSSize(width: CGFloat(pixels.pixelsWide) / scale, height: CGFloat(pixels.pixelsHigh) / scale)

let codesH: CGFloat = 260
let W: CGFloat = 900, H: CGFloat = codesH + blurry.size.height
let win = NSWindow(contentRect: NSRect(x: 40, y: 100, width: W, height: H), styleMask: [.titled], backing: .buffered, defer: false)
win.title = "Screen Code test"
let view = NSView(frame: NSRect(x: 0, y: 0, width: W, height: H))
view.wantsLayer = true; view.layer!.backgroundColor = NSColor.white.cgColor
win.contentView = view
var spots: [(String, CGPoint)] = []
var x: CGFloat = 30
for (text, img) in codes {
    let v = NSImageView(frame: NSRect(x: x, y: 70, width: img.size.width, height: img.size.height))
    v.image = img; v.imageScaling = .scaleNone; view.addSubview(v)
    spots.append((text, CGPoint(x: x + img.size.width / 2, y: 70 + img.size.height / 2)))
    x += img.size.width + 40
}
let photo = NSImageView(frame: NSRect(origin: CGPoint(x: 30, y: codesH), size: blurry.size))
photo.image = blurry; photo.imageScaling = .scaleNone; view.addSubview(photo)
let blurrySpot = CGPoint(x: photo.frame.midX, y: photo.frame.midY)
let screenH = NSScreen.screens[0].frame.height
func global(_ p: CGPoint) -> CGPoint {
    let r = win.convertPoint(toScreen: p); return CGPoint(x: r.x, y: screenH - r.y)
}
func wait(_ s: Double) { RunLoop.current.run(until: Date().addingTimeInterval(s)) }
func key(_ k: CGKeyCode, _ flags: CGEventFlags) {
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: k, keyDown: down)!
        e.flags = flags; e.post(tap: .cghidEventTap); usleep(30000)
    }
}
func click(_ p: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: p, mouseButton: .left)!.post(tap: .cghidEventTap); usleep(60000)
    for t in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)!.post(tap: .cghidEventTap); usleep(40000)
    }
}
func drag(_ a: CGPoint, _ b: CGPoint) {
    let steps = 10
    for step in 0...steps {
        let part = CGFloat(step) / CGFloat(steps)
        let p = CGPoint(x: a.x + (b.x - a.x) * part, y: a.y + (b.y - a.y) * part)
        for t in step == 0 ? [CGEventType.mouseMoved, .leftMouseDown] : step == steps ? [.leftMouseDragged, .leftMouseUp] : [.leftMouseDragged] {
            CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)!.post(tap: .cghidEventTap); usleep(30000)
        }
    }
}
func shot(_ name: String) {
    let p = Process(); p.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture"); p.arguments = ["-x", "\(out)/\(name).png"]; try! p.run(); p.waitUntilExit()
}
/// Whether Screen Code is covering the screen.
func overlayUp() -> Bool {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    return list.contains { ($0[kCGWindowOwnerName as String] as? String ?? "").lowercased().contains("screen") && ($0[kCGWindowLayer as String] as? Int) == 1000 && ((($0[kCGWindowBounds as String] as? [String: Any])?["Width"] as? Double) ?? 0) >= NSScreen.screens[0].frame.width }
}
func front() -> String { NSWorkspace.shared.frontmostApplication?.localizedName ?? "?" }

guard AXIsProcessTrusted() else {
    print("This program may not press keys. Allow it under Privacy & Security > Accessibility.")
    exit(2)
}
shot("0-first-run")
let pb = NSPasteboard.general
let before = pb.string(forType: .string)
win.makeKeyAndOrderFront(nil); app.activate(ignoringOtherApps: true); wait(0.8)
let me = front()
var failures = 0
func check(_ ok: Bool, _ what: String) { print(ok ? "PASS" : "FAIL", what); if !ok { failures += 1; shot("failed-\(failures)") } }

for (i, (text, p)) in spots.enumerated() {
    pb.clearContents()
    key(8, [.maskControl, .maskAlternate])
    var t = 0.0; while !overlayUp() && t < 2 { wait(0.02); t += 0.02 }
    check(overlayUp(), "overlay opened in \(Int(t * 1000)) ms")
    wait(0.6)
    if i == 0 { shot("1-outlines") }
    click(global(p))
    t = 0; while pb.string(forType: .string) == nil && t < 3 { wait(0.02); t += 0.02 }
    check(pb.string(forType: .string) == text, "clicked '\(text)' -> '\(pb.string(forType: .string) ?? "nothing")' in \(Int(t * 1000)) ms")
    wait(0.35)
    if i == 0 { shot("2-copied") }
    check(!overlayUp(), "overlay closed"); check(front() == me, "focus returned to \(front())")
}
/// Opens the overlay, does something, and checks what ends up on the clipboard.
func expect(_ text: String, _ what: String, _ act: () -> Void) {
    pb.clearContents()
    key(8, [.maskControl, .maskAlternate]); wait(0.7)
    act()
    var t = 0.0; while pb.string(forType: .string) == nil && t < 6 { wait(0.02); t += 0.02 }
    check(pb.string(forType: .string) == text, "\(what) -> '\(pb.string(forType: .string) ?? "nothing")' in \(Int(t * 1000)) ms")
    wait(0.35)
    check(!overlayUp(), "overlay closed")
}
let empty = CGPoint(x: W - 20, y: 20)
expect("LOOK-CLOSER-1", "clicked a blurry code") { click(global(blurrySpot)) }
expect(spots[2].0, "drew a box") {
    let (p, half) = (spots[2].1, codes[2].1.size.width / 2 + 12)
    drag(global(CGPoint(x: p.x - half, y: p.y + half)), global(CGPoint(x: p.x + half, y: p.y - half)))
}
expect(spots[0].0, "clicked elsewhere while still looking") { click(global(empty)); wait(0.3); click(global(spots[0].1)) }
// A miss keeps the overlay; Esc closes it and leaves the clipboard alone.
pb.clearContents(); pb.setString("untouched", forType: .string)
key(8, [.maskControl, .maskAlternate]); wait(0.7)
click(global(empty)); wait(0.8); shot("3-miss")
check(overlayUp(), "a miss keeps the overlay open")
key(53, []); wait(0.5)
check(!overlayUp(), "Esc closes the overlay"); check(pb.string(forType: .string) == "untouched", "clipboard untouched after Esc")
check(front() == me, "focus returned to \(front()) after Esc")
// Pressing the shortcut twice opens and closes.
key(8, [.maskControl, .maskAlternate]); wait(0.6); key(8, [.maskControl, .maskAlternate]); wait(0.5)
check(!overlayUp(), "second press closes the overlay")
pb.clearContents(); if let before { pb.setString(before, forType: .string) }
print(failures == 0 ? "ALL PASSED" : "\(failures) FAILED")
exit(failures == 0 ? 0 : 1)
