#!/usr/bin/env swift
// make-appicons.swift — Chronista Hub ブランドアイコン（案 M3: Metaball Tetrahedron）の Apple 側生成。
//
// - iOS 1024x1024 AppIcon.appiconset: 正本は `python3 scripts/brand_assets.py` が
//   assets/brand/source.svg から生成してコミットした、角丸なし・完全不透明（RGB）の PNG。
//   既に存在すれば触らない。`--force` のときだけ同じ M3 図案を CoreGraphics で描き直す
//   （resvg が無い環境向けの非常口。描き直すと `brand_assets.py --check` は DRIFT を報告する）。
// - visionOS 3 層 AppIcon.solidimagestack（gitignore、ビルドのたびに生成）:
//   Back = ウォームダーク背景 + ゴールド/セージ放射光 + 奥側の正四面体補助稜線（不透明） /
//   Middle = オフホワイト（#fffbf5）の C2 Smooth-Min メタボール一体フレーム /
//   Front = 中心のゴールド Hub コア + 正四面体 4 頂点ノード（アンバー・スカイ・ティール・セージ）。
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
    /// `M`/`C`/`Z` のみで構成される SVG path 文字列を CoreGraphics の CGPath へ変換する。
    func svgPath(_ d: String) -> CGPath {
        let path = CGMutablePath()
        var i = d.startIndex
        func skipSep() {
            while i < d.endIndex && (d[i] == " " || d[i] == "," || d[i] == "\n") {
                i = d.index(after: i)
            }
        }
        func readNum() -> CGFloat {
            skipSep()
            let start = i
            if i < d.endIndex && (d[i] == "-" || d[i] == "+") { i = d.index(after: i) }
            while i < d.endIndex && ((d[i] >= "0" && d[i] <= "9") || d[i] == ".") {
                i = d.index(after: i)
            }
            return CGFloat(Double(d[start..<i]) ?? 0.0)
        }
        while true {
            skipSep()
            guard i < d.endIndex else { break }
            let cmd = d[i]
            i = d.index(after: i)
            switch cmd {
            case "M":
                let x = readNum(), y = readNum()
                path.move(to: p(x, y))
            case "C":
                let x1 = readNum(), y1 = readNum()
                let x2 = readNum(), y2 = readNum()
                let x = readNum(), y = readNum()
                path.addCurve(to: p(x, y), control1: p(x1, y1), control2: p(x2, y2))
            case "Z", "z":
                path.closeSubpath()
            default:
                break
            }
        }
        return path
    }
}

let metaballPathData =
    "M106.2 9.1C103.5 9.6 99.9 10.6 97.2 12.0C94.5 13.3 92.0 15.1 89.9 17.4C87.8 19.6 85.8 22.5 84.5 25.5C83.2 28.5 82.3 32.0 82.2 35.5C82.1 39.0 82.9 43.2 83.9 46.4C84.9 49.6 87.1 51.5 88.3 54.6C89.5 57.6 91.0 61.4 90.8 64.5C90.7 67.6 88.5 70.3 87.2 73.2C85.9 76.1 84.5 78.9 83.1 81.8C81.7 84.6 80.4 87.4 79.0 90.2C77.7 93.1 76.2 96.2 74.8 99.0C73.5 101.8 72.3 104.4 70.9 107.3C69.5 110.1 68.2 113.6 66.6 116.2C64.9 118.8 63.7 121.6 60.9 123.0C58.2 124.5 53.4 124.1 50.0 125.0C46.7 125.8 43.7 126.6 41.0 128.1C38.2 129.6 35.7 131.7 33.7 133.9C31.7 136.2 30.0 138.5 28.8 141.6C27.7 144.7 26.6 148.9 26.6 152.5C26.6 156.1 27.7 160.3 28.9 163.4C30.0 166.4 31.7 168.7 33.7 171.0C35.7 173.2 38.2 175.3 41.0 176.8C43.7 178.2 46.6 179.5 50.0 179.9C53.5 180.3 58.4 180.0 61.8 179.2C65.3 178.5 67.7 176.4 70.8 175.1C73.8 173.9 76.9 171.9 79.9 172.0C83.0 172.1 86.1 174.3 89.0 175.6C91.9 176.9 94.4 178.4 97.2 179.8C99.9 181.2 103.1 182.5 105.7 184.2C108.2 185.9 111.2 187.2 112.6 190.1C114.0 192.9 113.4 197.9 114.1 201.4C114.8 205.0 115.6 208.5 116.9 211.4C118.1 214.3 119.7 216.5 121.7 218.7C123.7 220.8 126.2 222.9 128.9 224.4C131.6 225.9 134.5 227.3 138.0 227.8C141.5 228.4 146.4 228.4 149.9 227.7C153.4 227.1 156.4 225.7 159.1 224.1C161.8 222.5 164.1 220.6 166.1 218.3C168.1 216.0 169.8 213.5 171.1 210.5C172.3 207.5 173.3 204.0 173.5 200.5C173.7 197.1 173.0 193.0 172.2 189.7C171.3 186.3 168.8 183.8 168.4 180.6C167.9 177.4 168.3 173.5 169.3 170.6C170.3 167.7 172.5 165.8 174.2 163.3C176.0 160.8 177.5 157.8 179.7 155.7C181.8 153.6 183.8 151.6 187.1 150.7C190.4 149.8 196.0 150.9 199.6 150.3C203.3 149.7 206.4 148.5 209.1 147.0C211.8 145.5 214.0 143.6 215.9 141.3C217.9 139.0 219.5 136.7 220.5 133.4C221.6 130.2 222.3 125.3 222.0 121.7C221.8 118.0 220.4 114.5 218.9 111.7C217.5 108.8 215.4 106.5 213.2 104.5C211.0 102.6 208.7 101.0 205.6 99.9C202.6 98.8 198.7 98.1 195.1 98.0C191.5 98.0 187.5 99.9 184.2 99.6C180.9 99.4 177.7 97.9 175.1 96.3C172.5 94.6 170.9 92.0 168.7 89.9C166.6 87.8 164.6 85.7 162.5 83.5C160.3 81.4 158.2 79.2 156.1 77.0C154.0 74.9 151.9 72.7 149.8 70.6C147.6 68.4 145.5 66.3 143.4 64.1C141.3 61.9 138.5 60.2 137.3 57.3C136.1 54.4 136.1 50.4 136.2 46.7C136.2 43.1 137.9 39.1 137.7 35.5C137.6 31.9 136.5 28.2 135.3 25.2C134.0 22.2 132.1 19.6 130.0 17.4C127.9 15.2 125.4 13.3 122.7 11.9C119.9 10.6 116.2 9.6 113.5 9.1C110.8 8.6 109.0 8.6 106.2 9.1Z " +
    "M124.4 63.3C123.6 63.7 122.3 64.5 121.7 65.4C121.1 66.4 120.9 67.7 120.8 69.1C120.8 70.4 121.1 72.2 121.2 73.6C121.4 75.0 121.6 76.0 121.8 77.2C122.1 78.5 122.3 79.8 122.6 81.1C122.8 82.3 123.0 83.3 123.5 84.5C123.9 85.6 124.5 87.0 125.3 87.9C126.0 88.8 127.1 89.4 128.0 89.9C128.9 90.4 129.7 90.6 130.7 90.9C131.8 91.2 133.1 91.6 134.3 91.9C135.6 92.2 136.8 92.6 138.0 93.0C139.2 93.4 140.5 94.0 141.6 94.4C142.7 94.9 143.4 95.3 144.3 95.8C145.2 96.4 146.1 96.9 147.0 97.6C147.9 98.2 148.9 98.9 149.8 99.6C150.6 100.3 151.3 101.0 152.1 101.7C152.8 102.5 153.6 103.3 154.3 104.1C155.0 104.9 155.5 105.6 156.1 106.5C156.7 107.3 157.3 108.3 157.9 109.3C158.5 110.3 159.2 111.6 159.7 112.6C160.3 113.6 160.7 114.5 161.3 115.3C161.9 116.2 162.4 117.2 163.4 117.7C164.3 118.2 165.9 118.6 167.0 118.4C168.0 118.1 169.0 117.0 169.6 116.2C170.3 115.4 170.6 114.7 170.9 113.5C171.2 112.3 171.6 110.3 171.4 109.0C171.2 107.6 170.5 106.4 169.9 105.3C169.3 104.3 168.5 103.5 167.9 102.7C167.3 102.0 166.8 101.5 166.1 100.7C165.4 100.0 164.3 98.9 163.5 98.1C162.8 97.3 162.3 96.8 161.5 96.0C160.8 95.3 159.9 94.3 159.1 93.5C158.3 92.8 157.8 92.2 157.0 91.4C156.3 90.7 155.4 89.8 154.7 89.0C153.9 88.2 153.2 87.5 152.5 86.8C151.7 86.0 151.0 85.3 150.2 84.5C149.5 83.7 148.7 82.9 147.9 82.1C147.2 81.4 146.6 80.7 145.8 79.9C145.0 79.2 144.2 78.3 143.4 77.5C142.7 76.8 142.1 76.2 141.3 75.4C140.6 74.6 139.6 73.6 138.9 72.9C138.1 72.1 137.7 71.6 136.9 70.9C136.1 70.1 135.1 69.1 134.3 68.3C133.6 67.5 133.0 67.0 132.2 66.3C131.5 65.7 130.8 65.0 129.8 64.5C128.8 63.9 127.1 63.3 126.2 63.1C125.3 62.9 125.1 62.9 124.4 63.3Z " +
    "M105.3 66.3C104.8 66.5 103.2 66.7 102.3 67.3C101.4 67.8 100.6 68.7 99.9 69.6C99.2 70.5 98.6 71.5 98.1 72.5C97.5 73.5 97.0 74.5 96.6 75.4C96.1 76.4 95.8 77.1 95.3 78.1C94.8 79.2 94.1 80.7 93.5 81.7C93.0 82.8 92.7 83.5 92.2 84.5C91.8 85.4 91.3 86.3 90.8 87.4C90.3 88.5 89.7 89.8 89.2 90.8C88.7 91.9 88.4 92.5 87.9 93.5C87.4 94.6 86.8 95.8 86.3 96.9C85.8 97.9 85.3 98.9 84.8 99.9C84.4 100.9 84.0 101.6 83.5 102.6C83.0 103.7 82.3 105.2 81.8 106.2C81.3 107.3 81.0 108.0 80.5 109.0C80.0 109.9 79.5 110.9 79.0 112.0C78.5 113.0 77.9 114.3 77.5 115.3C77.0 116.3 76.6 117.0 76.2 118.0C75.7 119.1 75.0 120.6 74.5 121.7C74.1 122.7 73.8 123.2 73.6 124.4C73.4 125.6 73.2 127.7 73.4 128.9C73.5 130.1 73.9 130.7 74.5 131.6C75.1 132.5 75.9 133.6 76.8 134.3C77.6 135.1 78.4 135.8 79.5 136.2C80.6 136.5 82.4 136.5 83.6 136.2C84.7 136.0 85.5 135.5 86.3 134.7C87.0 134.0 87.7 132.8 88.1 131.7C88.5 130.6 88.6 129.2 88.8 128.0C88.9 126.8 89.0 125.7 89.2 124.4C89.3 123.0 89.6 121.1 89.9 119.8C90.2 118.5 90.5 117.6 90.8 116.5C91.2 115.5 91.5 114.5 92.0 113.5C92.4 112.4 93.0 111.3 93.5 110.2C94.1 109.2 94.8 108.2 95.4 107.3C96.0 106.4 96.6 105.6 97.2 104.8C97.8 104.0 98.3 103.4 99.1 102.6C99.8 101.8 100.9 100.8 101.7 100.1C102.6 99.3 103.4 98.7 104.2 98.1C105.1 97.4 105.9 96.9 106.8 96.3C107.6 95.7 108.5 95.1 109.3 94.5C110.1 93.8 111.0 93.2 111.7 92.3C112.3 91.3 113.0 90.2 113.3 89.0C113.6 87.9 113.5 86.6 113.5 85.4C113.5 84.2 113.2 83.0 113.1 81.8C112.9 80.6 112.7 79.4 112.5 78.1C112.2 76.8 112.0 75.3 111.7 74.1C111.4 72.8 111.2 71.9 110.8 70.9C110.3 69.8 109.9 68.6 109.0 67.9C108.1 67.1 106.0 66.6 105.4 66.3C104.8 66.1 105.8 66.2 105.3 66.3Z " +
    "M166.1 133.3C165.0 133.4 164.1 134.5 163.4 135.3C162.7 136.0 162.4 137.0 161.9 138.0C161.5 138.9 161.1 140.0 160.6 141.1C160.2 142.2 159.7 143.3 159.2 144.3C158.7 145.3 158.3 146.1 157.7 147.0C157.2 147.9 156.6 148.9 155.9 149.8C155.3 150.7 154.5 151.7 153.7 152.5C153.0 153.3 152.4 154.0 151.6 154.7C150.8 155.5 149.8 156.3 149.0 157.0C148.2 157.7 147.6 158.1 146.8 158.8C146.0 159.5 144.9 160.4 144.3 161.3C143.7 162.2 143.1 163.3 143.2 164.3C143.2 165.2 143.8 166.3 144.6 167.0C145.4 167.7 146.8 168.2 147.9 168.6C149.1 168.9 150.2 169.1 151.6 169.2C152.9 169.3 154.9 169.2 156.1 169.0C157.3 168.7 158.0 168.1 158.8 167.5C159.7 166.9 160.4 166.0 161.2 165.2C161.9 164.3 162.7 163.3 163.3 162.5C164.0 161.6 164.6 160.7 165.2 159.9C165.8 159.0 166.4 158.2 167.0 157.3C167.6 156.4 168.2 155.6 168.8 154.7C169.4 153.8 170.0 153.0 170.6 152.1C171.2 151.1 171.9 150.1 172.4 149.2C173.0 148.2 173.5 147.2 173.8 146.1C174.1 145.1 174.3 143.9 174.2 142.8C174.2 141.7 173.8 140.5 173.3 139.4C172.9 138.3 172.2 137.0 171.6 136.2C171.0 135.3 170.6 134.6 169.7 134.1C168.8 133.6 167.1 133.1 166.1 133.3Z " +
    "M89.0 147.0C88.0 147.1 87.2 147.4 86.3 148.0C85.4 148.6 84.4 149.6 83.8 150.7C83.3 151.7 83.1 152.9 83.0 154.3C82.9 155.7 83.0 157.6 83.3 158.8C83.6 160.0 84.2 160.7 84.8 161.5C85.4 162.4 86.3 163.1 87.2 163.7C88.1 164.3 89.0 164.9 89.9 165.4C90.9 166.0 91.8 166.4 92.8 167.0C93.9 167.5 95.2 168.2 96.3 168.8C97.3 169.3 98.1 169.7 99.0 170.2C99.9 170.6 100.7 171.0 101.7 171.6C102.7 172.1 104.1 172.8 105.1 173.3C106.2 173.9 107.1 174.4 108.1 174.8C109.0 175.3 109.7 175.7 110.8 176.2C111.8 176.6 113.2 177.3 114.4 177.6C115.6 178.0 116.8 178.3 118.0 178.2C119.2 178.1 120.6 177.6 121.7 177.1C122.7 176.6 123.5 176.0 124.4 175.3C125.2 174.7 125.9 174.1 126.6 173.3C127.2 172.5 128.2 171.7 128.3 170.6C128.4 169.6 127.8 167.8 127.2 167.0C126.5 166.1 125.4 165.9 124.4 165.6C123.3 165.2 122.0 165.0 120.7 164.7C119.5 164.4 118.3 164.2 117.1 163.9C115.9 163.6 114.6 163.2 113.5 162.8C112.4 162.4 111.5 162.0 110.4 161.5C109.3 161.0 108.1 160.4 107.1 159.8C106.2 159.3 105.3 158.7 104.4 158.1C103.6 157.4 102.7 156.7 101.9 156.1C101.2 155.5 100.7 155.0 99.9 154.2C99.1 153.5 98.1 152.3 97.3 151.6C96.5 150.8 96.1 150.3 95.4 149.6C94.6 148.9 93.7 148.0 92.6 147.6C91.6 147.1 90.1 146.9 89.0 147.0Z"

func drawBackground(_ ctx: CGContext, s: CGFloat, space: CGColorSpace) {
    let bg = [rgb(0x292114), rgb(0x110C05)] as CFArray
    if let grad = CGGradient(colorsSpace: space, colors: bg, locations: [0.0, 1.0]) {
        ctx.drawLinearGradient(grad, start: CGPoint(x: 0, y: s), end: CGPoint(x: s, y: 0),
                               options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    }
    let halo = [rgb(0xEBC85B, 0.36), rgb(0x66AC69, 0.16), rgb(0x110C05, 0.0)] as CFArray
    if let grad = CGGradient(colorsSpace: space, colors: halo, locations: [0.0, 0.52, 1.0]) {
        let c = CGPoint(x: s * 0.48, y: s * (1.0 - 0.38))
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

func drawInnerStruts(_ ctx: CGContext, m: MarkSpace) {
    ctx.setLineWidth(5.5 * m.k)
    ctx.setLineCap(.round)
    ctx.setStrokeColor(rgb(0x8FD4B8, 0.30))
    ctx.move(to: m.p(54.4, 152.4))
    ctx.addLine(to: m.p(195.9, 124.3))
    ctx.strokePath()

    ctx.setStrokeColor(rgb(0x8FD4B8, 0.46))
    ctx.move(to: m.p(109.9, 36.7))
    ctx.addLine(to: m.p(143.8, 198.6))
    ctx.strokePath()
}

func drawMetaballFrame(_ ctx: CGContext, m: MarkSpace) {
    ctx.setFillColor(rgb(0xFFFBF5))
    ctx.addPath(m.svgPath(metaballPathData))
    ctx.fillPath(using: .evenOdd)
}

func drawCoreAndVertices(_ ctx: CGContext, m: MarkSpace, space: CGColorSpace) {
    // Central gold core: cx=126, cy=128, r=27.0, linearGradient (20%,15%) -> (80%,85%)
    let c = m.p(126.0, 128.0)
    let r = 27.0 * m.k
    let coreRect = CGRect(x: c.x - r, y: c.y - r, width: r * 2, height: r * 2)
    ctx.saveGState()
    ctx.addEllipse(in: coreRect)
    ctx.clip()
    let gold = [rgb(0xF5DA7B), rgb(0xDFA937)] as CFArray
    if let grad = CGGradient(colorsSpace: space, colors: gold, locations: [0.0, 1.0]) {
        let gStart = m.p(126.0 - 27.0 + 54.0 * 0.20, 128.0 - 27.0 + 54.0 * 0.15)
        let gEnd = m.p(126.0 - 27.0 + 54.0 * 0.80, 128.0 - 27.0 + 54.0 * 0.85)
        ctx.drawLinearGradient(grad, start: gStart, end: gEnd,
                               options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    }
    ctx.restoreGState()

    let vertices: [(CGFloat, CGFloat, CGFloat, UInt32)] = [
        (109.9, 36.7, 19.0, 0xF98F3A),
        (54.4, 152.4, 19.0, 0x54AAD1),
        (195.9, 124.3, 17.5, 0x509A8F),
        (143.8, 198.6, 21.0, 0x66AC69),
    ]
    for (u, v, rad, hex) in vertices {
        let vc = m.p(u, v)
        let vr = rad * m.k
        ctx.setFillColor(rgb(hex))
        ctx.fillEllipse(in: CGRect(x: vc.x - vr, y: vc.y - vr, width: vr * 2, height: vr * 2))
    }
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
            drawInnerStruts(ctx, m: m)
            drawMetaballFrame(ctx, m: m)
            drawCoreAndVertices(ctx, m: m, space: colorSpace)
        }
    case .visionBack:
        drawBackground(ctx, s: s, space: colorSpace)
        drawInnerStruts(ctx, m: m)
    case .visionMiddle:
        withDepthShadow(ctx, s: s) { drawMetaballFrame(ctx, m: m) }
    case .visionFront:
        withDepthShadow(ctx, s: s) { drawCoreAndVertices(ctx, m: m, space: colorSpace) }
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
