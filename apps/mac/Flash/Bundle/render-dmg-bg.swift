#!/usr/bin/env swift
import AppKit
import CoreGraphics
import Foundation

// Renders 1x (600x380) and 2x (1200x760) minimalist Space Black Matte DMG installer backgrounds.
// Usage: render-dmg-bg.swift <out-1x.png> <out-2x.png> <channel:stable|nightly> [version-label]

guard CommandLine.arguments.count >= 4 else {
    fputs("Usage: render-dmg-bg.swift <out-1x.png> <out-2x.png> <stable|nightly> [version]\n", stderr)
    exit(2)
}

let out1x = URL(fileURLWithPath: CommandLine.arguments[1])
let out2x = URL(fileURLWithPath: CommandLine.arguments[2])
let channel = CommandLine.arguments[3].lowercased()
let isNightly = channel == "nightly"

let widthPt: CGFloat = 600
let heightPt: CGFloat = 380
let iconCenterTopDownY: CGFloat = 224

func srgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1.0) -> CGColor {
    CGColor(colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!, components: [r / 255, g / 255, b / 255, a])!
}

func nsColor(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1.0) -> NSColor {
    NSColor(srgbRed: r / 255, green: g / 255, blue: b / 255, alpha: a)
}

func drawBackground(scale: CGFloat, to url: URL) throws {
    let pixelW = Int(widthPt * scale)
    let pixelH = Int(heightPt * scale)
    guard
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: pixelW,
            pixelsHigh: pixelH,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        )
    else {
        throw NSError(domain: "render-dmg-bg", code: 1)
    }
    rep.size = NSSize(width: widthPt, height: heightPt)

    NSGraphicsContext.saveGraphicsState()
    guard let nsCtx = NSGraphicsContext(bitmapImageRep: rep) else {
        throw NSError(domain: "render-dmg-bg", code: 2)
    }
    NSGraphicsContext.current = nsCtx
    let ctx = nsCtx.cgContext
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)

    // 1. Space Black Matte surface (#0E0E10 top -> #0A0A0A bottom, neutral depth around #0B0B0B)
    let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
    if let baseGrad = CGGradient(
        colorsSpace: colorSpace,
        colors: [srgb(14, 14, 16), srgb(10, 10, 10)] as CFArray,
        locations: [0.0, 1.0]
    ) {
        ctx.drawLinearGradient(
            baseGrad,
            start: CGPoint(x: widthPt / 2, y: heightPt),
            end: CGPoint(x: widthPt / 2, y: 0),
            options: []
        )
    }

    // 2. Editorial Header Typography (top-centered with generous whitespace)
    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = .center

    let titleText = isNightly ? "Install Flash Nightly" : "Install Flash"
    let titleAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 28, weight: .semibold),
        .foregroundColor: nsColor(244, 244, 245, 1.0),
        .paragraphStyle: paragraph,
        .kern: -0.6,
    ]
    let titleString = NSAttributedString(string: titleText, attributes: titleAttrs)
    let titleHeight = ceil(titleString.size().height)
    let titleTop: CGFloat = 46
    titleString.draw(in: CGRect(x: 40, y: heightPt - titleTop - titleHeight, width: widthPt - 80, height: titleHeight))

    let subtitleText = "Drag to Applications"
    let subtitleAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 13, weight: .regular),
        .foregroundColor: nsColor(142, 142, 147, 1.0),
        .paragraphStyle: paragraph,
    ]
    let subtitleString = NSAttributedString(string: subtitleText, attributes: subtitleAttrs)
    let subtitleHeight = ceil(subtitleString.size().height)
    let subtitleTop = titleTop + titleHeight + 8
    subtitleString.draw(
        in: CGRect(x: 40, y: heightPt - subtitleTop - subtitleHeight, width: widthPt - 80, height: subtitleHeight)
    )

    // 3. Minimalist right arrow centered between Flash.app (172, 224) and Applications (428, 224)
    let arrowCenterX = widthPt / 2
    let arrowY = heightPt - iconCenterTopDownY
    let arrowHalfLength: CGFloat = 18
    let chevronSize: CGFloat = 6
    let arrowStroke = isNightly ? srgb(245, 158, 11, 0.72) : srgb(161, 161, 170, 0.78)

    ctx.saveGState()
    ctx.setStrokeColor(arrowStroke)
    ctx.setLineWidth(1.5)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.move(to: CGPoint(x: arrowCenterX - arrowHalfLength, y: arrowY))
    ctx.addLine(to: CGPoint(x: arrowCenterX + arrowHalfLength, y: arrowY))
    ctx.move(to: CGPoint(x: arrowCenterX + arrowHalfLength - chevronSize, y: arrowY + chevronSize))
    ctx.addLine(to: CGPoint(x: arrowCenterX + arrowHalfLength, y: arrowY))
    ctx.addLine(to: CGPoint(x: arrowCenterX + arrowHalfLength - chevronSize, y: arrowY - chevronSize))
    ctx.strokePath()
    ctx.restoreGState()

    // 4. Crisp matte light label pills behind Finder's native black icon labels
    let pillHeight: CGFloat = 21
    let pillCornerRadius: CGFloat = 6.5
    let pillCenterTopDownY: CGFloat = 307.5
    let pillY = heightPt - pillCenterTopDownY - pillHeight / 2
    let pillFill = srgb(236, 236, 240, 0.92)

    func drawLabelPill(centerX: CGFloat, width: CGFloat) {
        let rect = CGRect(x: centerX - width / 2, y: pillY, width: width, height: pillHeight)
        let path = CGPath(
            roundedRect: rect,
            cornerWidth: pillCornerRadius,
            cornerHeight: pillCornerRadius,
            transform: nil
        )
        ctx.saveGState()
        ctx.setFillColor(pillFill)
        ctx.addPath(path)
        ctx.fillPath()
        ctx.restoreGState()
    }

    drawLabelPill(centerX: 172, width: isNightly ? 98 : 54)
    drawLabelPill(centerX: 428, width: 96)

    NSGraphicsContext.restoreGraphicsState()

    guard let pngData = rep.representation(using: .png, properties: [:]) else {
        throw NSError(domain: "render-dmg-bg", code: 3)
    }
    try pngData.write(to: url)
}

try drawBackground(scale: 1.0, to: out1x)
try drawBackground(scale: 2.0, to: out2x)
