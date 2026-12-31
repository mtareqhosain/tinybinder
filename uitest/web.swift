import AppKit
import WebKit
// usage: web <dir> <fragment> <png or ->
let a = CommandLine.arguments
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 1280, height: 760))
let window = NSWindow(contentRect: view.frame, styleMask: [.borderless], backing: .buffered, defer: false)
window.contentView = view
let dir = URL(fileURLWithPath: a[1])
var url = dir.appendingPathComponent("index.html")
if !a[2].isEmpty { url = URL(string: url.absoluteString + "#" + a[2])! }
view.loadFileURL(url, allowingReadAccessTo: dir)
let started = Date()
// Poll: hidden web views may run timers slowly, so a fixed delay is not enough.
func poll() {
  view.evaluateJavaScript("document.getElementById('results')?.textContent ?? ''") { r, _ in
    let text = r as? String ?? ""
    let shot = a[3] != "-"
    let done = shot ? Date().timeIntervalSince(started) > 35 : text.contains("finished")
    if !done && Date().timeIntervalSince(started) < 150 {
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { poll() }
      return
    }
    print(text.isEmpty ? "no results element" : text)
    if !shot { exit(0) }
    view.takeSnapshot(with: nil) { img, _ in
      if let t = img?.tiffRepresentation, let rep = NSBitmapImageRep(data: t), let png = rep.representation(using: .png, properties: [:]) {
        try! png.write(to: URL(fileURLWithPath: a[3]))
      }
      exit(0)
    }
  }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 1) { poll() }
app.run()
