import AppKit
import FlashCore
import SwiftUI

/// Full-width, edge-to-edge keyboard-navigable Unicode emoji picker shown in `Scope::Emoji`.
struct EmojiGridView: View {
    @Bindable var model: EmojiGridModel

    var body: some View {
        rootContent.flashThemed()
    }

    /// The view itself; `body` adds the active theme (`FlashThemedRoot`).
    @ViewBuilder private var rootContent: some View {
        VStack(spacing: 0) {
            categoryPillBar
            dividerLine
            gridContent
            if let preview = model.previewItem {
                dividerLine
                previewInspector(preview)
            }
        }
        .accessibilityIdentifier("flash.emoji.grid")
    }

    private var categoryPillBar: some View {
        ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: PanelMetrics.spaceXS) {
                    ForEach(EmojiCategoryPill.allPills) { pill in
                        let active = model.selectedCategory == pill.tag
                        Button {
                            model.onSelectCategory?(pill.tag)
                        } label: {
                            Text(pill.title)
                                .font(
                                    active ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption
                                )
                                .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                                .padding(.horizontal, EmojiGridMetrics.storePillPadH)
                                .frame(height: EmojiGridMetrics.storePillHeight)
                                .background(
                                    RoundedRectangle(cornerRadius: EmojiGridMetrics.storePillRadius, style: .continuous)
                                        .fill(active ? FlashStyle.fillSelected : FlashStyle.clear)
                                )
                                .overlay(
                                    RoundedRectangle(cornerRadius: EmojiGridMetrics.storePillRadius, style: .continuous)
                                        .strokeBorder(
                                            active ? FlashStyle.strokeControl : FlashStyle.clear,
                                            lineWidth: PanelMetrics.dividerWidth
                                        )
                                )
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(StitchPlainButtonStyle())
                        .id(pill.tag)
                        .accessibilityIdentifier(
                            "flash.emoji.cat.\(pill.tag.isEmpty ? "all" : pill.tag)")
                    }
                }
                .padding(.horizontal, PanelMetrics.spaceL)
            }
            .onChange(of: model.selectedCategory) { _, tag in
                withAnimation(.easeOut(duration: ResponsiveWindowMetrics.resizeAnimationDuration)) {
                    proxy.scrollTo(tag, anchor: .center)
                }
            }
        }
        .frame(height: EmojiGridMetrics.pillBarHeight)
    }

    private var gridContent: some View {
        let gridColumns = Array(
            repeating: GridItem(.flexible(minimum: EmojiGridMetrics.cellSize), spacing: EmojiGridMetrics.gridSpacing),
            count: max(1, model.columns))
        return ScrollViewReader { proxy in
            ScrollView(.vertical) {
                if model.items.isEmpty {
                    Text("No emojis found")
                        .font(FlashTextStyle.body)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, PanelMetrics.spaceL)
                } else {
                    LazyVGrid(columns: gridColumns, spacing: EmojiGridMetrics.gridSpacing) {
                        ForEach(model.items) { item in
                            emojiTile(item)
                                .id(item.index)
                        }
                    }
                    .padding(.horizontal, PanelMetrics.spaceL)
                    .padding(.vertical, PanelMetrics.spaceM)
                }
            }
            .onChange(of: model.selectedIndex) { _, target in
                proxy.scrollTo(target, anchor: .center)
            }
        }
    }

    private func emojiTile(_ item: EmojiTileItem) -> some View {
        let selected = model.selectedIndex == item.index
        let hovered = model.hoveredIndex == item.index
        return Button {
            model.onActivateTile?(item.index, .primary)
        } label: {
            Text(item.glyph)
                .font(EmojiGridMetrics.glyphFont)
                .frame(maxWidth: .infinity)
                .frame(height: EmojiGridMetrics.tileHeight)
                .background(
                    RoundedRectangle(cornerRadius: EmojiGridMetrics.cellRadius, style: .continuous)
                        .fill(
                            selected
                                ? FlashStyle.fillSelected
                                : hovered ? FlashStyle.fillHover : FlashStyle.clear)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: EmojiGridMetrics.cellRadius, style: .continuous)
                        .strokeBorder(
                            selected ? FlashStyle.strokeControl : FlashStyle.clear,
                            lineWidth: EmojiGridMetrics.selectionBorderWidth
                        )
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { inside in
            if inside {
                model.hoveredIndex = item.index
            } else if model.hoveredIndex == item.index {
                model.hoveredIndex = nil
            }
        }
        .accessibilityIdentifier("flash.emoji.tile.\(item.index)")
        .accessibilityLabel("\(item.glyph) \(item.name)")
    }

    private func previewInspector(_ item: EmojiTileItem) -> some View {
        HStack(spacing: PanelMetrics.spaceS) {
            Text(item.glyph)
                .font(EmojiGridMetrics.previewGlyphFont)
                .frame(width: EmojiGridMetrics.previewBadgeSize, height: EmojiGridMetrics.previewBadgeSize)
                .background(
                    RoundedRectangle(cornerRadius: EmojiGridMetrics.previewBadgeRadius, style: .continuous)
                        .fill(FlashStyle.fillControl)
                )

            Text(item.name)
                .font(FlashTextStyle.onboardingCaptionMedium)
                .foregroundStyle(FlashStyle.textPrimary)
                .lineLimit(EmojiGridMetrics.singleLine)

            let shortcode = ":\(item.name.lowercased().replacingOccurrences(of: " ", with: "_")):"
            Text(shortcode)
                .font(FlashTextStyle.keyword)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(EmojiGridMetrics.singleLine)

            Spacer(minLength: PanelMetrics.spaceS)

            if !item.category.isEmpty {
                Text(item.category)
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .padding(.horizontal, PanelMetrics.spaceS)
                    .padding(.vertical, PanelMetrics.spaceXS)
                    .background(
                        RoundedRectangle(cornerRadius: EmojiGridMetrics.storePillRadius, style: .continuous)
                            .fill(FlashStyle.fillControl)
                    )
            }

            Text("\u{21E5} Category")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(EmojiGridMetrics.singleLine)
        }
        .padding(.horizontal, PanelMetrics.spaceL)
        .frame(height: EmojiGridMetrics.previewBarHeight)
    }

    private var dividerLine: some View {
        Rectangle()
            .fill(FlashStyle.strokeDivider)
            .frame(height: PanelMetrics.dividerWidth)
    }
}

/// AppKit host view embedding `EmojiGridView` inside `LauncherPanel`.
/// Mounts its SwiftUI `NSHostingView` only while visible so hidden panels pay zero SwiftUI layout cost.
@MainActor
public final class EmojiGridHostView: NSView {
    public let model = EmojiGridModel()
    private var hostingView: NSHostingView<EmojiGridView>?

    public override var isHidden: Bool {
        didSet {
            guard isHidden != oldValue else { return }
            syncHostingView()
        }
    }

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func syncHostingView() {
        if isHidden {
            hostingView?.removeFromSuperview()
            hostingView = nil
        } else if hostingView == nil {
            let host = NSHostingView(rootView: EmojiGridView(model: model))
            host.frame = bounds
            host.autoresizingMask = [.width, .height]
            addSubview(host)
            hostingView = host
        }
    }
}
