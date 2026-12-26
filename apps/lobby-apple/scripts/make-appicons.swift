#!/usr/bin/env swift
// make-appicons.swift — Chronista Hub ブランドアイコン（案 B: Front Door）の Apple 側生成。
//
// - iOS 1024x1024 AppIcon.appiconset: 正本は `python3 scripts/brand_assets.py` が
//   assets/brand/source.svg から生成してコミットした、角丸なし・完全不透明（RGB）の PNG。
//   既に存在すれば触らない。`--force` のときだけ同じ Front Door 図案を CoreGraphics で描き直す
//   （resvg が無い環境向けの非常口。描き直すと `brand_assets.py --check` は DRIFT を報告する）。
// - visionOS 3 層 AppIcon.solidimagestack（gitignore、ビルドのたびに生成）:
//   Back = ウォームダーク背景 + アンバー放射光（不透明） / Middle = 外側ティール + 内側セージのアーチ /
//   Front = アンバーの光の道 + オフホワイトの輪郭・ベースライン + ゴールドの灯り。
//   図形の座標は source.svg の `hub-mark`（256 viewBox を 1024 キャンバスの (96,96) に 832 で配置）と同じ。

import AppKit
import CoreGraphics
import Foundation

let fm = FileManager.default
let scriptDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
let appDir = scriptDir.deletingLastPathComponent().appendingPathComponent("ChronistaHub")

enum IconLayerKind {
    case compositeIOS
    case visionBack
    case visionMiddle
    case visionFront
}

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1.0) -> CGColor {
    CGColor(
        red: CGFloat((hex >> 16) & 0xFF) / 255.0,
        green: CGFloat((hex >> 8) & 0xFF) / 255.0,
        blue: CGFloat(hex & 0xFF) / 255.0,
        alpha: alpha
    )
}

/// source.svg の `hub-mark` 座標系（256 viewBox、y 下向き）を CoreGraphics（y 上向き）へ写す。
struct MarkSpace {
    let s: CGFloat
    var k: CGFloat { s * 3.25 / 1024.0 }
    func p(_ u: CGFloat, _ v: CGFloat) -> CGPoint {
        CGPoint(x: (96.0 + 3.25 * u) / 1024.0 * s, y: s - (96.0 + 3.25 * v) / 1024.0 * s)
    }
    /// `M x0 base V top A r r 0 0 1 x1 top V base Z` の形（上が半円のアーチ）。
    func arch(left: CGFloat, right: CGFloat, top: CGFloat, base: CGFloat, closed: Bool) -> CGPath {
        let path = CGMutablePath()
        let r = (right - left) / 2.0
        path.move(to: p(left, base))
        path.addLine(to: p(left, top))
        path.addArc(center: p(left + r, top), radius: r * k, startAngle: .pi, endAngle: 0, clockwise: true)
        path.addLine(to: p(right, base))
        if closed { path.closeSubpath() }
        return path
    }
}

func drawBackground(_ ctx: CGContext, s: CGFloat, space: CGColorSpace) {
    let bg = [rgb(0x262015), rgb(0x100B05)] as CFArray
    if let grad = CGGradient(colorsSpace: space, colors: bg, locations: [0.0, 1.0]) {
        ctx.drawLinearGradient(grad, start: CGPoint(x: 0, y: s), end: CGPoint(x: s, y: 0),
                               options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    }
    let halo = [rgb(0xF98F3A, 0.42), rgb(0xF98F3A, 0.16), rgb(0xF98F3A, 0.0)] as CFArray
    if let grad = CGGradient(colorsSpace: space, colors: halo, locations: [0.0, 0.55, 1.0]) {
        let c = CGPoint(x: s * 0.5, y: s * (1.0 - 0.34))
        ctx.drawRadialGradient(grad, startCenter: c, startRadius: 0, endCenter: c, endRadius: s * 0.72, options: [])
    }
}

func withDepthShadow(_ ctx: CGContext, s: CGFloat, _ draw: () -> Void) {
    // feDropShadow dx=0 dy=12 stdDeviation=14 flood-opacity=0.34（1024 キャンバス基準）。
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12.0 * s / 1024.0), blur: 28.0 * s / 1024.0,
                  color: rgb(0x000000, 0.34))
    ctx.beginTransparencyLayer(auxiliaryInfo: nil)
    draw()
    ctx.endTransparencyLayer()
    ctx.restoreGState()
}

func drawArches(_ ctx: CGContext, m: MarkSpace) {
    ctx.setFillColor(rgb(0x509A8F))
    ctx.addPath(m.arch(left: 56, right: 200, top: 112, base: 212, closed: true))
    ctx.fillPath()
    ctx.setFillColor(rgb(0x66AC69))
    ctx.addPath(m.arch(left: 84, right: 172, top: 124, base: 212, closed: true))
    ctx.fillPath()
}

func drawPathOutlineAndBeacon(_ ctx: CGContext, m: MarkSpace) {
    // 光の道: M104 212 L116 144 A12 12 0 0 1 140 144 L152 212 Z
    let glow = CGMutablePath()
    glow.move(to: m.p(104, 212))
    glow.addLine(to: m.p(116, 144))
    glow.addArc(center: m.p(128, 144), radius: 12 * m.k, startAngle: .pi, endAngle: 0, clockwise: true)
    glow.addLine(to: m.p(152, 212))
    glow.closeSubpath()
    ctx.setFillColor(rgb(0xF98F3A))
    ctx.addPath(glow)
    ctx.fillPath()

    let outline = CGMutablePath()
    outline.move(to: m.p(40, 212))
    outline.addLine(to: m.p(216, 212))
    outline.addPath(m.arch(left: 56, right: 200, top: 112, base: 212, closed: false))
    ctx.setStrokeColor(rgb(0xFFFBF5))
    ctx.setLineWidth(14 * m.k)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.addPath(outline)
    ctx.strokePath()

    let c = m.p(128, 84)
    let r = 20 * m.k
    let beacon = CGRect(x: c.x - r, y: c.y - r, width: r * 2, height: r * 2)
    ctx.setFillColor(rgb(0xE2C675))
    ctx.fillEllipse(in: beacon)
    ctx.setLineWidth(10 * m.k)
    ctx.strokeEllipse(in: beacon)
}

func renderPNG(size: Int, kind: IconLayerKind, to url: URL) throws {
    let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
    // iOS 合成版と visionOS Back は不透明（alpha を持たない）。Middle / Front は透過レイヤー。
    let opaque = kind == .compositeIOS || kind == .visionBack
    let alphaInfo: CGImageAlphaInfo = opaque ? .noneSkipLast : .premultipliedLast
    guard let ctx = CGContext(
        data: nil,
        width: size,
        height: size,
        bitsPerComponent: 8,
        bytesPerRow: size * 4,
        space: colorSpace,
        bitmapInfo: alphaInfo.rawValue
    ) else {
        throw NSError(domain: "make-appicons", code: 1)
    }

    let s = CGFloat(size)
    let m = MarkSpace(s: s)
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)

    switch kind {
    case .compositeIOS:
        drawBackground(ctx, s: s, space: colorSpace)
        withDepthShadow(ctx, s: s) {
            drawArches(ctx, m: m)
            drawPathOutlineAndBeacon(ctx, m: m)
        }
    case .visionBack:
        drawBackground(ctx, s: s, space: colorSpace)
    case .visionMiddle:
        withDepthShadow(ctx, s: s) { drawArches(ctx, m: m) }
    case .visionFront:
        withDepthShadow(ctx, s: s) { drawPathOutlineAndBeacon(ctx, m: m) }
    }

    guard let cgImg = ctx.makeImage() else {
        throw NSError(domain: "make-appicons", code: 2)
    }
    let rep = NSBitmapImageRep(cgImage: cgImg)
    guard let png = rep.representation(using: .png, properties: [:]) else {
        throw NSError(domain: "make-appicons", code: 3)
    }
    try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try png.write(to: url)
}

func writeJSON(_ text: String, to url: URL) throws {
    try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    try text.write(to: url, atomically: true, encoding: .utf8)
}

let accentJSON = """
{
  "colors": [
    {
      "color": {
        "color-space": "srgb",
        "components": {
          "alpha": "1.000",
          "blue": "0.412",
          "green": "0.675",
          "red": "0.400"
        }
      },
      "idiom": "universal"
    }
  ],
  "info": { "author": "xcode", "version": 1 }
}
"""

let forceRegen = CommandLine.arguments.contains("--force")

// 1. iOS Universal Assets.xcassets (tracked in Git; regenerate only if missing or --force)
let iosAssets = appDir.appendingPathComponent("Assets.xcassets")
let iosIconPNG = iosAssets.appendingPathComponent("AppIcon.appiconset/icon_1024x1024.png")
if forceRegen || !fm.fileExists(atPath: iosIconPNG.path) {
    try writeJSON("""
    { "info": { "author": "xcode", "version": 1 } }
    """, to: iosAssets.appendingPathComponent("Contents.json"))
    try writeJSON(accentJSON, to: iosAssets.appendingPathComponent("AccentColor.colorset/Contents.json"))

    let iosIconSet = iosAssets.appendingPathComponent("AppIcon.appiconset")
    try renderPNG(size: 1024, kind: .compositeIOS, to: iosIconPNG)
    try writeJSON("""
    {
      "images": [
        {
          "filename": "icon_1024x1024.png",
          "idiom": "universal",
          "platform": "ios",
          "size": "1024x1024"
        }
      ],
      "info": { "author": "xcode", "version": 1 }
    }
    """, to: iosIconSet.appendingPathComponent("Contents.json"))
}

// 2. visionOS AssetsVision.xcassets (3-layer 1024x1024 solidimagestack)
let visionAssets = appDir.appendingPathComponent("AssetsVision.xcassets")
try writeJSON("""
{ "info": { "author": "xcode", "version": 1 } }
""", to: visionAssets.appendingPathComponent("Contents.json"))
try writeJSON(accentJSON, to: visionAssets.appendingPathComponent("AccentColor.colorset/Contents.json"))

let stackDir = visionAssets.appendingPathComponent("AppIcon.solidimagestack")
try writeJSON("""
{
  "info": { "author": "xcode", "version": 1 },
  "layers": [
    { "filename": "Front.solidimagestacklayer" },
    { "filename": "Middle.solidimagestacklayer" },
    { "filename": "Back.solidimagestacklayer" }
  ]
}
""", to: stackDir.appendingPathComponent("Contents.json"))

for (layerName, kind) in [("Back", IconLayerKind.visionBack), ("Middle", IconLayerKind.visionMiddle), ("Front", IconLayerKind.visionFront)] {
    let layerDir = stackDir.appendingPathComponent("\(layerName).solidimagestacklayer")
    try writeJSON("""
    { "info": { "author": "xcode", "version": 1 } }
    """, to: layerDir.appendingPathComponent("Contents.json"))
    let imgSet = layerDir.appendingPathComponent("Content.imageset")
    let fileName = "\(layerName.lowercased()).png"
    try renderPNG(size: 1024, kind: kind, to: imgSet.appendingPathComponent(fileName))
    try writeJSON("""
    {
      "images": [
        { "filename": "\(fileName)", "idiom": "vision", "scale": "2x" }
      ],
      "info": { "author": "xcode", "version": 1 }
    }
    """, to: imgSet.appendingPathComponent("Contents.json"))
}

print("Generated iOS AppIcon.appiconset & visionOS AppIcon.solidimagestack")
