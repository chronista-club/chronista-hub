#!/usr/bin/env swift
// make-appicons.swift — Deterministically generates iOS 1024x1024 AppIcon.appiconset
// (tracked in Git; skipped if already present unless --force is passed) and
// visionOS 3-layer 1024x1024 AppIcon.solidimagestack (generated on build).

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

func renderPNG(size: Int, kind: IconLayerKind, to url: URL) throws {
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    let alphaInfo: CGImageAlphaInfo = (kind == .compositeIOS || kind == .visionBack)
        ? .noneSkipLast
        : .premultipliedLast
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
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)

    // 1. Opaque OldSchool Dark warm slate background + subtle node grid
    if kind == .compositeIOS || kind == .visionBack {
        let bgColors = [
            CGColor(red: 0.071, green: 0.047, blue: 0.016, alpha: 1.0),
            CGColor(red: 0.118, green: 0.090, blue: 0.047, alpha: 1.0)
        ] as CFArray
        if let grad = CGGradient(colorsSpace: colorSpace, colors: bgColors, locations: [0.0, 1.0]) {
            ctx.drawLinearGradient(
                grad,
                start: CGPoint(x: s * 0.5, y: s),
                end: CGPoint(x: s * 0.5, y: 0),
                options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
            )
        }
        ctx.setStrokeColor(CGColor(red: 0.400, green: 0.675, blue: 0.412, alpha: 0.16))
        ctx.setLineWidth(max(s * 0.004, 1.0))
        for i in 1..<6 {
            let pos = s * CGFloat(i) / 6.0
            ctx.move(to: CGPoint(x: s * 0.12, y: pos))
            ctx.addLine(to: CGPoint(x: s * 0.88, y: pos))
            ctx.move(to: CGPoint(x: pos, y: s * 0.12))
            ctx.addLine(to: CGPoint(x: pos, y: s * 0.88))
        }
        ctx.strokePath()
    }

    // 2. Hub federation orbit ring & spoke links
    if kind == .compositeIOS || kind == .visionMiddle {
        ctx.saveGState()
        let ringRect = CGRect(x: s * 0.20, y: s * 0.20, width: s * 0.60, height: s * 0.60)
        ctx.setStrokeColor(CGColor(red: 0.400, green: 0.675, blue: 0.412, alpha: 0.82))
        ctx.setLineWidth(max(s * 0.028, 2.0))
        ctx.strokeEllipse(in: ringRect)

        let center = CGPoint(x: s * 0.50, y: s * 0.50)
        let satellites = [
            CGPoint(x: s * 0.50, y: s * 0.80),
            CGPoint(x: s * 0.24, y: s * 0.35),
            CGPoint(x: s * 0.76, y: s * 0.35)
        ]
        ctx.setLineWidth(max(s * 0.018, 1.5))
        for pt in satellites {
            ctx.move(to: center)
            ctx.addLine(to: pt)
        }
        ctx.strokePath()
        ctx.restoreGState()
    }

    // 3. Central Hub node + three satellite presence nodes
    if kind == .compositeIOS || kind == .visionFront {
        ctx.saveGState()
        let satellites = [
            CGPoint(x: s * 0.50, y: s * 0.80),
            CGPoint(x: s * 0.24, y: s * 0.35),
            CGPoint(x: s * 0.76, y: s * 0.35)
        ]
        ctx.setFillColor(CGColor(red: 0.976, green: 0.561, blue: 0.227, alpha: 1.0))
        let satR = s * 0.062
        for pt in satellites {
            ctx.fillEllipse(in: CGRect(x: pt.x - satR, y: pt.y - satR, width: satR * 2, height: satR * 2))
        }

        let hubR = s * 0.135
        let hubRect = CGRect(x: s * 0.50 - hubR, y: s * 0.50 - hubR, width: hubR * 2, height: hubR * 2)
        ctx.setFillColor(CGColor(red: 0.529, green: 0.863, blue: 0.541, alpha: 1.0))
        ctx.fillEllipse(in: hubRect)

        let coreR = s * 0.055
        let coreRect = CGRect(x: s * 0.50 - coreR, y: s * 0.50 - coreR, width: coreR * 2, height: coreR * 2)
        ctx.setFillColor(CGColor(red: 0.071, green: 0.047, blue: 0.016, alpha: 1.0))
        ctx.fillEllipse(in: coreRect)
        ctx.restoreGState()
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
