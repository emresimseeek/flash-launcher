#!/usr/bin/env swift
import AppKit
import CoreGraphics
import Foundation

// Renders 1x (660x420) and 2x (1320x840) Space Black Matte DMG installer backgrounds.
// Usage: render-dmg-bg.swift <out-1x.png> <out-2x.png> <channel:stable|nightly> <version-label>

guard CommandLine.arguments.count >= 5 else {
    fputs("Usage: render-dmg-bg.swift <out-1x.png> <out-2x.png> <stable|nightly> <version>\n", stderr)
    exit(2)
}

let out1x = URL(fileURLWithPath: CommandLine.arguments[1])
let out2x = URL(fileURLWithPath: CommandLine.arguments[2])
let channel = CommandLine.arguments[3].lowercased()
let versionLabel = CommandLine.arguments[4]
let isNightly = channel == "nightly"

let widthPt: CGFloat = 660
let heightPt: CGFloat = 420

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

    let bounds = CGRect(x: 0, y: 0, width: widthPt, height: heightPt)

    // 1. Base Space Black Matte surface (#0B0B0B -> #0F1014)
    let colorSpace = CGColorSpace(name: CGColorSpace.sRGB)!
    if let baseGrad = CGGradient(
        colorsSpace: colorSpace,
        colors: [srgb(15, 16, 20), srgb(11, 11, 11)] as CFArray,
        locations: [0.0, 1.0]
    ) {
        ctx.drawLinearGradient(
            baseGrad,
            start: CGPoint(x: widthPt / 2, y: heightPt),
            end: CGPoint(x: widthPt / 2, y: 0),
            options: []
        )
    }

    // 2. Subtle atmospheric top glow (Midnight Sapphire for Stable, Warm Amber for Nightly)
    let glowColor = isNightly ? srgb(217, 119, 6, 0.22) : srgb(38, 75, 140, 0.24)
    let glowMid = isNightly ? srgb(180, 83, 9, 0.07) : srgb(29, 59, 115, 0.08)
    let glowEnd = srgb(11, 11, 11, 0.0)
    if let radial = CGGradient(
        colorsSpace: colorSpace,
        colors: [glowColor, glowMid, glowEnd] as CFArray,
        locations: [0.0, 0.55, 1.0]
    ) {
        ctx.drawRadialGradient(
            radial,
            startCenter: CGPoint(x: widthPt / 2, y: heightPt + 20),
            startRadius: 10,
            endCenter: CGPoint(x: widthPt / 2, y: heightPt - 40),
            endRadius: 340,
            options: [.drawsAfterEndLocation]
        )
    }

    // 3. Faint architectural dot grid in the middle band for tactile depth
    ctx.setFillColor(srgb(244, 244, 245, 0.032))
    let gridSpacing: CGFloat = 24
    var gx: CGFloat = 24
    while gx < widthPt - 16 {
        var gy: CGFloat = 24
        while gy < heightPt - 16 {
            ctx.fill(CGRect(x: gx, y: gy, width: 1, height: 1))
            gy += gridSpacing
        }
        gx += gridSpacing
    }

    // 4. Two icon pedestals aligned with Finder icon coordinates:
    //    Finder (180, 212) -> CG center (180, 420 - 212 = 208)
    //    Finder (480, 212) -> CG center (480, 420 - 212 = 208)
    let cardW: CGFloat = 176
    let cardH: CGFloat = 176
    let cardCenterY: CGFloat = 202
    let leftRect = CGRect(x: 180 - cardW / 2, y: cardCenterY - cardH / 2, width: cardW, height: cardH)
    let rightRect = CGRect(x: 480 - cardW / 2, y: cardCenterY - cardH / 2, width: cardW, height: cardH)

    // Left pedestal (app source)
    let leftPath = CGPath(roundedRect: leftRect, cornerWidth: 26, cornerHeight: 26, transform: nil)
    ctx.addPath(leftPath)
    ctx.setFillColor(srgb(22, 23, 28, 0.72))
    ctx.fillPath()
    ctx.addPath(leftPath)
    ctx.setStrokeColor(srgb(244, 244, 245, 0.09))
    ctx.setLineWidth(1)
    ctx.strokePath()

    // Right pedestal (Applications drop target with subtle dashed accent border)
    let rightPath = CGPath(roundedRect: rightRect, cornerWidth: 26, cornerHeight: 26, transform: nil)
    ctx.addPath(rightPath)
    ctx.setFillColor(srgb(22, 23, 28, 0.50))
    ctx.fillPath()
    ctx.saveGState()
    ctx.addPath(rightPath)
    ctx.setStrokeColor(isNightly ? srgb(245, 158, 11, 0.36) : srgb(214, 207, 194, 0.28))
    ctx.setLineWidth(1.25)
    ctx.setLineDash(phase: 0, lengths: [6, 5])
    ctx.strokePath()
    ctx.restoreGState()

    // 5. Precision drag arrow centered between the two pedestals (x: 292 -> 368, y: 208)
    let arrowY: CGFloat = 208
    let accentStroke = isNightly ? srgb(245, 158, 11, 0.92) : srgb(229, 222, 201, 0.88)
    let arrowPillRect = CGRect(x: 292, y: arrowY - 22, width: 76, height: 44)
    let arrowPill = CGPath(roundedRect: arrowPillRect, cornerWidth: 22, cornerHeight: 22, transform: nil)
    ctx.addPath(arrowPill)
    ctx.setFillColor(isNightly ? srgb(245, 158, 11, 0.10) : srgb(214, 207, 194, 0.08))
    ctx.fillPath()
    ctx.addPath(arrowPill)
    ctx.setStrokeColor(isNightly ? srgb(245, 158, 11, 0.24) : srgb(214, 207, 194, 0.16))
    ctx.setLineWidth(1)
    ctx.strokePath()

    ctx.saveGState()
    ctx.setStrokeColor(accentStroke)
    ctx.setLineWidth(2.2)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.move(to: CGPoint(x: 312, y: arrowY))
    ctx.addLine(to: CGPoint(x: 348, y: arrowY))
    ctx.move(to: CGPoint(x: 339, y: arrowY + 8))
    ctx.addLine(to: CGPoint(x: 349, y: arrowY))
    ctx.addLine(to: CGPoint(x: 339, y: arrowY - 8))
    ctx.strokePath()
    ctx.restoreGState()

    // 6. Crisp Header Typography
    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = .center

    let titleText = isNightly ? "Install Flash Nightly" : "Install Flash"
    let titleAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 22, weight: .semibold),
        .foregroundColor: nsColor(244, 244, 245, 0.96),
        .paragraphStyle: paragraph,
        .kern: -0.4,
    ]
    NSAttributedString(string: titleText, attributes: titleAttrs)
        .draw(in: CGRect(x: 40, y: 346, width: widthPt - 80, height: 32))

    let subtitleText =
        isNightly
        ? "Drag Flash Nightly into Applications to install"
        : "Drag Flash into Applications to install"
    let subtitleAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 13, weight: .regular),
        .foregroundColor: nsColor(161, 161, 170, 0.90),
        .paragraphStyle: paragraph,
    ]
    NSAttributedString(string: subtitleText, attributes: subtitleAttrs)
        .draw(in: CGRect(x: 40, y: 320, width: widthPt - 80, height: 22))

    // 7. Subtle Nightly badge pill when nightly
    if isNightly {
        let badgeRect = CGRect(x: widthPt / 2 - 44, y: 60, width: 88, height: 20)
        let badgePath = CGPath(roundedRect: badgeRect, cornerWidth: 10, cornerHeight: 10, transform: nil)
        ctx.addPath(badgePath)
        ctx.setFillColor(srgb(245, 158, 11, 0.14))
        ctx.fillPath()
        ctx.addPath(badgePath)
        ctx.setStrokeColor(srgb(245, 158, 11, 0.35))
        ctx.setLineWidth(1)
        ctx.strokePath()
        let badgeAttrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 10, weight: .semibold),
            .foregroundColor: nsColor(251, 191, 36, 0.95),
            .paragraphStyle: paragraph,
            .kern: 0.8,
        ]
        NSAttributedString(string: "NIGHTLY", attributes: badgeAttrs)
            .draw(in: CGRect(x: badgeRect.minX, y: badgeRect.minY + 3, width: badgeRect.width, height: 14))
    }

    // 8. Quiet version footer
    let cleanVersion = versionLabel.trimmingCharacters(in: .whitespacesAndNewlines)
    let footerText = cleanVersion.isEmpty ? "macOS · Apple Silicon" : "\(cleanVersion) · macOS Apple Silicon"
    let footerAttrs: [NSAttributedString.Key: Any] = [
        .font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .medium),
        .foregroundColor: nsColor(113, 113, 122, 0.85),
        .paragraphStyle: paragraph,
    ]
    NSAttributedString(string: footerText, attributes: footerAttrs)
        .draw(in: CGRect(x: 40, y: 28, width: widthPt - 80, height: 18))

    // 9. Hairline inner frame
    ctx.setStrokeColor(srgb(244, 244, 245, 0.05))
    ctx.setLineWidth(1)
    ctx.stroke(bounds.insetBy(dx: 0.5, dy: 0.5))

    NSGraphicsContext.restoreGraphicsState()

    guard let pngData = rep.representation(using: .png, properties: [:]) else {
        throw NSError(domain: "render-dmg-bg", code: 3)
    }
    try pngData.write(to: url)
}

try drawBackground(scale: 1.0, to: out1x)
try drawBackground(scale: 2.0, to: out2x)
