import AppKit
import QuartzCore

/// Transient, click-through celebration confetti overlay fired when Onboarding completes.
@MainActor
public final class OnboardingConfetti {
    private static var activeWindows: [NSWindow] = []

    public static func fire(on screen: NSScreen? = NSScreen.main ?? NSScreen.screens.first) {
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion, let screen else { return }

        let frame = screen.frame
        let window = NSWindow(
            contentRect: frame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false)
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        window.ignoresMouseEvents = true
        window.level = .screenSaver
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        window.isReleasedWhenClosed = false

        let host = NSView(frame: NSRect(origin: .zero, size: frame.size))
        host.wantsLayer = true
        host.layer?.backgroundColor = FlashColor.clearCGColor
        window.contentView = host

        let ribbon = makeParticleImage(width: ConfettiMetrics.ribbonWidth, height: ConfettiMetrics.ribbonHeight)
        let square = makeParticleImage(width: ConfettiMetrics.squareSide, height: ConfettiMetrics.squareSide)
        let particles = [ribbon, square]
        let leftEmitter = makeCannon(
            at: CGPoint(
                x: frame.width * ConfettiMetrics.leftOriginXFraction,
                y: frame.height * ConfettiMetrics.originYFraction),
            angle: ConfettiMetrics.leftAngle,
            particles: particles)
        let rightEmitter = makeCannon(
            at: CGPoint(
                x: frame.width * ConfettiMetrics.rightOriginXFraction,
                y: frame.height * ConfettiMetrics.originYFraction),
            angle: ConfettiMetrics.rightAngle,
            particles: particles)

        host.layer?.addSublayer(leftEmitter)
        host.layer?.addSublayer(rightEmitter)

        activeWindows.append(window)
        window.orderFrontRegardless()

        DispatchQueue.main.asyncAfter(deadline: .now() + ConfettiMetrics.burstSeconds) {
            leftEmitter.birthRate = 0
            rightEmitter.birthRate = 0
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + ConfettiMetrics.fadeDelay) {
            NSAnimationContext.runAnimationGroup { context in
                context.duration = ConfettiMetrics.fadeDuration
                window.animator().alphaValue = 0
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + ConfettiMetrics.cleanupSeconds) {
            window.orderOut(nil)
            activeWindows.removeAll { $0 === window }
        }
    }

    private static func makeCannon(at point: CGPoint, angle: CGFloat, particles: [CGImage?]) -> CAEmitterLayer {
        let emitter = CAEmitterLayer()
        emitter.emitterPosition = point
        emitter.emitterSize = CGSize(width: ConfettiMetrics.emitterWidth, height: ConfettiMetrics.emitterHeight)
        emitter.emitterShape = .point
        emitter.beginTime = CACurrentMediaTime()
        emitter.emitterCells = FlashColor.confettiColors.enumerated().map { idx, color in
            let cell = CAEmitterCell()
            cell.contents = particles[idx % particles.count]
            cell.color = color
            cell.birthRate = ConfettiMetrics.birthRate / Float(FlashColor.confettiColors.count)
            cell.lifetime = ConfettiMetrics.lifetime
            cell.lifetimeRange = ConfettiMetrics.lifetimeRange
            cell.velocity = ConfettiMetrics.velocity
            cell.velocityRange = ConfettiMetrics.velocityRange
            cell.emissionLongitude = angle
            cell.emissionRange = ConfettiMetrics.emissionRange
            cell.yAcceleration = ConfettiMetrics.gravityY
            cell.spin = ConfettiMetrics.spin
            cell.spinRange = ConfettiMetrics.spinRange
            cell.scale = ConfettiMetrics.scale
            cell.scaleRange = ConfettiMetrics.scaleRange
            cell.alphaSpeed = ConfettiMetrics.alphaSpeed
            return cell
        }
        return emitter
    }

    private static func makeParticleImage(width: CGFloat, height: CGFloat) -> CGImage? {
        let size = NSSize(width: width, height: height)
        let image = NSImage(size: size, flipped: false) { rect in
            FlashColor.confettiParticleBase.setFill()
            NSBezierPath(
                roundedRect: rect,
                xRadius: ConfettiMetrics.ribbonRadius,
                yRadius: ConfettiMetrics.ribbonRadius
            ).fill()
            return true
        }
        var proposed = NSRect(origin: .zero, size: size)
        return image.cgImage(forProposedRect: &proposed, context: nil, hints: nil)
    }
}
