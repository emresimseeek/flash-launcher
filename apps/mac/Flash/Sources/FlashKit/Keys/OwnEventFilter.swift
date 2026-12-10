/// Recognises the events Flash posted itself. Either the tag or the pid is enough: whether the user
/// data survives to a session tap is not documented, and the pid field may be zero for some
/// sources, so the two cover each other.
public struct OwnEventFilter: Sendable {
    public let ownPID: Int64

    public init(ownPID: Int64) {
        self.ownPID = ownPID
    }

    /// Which of the two fields matched; both false for a foreign event.
    public func match(_ event: ObservedEvent) -> (byTag: Bool, byPID: Bool) {
        (event.userData == OwnEventTag.userData, event.sourcePID != 0 && event.sourcePID == ownPID)
    }
}
