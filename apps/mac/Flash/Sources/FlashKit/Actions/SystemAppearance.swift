import Carbon
import CoreServices
import Foundation

/// Toggles macOS Dark Mode through System Events (`appearance preferences`'s `dark mode` property).
@MainActor
public final class SystemAppearance {
    private let channel: AppleEventChannel
    private let panes: PaneNames

    public init(channel: AppleEventChannel, panes: PaneNames = .current) {
        self.channel = channel
        self.panes = panes
    }

    public func toggleDarkMode(done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        guard let target = AutomationTarget.byID(AutomationTarget.systemEventsID),
            let getFeature = target.features.first(where: { $0.request.eventID == AEEventID(kAEGetData) }),
            let setFeature = target.features.first(where: { $0.request.eventID == AEEventID(kAESetData) })
        else {
            done(.failed("Toggle Dark Mode failed"))
            return
        }
        channel.send(getFeature.request, startsWithoutWindow: target.startsWithoutWindow) { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .sent(let reply):
                guard let current = reply.boolean else {
                    done(.failed("Toggle Dark Mode failed (error \(reply.status))"))
                    return
                }
                var setRequest = setFeature.request
                setRequest.parameters[FourCharCode(keyAEData)] = .boolean(!current)
                self.channel.send(setRequest, startsWithoutWindow: target.startsWithoutWindow) { setOutcome in
                    done(self.mapSetOutcome(setOutcome, target: target))
                }
            case .denied:
                done(.denied(AutomationText.deniedStatus(target: target, panes: self.panes), target: target.id))
            case .didNotStart:
                done(.failed(AutomationText.didNotStart))
            case .notRunning:
                done(.failed(AutomationText.notRunning(target)))
            case .failed(let code):
                done(.failed("Toggle Dark Mode failed (error \(code))"))
            }
        }
    }

    private func mapSetOutcome(_ outcome: SendOutcome, target: AutomationTarget) -> SystemCommandOutcome {
        switch outcome {
        case .sent:
            return .succeeded
        case .denied:
            return .denied(AutomationText.deniedStatus(target: target, panes: panes), target: target.id)
        case .didNotStart:
            return .failed(AutomationText.didNotStart)
        case .notRunning:
            return .failed(AutomationText.notRunning(target))
        case .failed(let code):
            return .failed("Toggle Dark Mode failed (error \(code))")
        }
    }
}
