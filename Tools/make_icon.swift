#!/usr/bin/env swift
// 生成 VouchLens 应用图标（1024 主图 + iconset）。运行： swift Tools/make_icon.swift
import AppKit
import CoreGraphics

let size = 1024
let cs = CGColorSpaceCreateDeviceRGB()
guard let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                         space: cs, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { exit(1) }

let rect = CGRect(x: 0, y: 0, width: size, height: size)

// 圆角底板
let inset: CGFloat = 100
let board = rect.insetBy(dx: inset, dy: inset)
let path = CGPath(roundedRect: board, cornerWidth: 180, cornerHeight: 180, transform: nil)
ctx.saveGState()
ctx.addPath(path)
ctx.clip()
let colors = [CGColor(red: 0.10, green: 0.42, blue: 0.95, alpha: 1),
              CGColor(red: 0.03, green: 0.20, blue: 0.55, alpha: 1)] as CFArray
if let grad = CGGradient(colorsSpace: cs, colors: colors, locations: [0, 1]) {
    ctx.drawLinearGradient(grad, start: CGPoint(x: 0, y: CGFloat(size)), end: CGPoint(x: CGFloat(size), y: 0), options: [])
}
ctx.restoreGState()

// 白色放大镜
ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.96))
let lensCenter = CGPoint(x: 450, y: 560)
let lensR: CGFloat = 190
ctx.fillEllipse(in: CGRect(x: lensCenter.x - lensR, y: lensCenter.y - lensR, width: lensR * 2, height: lensR * 2))
// 镜片内圈（蓝）
ctx.setFillColor(CGColor(red: 0.07, green: 0.32, blue: 0.78, alpha: 1))
let innerR: CGFloat = 128
ctx.fillEllipse(in: CGRect(x: lensCenter.x - innerR, y: lensCenter.y - innerR, width: innerR * 2, height: innerR * 2))
// 放大镜手柄
ctx.setStrokeColor(CGColor(red: 1, green: 1, blue: 1, alpha: 0.96))
ctx.setLineWidth(74)
ctx.setLineCap(.round)
ctx.move(to: CGPoint(x: 592, y: 418))
ctx.addLine(to: CGPoint(x: 735, y: 275))
ctx.strokePath()

// 镜片里的对勾
ctx.setStrokeColor(CGColor(red: 0.36, green: 0.90, blue: 0.55, alpha: 1))
ctx.setLineWidth(46)
ctx.setLineCap(.round)
ctx.setLineJoin(.round)
ctx.move(to: CGPoint(x: 385, y: 560))
ctx.addLine(to: CGPoint(x: 432, y: 512))
ctx.addLine(to: CGPoint(x: 520, y: 612))
ctx.strokePath()

guard let cg = ctx.makeImage() else { exit(1) }
let rep = NSBitmapImageRep(cgImage: cg)
guard let png = rep.representation(using: .png, properties: [:]) else { exit(1) }

let outDir = URL(fileURLWithPath: "Tools/AppIcon.iconset")
try? FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
let specs: [(Int, String)] = [(16, "icon_16x16"), (32, "icon_16x16@2x"), (32, "icon_32x32"), (64, "icon_32x32@2x"),
                              (128, "icon_128x128"), (256, "icon_128x128@2x"), (256, "icon_256x256"), (512, "icon_256x256@2x"),
                              (512, "icon_512x512"), (1024, "icon_512x512@2x")]
for (px, name) in specs {
    let rep2 = NSBitmapImageRep(cgImage: cg)
    let sz = NSSize(width: px, height: px)
    rep2.size = sz
    // 缩放到目标尺寸
    let img = NSImage(size: sz)
    img.lockFocus()
    NSGraphicsContext.current?.imageInterpolation = .high
    NSImage(cgImage: cg, size: NSSize(width: size, height: size)).draw(in: NSRect(origin: .zero, size: sz))
    img.unlockFocus()
    guard let tiff = img.tiffRepresentation, let b = NSBitmapImageRep(data: tiff),
          let d = b.representation(using: .png, properties: [:]) else { continue }
    try? d.write(to: outDir.appendingPathComponent(name + ".png"))
}
try png.write(to: URL(fileURLWithPath: "Tools/icon_1024.png"))
print("icon written")