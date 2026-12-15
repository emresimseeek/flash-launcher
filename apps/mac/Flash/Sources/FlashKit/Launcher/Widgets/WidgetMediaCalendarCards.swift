import AppKit
import SwiftUI

// MARK: - Now Playing / Media Card

struct NowPlayingWidgetCard: View {
    let card: WidgetCardDTO
    let liveMedia: WidgetLiveMedia
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isCompact: Bool { card.colSpan <= 3 }
    private var isWide: Bool { card.colSpan >= 10 }

    private var resolvedTitle: String {
        if liveMedia.isAvailable { return liveMedia.title }
        if card.payload["playing"]?.boolValue == true || !card.actionTarget.isEmpty {
            return card.title
        }
        return ""
    }

    private var resolvedArtist: String {
        if liveMedia.isAvailable {
            return liveMedia.artist.isEmpty ? liveMedia.appName : liveMedia.artist
        }
        return card.subtitle
    }

    private var resolvedAppName: String {
        if !liveMedia.appName.isEmpty { return liveMedia.appName }
        return card.payload["app_name"]?.stringValue ?? "Media"
    }

    private var isPlaying: Bool {
        if liveMedia.isAvailable { return liveMedia.isPlaying }
        return card.payload["playing"]?.boolValue ?? (card.statusKind == "live")
    }

    private var hasTrack: Bool { !resolvedTitle.isEmpty }
    private var statusKind: String { hasTrack ? (isPlaying ? "live" : "paused") : "idle" }
    private var statusBadge: String { hasTrack ? (isPlaying ? "Playing" : "Paused") : "Idle" }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: hasTrack ? resolvedAppName : "Now Playing",
            statusBadge: statusBadge,
            statusKind: statusKind,
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            if hasTrack {
                activeContent
            } else {
                idleContent
            }
        }
    }

    private var activeContent: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.microGap) {
            HStack(spacing: WidgetMetrics.innerGap) {
                artworkTile
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text(resolvedTitle)
                        .font(WidgetMetrics.cardTitleFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text(resolvedArtist)
                        .font(WidgetMetrics.cardSubtitleFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                transportControls
            }

            if !isCompact && liveMedia.durationSeconds > 0 {
                progressScrubber
            }
        }
    }

    private var idleContent: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Text("No Media Active")
                    .font(WidgetMetrics.cardTitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Text("Start playback from Music or Spotify")
                    .font(WidgetMetrics.cardSubtitleFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            WidgetInlineControlButton(
                label: isCompact ? "" : "Play Last",
                symbol: "play.fill",
                style: "secondary",
                tone: card.accentTone,
                accessibilityText: "Play Last Track"
            ) {
                onEvent(.inlineAction(card: card, actionId: "media_toggle", target: ""))
            }
        }
    }

    private var artworkTile: some View {
        let side = isCompact ? WidgetMetrics.artworkCompactSize : WidgetMetrics.artworkSize
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.artworkRadius, style: .continuous)
        return ZStack(alignment: .bottomTrailing) {
            if let image = liveMedia.artworkImage {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFill()
                    .frame(width: side, height: side)
                    .clipShape(shape)
            } else {
                FlashSquircleIcon(
                    systemName: "music.note",
                    tone: .rose,
                    size: side,
                    cornerRadius: WidgetMetrics.artworkRadius
                )
            }
            if isPlaying {
                equalizerBars
                    .padding(WidgetMetrics.microGap)
            }
        }
        .frame(width: side, height: side)
    }

    private var equalizerBars: some View {
        HStack(alignment: .bottom, spacing: WidgetMetrics.eqBarGap) {
            Capsule().fill(FlashIconTone.glyphSwiftUIColor)
                .frame(width: WidgetMetrics.eqBarWidth, height: WidgetMetrics.eqMidHeight)
            Capsule().fill(FlashIconTone.glyphSwiftUIColor)
                .frame(width: WidgetMetrics.eqBarWidth, height: WidgetMetrics.eqTallHeight)
            Capsule().fill(FlashIconTone.glyphSwiftUIColor)
                .frame(width: WidgetMetrics.eqBarWidth, height: WidgetMetrics.eqLowHeight)
        }
    }

    private var transportControls: some View {
        HStack(spacing: WidgetMetrics.mediaTransportGap) {
            if !isCompact {
                WidgetInlineControlButton(
                    label: "",
                    symbol: "backward.fill",
                    style: "secondary",
                    tone: card.accentTone,
                    accessibilityText: "Previous Track"
                ) {
                    onEvent(.inlineAction(card: card, actionId: "media_prev", target: liveMedia.token))
                }
            }
            WidgetInlineControlButton(
                label: "",
                symbol: isPlaying ? "pause.fill" : "play.fill",
                style: "primary",
                tone: card.accentTone,
                accessibilityText: isPlaying ? "Pause" : "Play"
            ) {
                onEvent(.inlineAction(card: card, actionId: "media_toggle", target: liveMedia.token))
            }
            if !isCompact {
                WidgetInlineControlButton(
                    label: "",
                    symbol: "forward.fill",
                    style: "secondary",
                    tone: card.accentTone,
                    accessibilityText: "Next Track"
                ) {
                    onEvent(.inlineAction(card: card, actionId: "media_next", target: liveMedia.token))
                }
            }
        }
    }

    private var progressScrubber: some View {
        HStack(spacing: WidgetMetrics.tightGap) {
            if isWide {
                Text(Self.formatSeconds(liveMedia.positionSeconds))
                    .font(WidgetMetrics.microFont)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            GeometryReader { geo in
                let width = max(geo.size.width, 1)
                let fillWidth = width * CGFloat(liveMedia.progress01)
                ZStack(alignment: .leading) {
                    Capsule().fill(WidgetMetrics.progressTrackColor(dark: isDark))
                    Capsule()
                        .fill(WidgetMetrics.toneColor(card.accentTone, dark: isDark))
                        .frame(width: fillWidth)
                }
                .contentShape(Rectangle())
                .onTapGesture { location in
                    guard isInteractive else { return }
                    let fraction = min(max(Double(location.x / width), 0), 1)
                    onEvent(.mediaSeek(card: card, fraction: fraction))
                }
            }
            .frame(height: WidgetMetrics.progressBarHeight)
            if isWide {
                Text(Self.formatSeconds(liveMedia.durationSeconds))
                    .font(WidgetMetrics.microFont)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
        }
    }

    private static func formatSeconds(_ secs: Double) -> String {
        let clamped = max(0, Int(secs.rounded()))
        let m = clamped / 60
        let s = clamped % 60
        return String(format: "%d:%02d", m, s)
    }
}

// MARK: - Up Next / Calendar Card

struct CalendarWidgetCard: View {
    let card: WidgetCardDTO
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isCompact: Bool { card.colSpan <= 3 }
    private var isWide: Bool { card.colSpan >= 10 }

    private var upcomingCount: Int { card.payload["upcoming_count"]?.intValue ?? 0 }
    private var joinURL: String { card.payload["join_url"]?.stringValue ?? "" }
    private var videoProvider: String { card.payload["video_provider"]?.stringValue ?? "" }
    private var calendarName: String { card.payload["calendar_name"]?.stringValue ?? "Calendar" }
    private var colorHex: String { card.payload["color_hex"]?.stringValue ?? "" }
    private var startSec: Int64? { card.payload["start_s"]?.int64Value }
    private var endSec: Int64? { card.payload["end_s"]?.int64Value }
    private var secondEvent: [String: WidgetJSONValue]? { card.payload["next_event"]?.objectValue }

    private var accentBarColor: Color {
        WidgetMetrics.colorFromHex(colorHex) ?? WidgetMetrics.toneColor(card.accentTone, dark: isDark)
    }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "Up Next",
            statusBadge: card.badge,
            statusKind: card.statusKind,
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            if upcomingCount > 0 {
                upcomingContent
            } else {
                freeContent
            }
        }
    }

    private var upcomingContent: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            RoundedRectangle(cornerRadius: WidgetMetrics.accentBarRadius, style: .continuous)
                .fill(accentBarColor)
                .frame(width: WidgetMetrics.accentBarWidth)

            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Text(card.title)
                    .font(WidgetMetrics.cardTitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Text(timeRangeDetail)
                    .font(WidgetMetrics.cardSubtitleFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 0)

            if !joinURL.isEmpty && !isCompact {
                WidgetInlineControlButton(
                    label: videoProvider.isEmpty ? "Join" : "Join \(videoProvider)",
                    symbol: "video.fill",
                    style: "primary",
                    tone: card.accentTone,
                    accessibilityText: "Join Meeting"
                ) {
                    onEvent(.inlineAction(card: card, actionId: "join_meeting", target: joinURL))
                }
            }

            if isWide, let second = secondEvent {
                Rectangle()
                    .fill(WidgetMetrics.hairlineDivider(dark: isDark))
                    .frame(width: WidgetMetrics.borderWidth)
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text("Later \u{00B7} \(upcomingCount) today")
                        .font(WidgetMetrics.microFont)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .lineLimit(1)
                    Text(second["title"]?.stringValue ?? "Next Event")
                        .font(WidgetMetrics.cardSubtitleFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private var freeContent: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Text("Clear Schedule")
                    .font(WidgetMetrics.cardTitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Text("No meetings for 24h")
                    .font(WidgetMetrics.cardSubtitleFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            if !isCompact {
                WidgetInlineControlButton(
                    label: "+ Event",
                    symbol: "plus",
                    style: "secondary",
                    tone: card.accentTone,
                    accessibilityText: "Create Calendar Event"
                ) {
                    onEvent(.inlineAction(card: card, actionId: "new_calendar_event", target: ""))
                }
            }
        }
    }

    private var timeRangeDetail: String {
        guard let startSec else { return card.subtitle }
        let startStr = Self.formatTime(epochSeconds: startSec)
        if let endSec, endSec > startSec, !isCompact {
            let endStr = Self.formatTime(epochSeconds: endSec)
            return "\(startStr) \u{2013} \(endStr) \u{00B7} \(calendarName)"
        }
        return "\(startStr) \u{00B7} \(calendarName)"
    }

    private static let timeFormatter: DateFormatter = {
        let fmt = DateFormatter()
        fmt.dateFormat = "HH:mm"
        return fmt
    }()

    private static func formatTime(epochSeconds: Int64) -> String {
        timeFormatter.string(from: Date(timeIntervalSince1970: TimeInterval(epochSeconds)))
    }
}
