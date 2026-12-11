import AppKit
import FlashCore
import SwiftUI

/// Stitch 3-column Store Marketplace Card Grid with monochrome category pills, Featured Spotlight
/// banner with sapphire glow, semantic green Installed pills, and 38/62 split detail/source drawer.
public struct StoreMarketplaceView: View {
    @Bindable var model: StoreMarketplaceModel
    @Environment(\.colorScheme) private var colorScheme

    private static let singleLine = 1

    public init(model: StoreMarketplaceModel) {
        self.model = model
    }

    private var isDark: Bool {
        FlashThemeStore.shared.theme.isDark(appearanceIsDark: colorScheme == .dark)
    }

    private var columns: [GridItem] {
        Array(
            repeating: GridItem(.flexible(), spacing: StitchStoreMetrics.gridGap),
            count: StitchStoreMetrics.gridColumnCount
        )
    }

    public var body: some View {
        ZStack {
            if let active = model.drawerItem {
                StoreDetailDrawerView(
                    item: active,
                    listItems: model.filteredItems,
                    lines: model.drawerLines,
                    isDark: isDark,
                    onSelect: { model.openDrawer(for: $0) },
                    onBack: { model.closeDrawer() },
                    onPrimary: { model.activate(active, pick: .primary) },
                    onAlternate: { model.activate(active, pick: .alternate) },
                    onUninstall: {
                        model.activate(active, pick: active.isNative ? .alternate : .action3)
                    }
                )
            } else {
                VStack(spacing: .zero) {
                    categoryBar
                    Rectangle()
                        .fill(FlashStyle.stitchHairline(dark: isDark))
                        .frame(height: PageMetrics.dividerWidth)
                    ScrollView {
                        VStack(alignment: .leading, spacing: StitchStoreMetrics.contentPad) {
                            if let spotlight = model.spotlightItem {
                                spotlightBanner(spotlight)
                            }
                            if model.filteredItems.isEmpty {
                                emptyState
                            } else {
                                LazyVGrid(columns: columns, spacing: StitchStoreMetrics.gridGap) {
                                    ForEach(Array(model.filteredItems.enumerated()), id: \.element.id) { idx, item in
                                        StoreCardView(
                                            item: item,
                                            isSelected: idx == model.selectedIndex,
                                            isDark: isDark,
                                            onOpen: {
                                                model.selectedIndex = idx
                                                model.openDrawer(for: item)
                                            },
                                            onPrimaryAction: {
                                                model.activate(item, pick: .primary)
                                            }
                                        )
                                    }
                                }
                            }
                        }
                        .padding(.horizontal, StitchStoreMetrics.contentPad)
                        .padding(.top, StitchStoreMetrics.contentPad)
                        .padding(.bottom, StitchStoreMetrics.bottomClearance)
                    }
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.store.marketplace")
    }

    private var categoryBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: StitchStoreMetrics.categoryPillGap) {
                ForEach(StoreCategory.allCases) { category in
                    let active = model.selectedCategory == category
                    Button {
                        model.selectedCategory = category
                    } label: {
                        Text(category.rawValue)
                            .font(active ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption)
                            .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                            .padding(.horizontal, StitchStoreMetrics.categoryPillPadH)
                            .padding(.vertical, StitchStoreMetrics.categoryPillPadV)
                            .background(
                                Capsule().fill(active ? FlashStyle.stitchPillFill(dark: isDark) : .clear)
                            )
                            .overlay(
                                Capsule().strokeBorder(
                                    active ? FlashStyle.stitchBorder(dark: isDark) : .clear,
                                    lineWidth: PageMetrics.dividerWidth
                                )
                            )
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .accessibilityIdentifier("flash.store.cat.\(category.rawValue.lowercased())")
                }
            }
            .padding(.horizontal, StitchStoreMetrics.categoryPadH)
            .padding(.vertical, StitchStoreMetrics.categoryPadV)
        }
    }

    private func spotlightBanner(_ item: StoreCardItem) -> some View {
        let cardShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.cardRadius, style: .continuous)
        let iconShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.spotlightIconRadius, style: .continuous)
        let ctaShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.ctaRadius, style: .continuous)
        return ZStack(alignment: .topTrailing) {
            Circle()
                .fill(
                    RadialGradient(
                        stops: FlashStyle.stitchSapphireGlowStops(dark: isDark),
                        center: .center,
                        startRadius: .zero,
                        endRadius: StitchStoreMetrics.spotlightAuraRadius
                    )
                )
                .frame(width: StitchStoreMetrics.spotlightAuraSize, height: StitchStoreMetrics.spotlightAuraSize)
                .blur(radius: StitchStoreMetrics.spotlightAuraBlur)
                .offset(x: StitchStoreMetrics.spotlightAuraOffset, y: -StitchStoreMetrics.spotlightAuraOffset)
                .allowsHitTesting(false)

            HStack(spacing: StitchStoreMetrics.contentPad) {
                Image(systemName: StoreMarketplaceModel.symbolName(for: item.iconKey))
                    .font(FlashTextStyle.onboardingPermGlyph)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .frame(
                        width: StitchStoreMetrics.spotlightIconSize,
                        height: StitchStoreMetrics.spotlightIconSize
                    )
                    .background(iconShape.fill(FlashStyle.stitchPillFill(dark: isDark)))
                    .overlay(
                        iconShape.strokeBorder(
                            FlashStyle.stitchBorder(dark: isDark),
                            lineWidth: PageMetrics.dividerWidth
                        )
                    )

                VStack(alignment: .leading, spacing: PanelMetrics.spaceXS) {
                    HStack(spacing: PanelMetrics.spaceS) {
                        Text("FEATURED SPOTLIGHT")
                            .font(FlashTextStyle.onboardingBadge)
                            .tracking(StitchStoreMetrics.eyebrowTracking)
                            .foregroundStyle(FlashStyle.stitchGrantedInk(dark: isDark))
                        if item.isNative {
                            Text("\u{2022} Native")
                                .font(FlashTextStyle.onboardingBadge)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                    }
                    Text(item.title)
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(Self.singleLine)
                    Text(item.subtitle)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(Self.singleLine)
                }

                Spacer(minLength: PanelMetrics.spaceS)

                Button {
                    model.activate(item, pick: .primary)
                } label: {
                    if item.isInstalled {
                        Text("Installed")
                            .font(FlashTextStyle.onboardingCaptionMedium)
                            .foregroundStyle(FlashStyle.stitchGrantedInk(dark: isDark))
                            .padding(.horizontal, StitchStoreMetrics.ctaPadH)
                            .padding(.vertical, StitchStoreMetrics.ctaPadV)
                            .background(Capsule().fill(FlashStyle.stitchGrantedTint(dark: isDark)))
                    } else {
                        Text("Install")
                            .font(FlashTextStyle.onboardingCaptionMedium)
                            .foregroundStyle(FlashStyle.stitchPrimaryInk(dark: isDark))
                            .padding(.horizontal, StitchStoreMetrics.ctaPadH)
                            .padding(.vertical, StitchStoreMetrics.ctaPadV)
                            .background(ctaShape.fill(FlashStyle.stitchPrimaryFill(dark: isDark)))
                    }
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
            .padding(StitchStoreMetrics.contentPad)
        }
        .background(cardShape.fill(FlashStyle.stitchCardFill(dark: isDark)))
        .overlay(
            cardShape.strokeBorder(
                FlashStyle.stitchBorder(dark: isDark),
                lineWidth: PageMetrics.dividerWidth
            )
        )
        .clipShape(cardShape)
        .contentShape(cardShape)
        .onTapGesture {
            model.openDrawer(for: item)
        }
        .accessibilityIdentifier("flash.store.spotlight")
    }

    private var emptyState: some View {
        VStack(spacing: PanelMetrics.spaceS) {
            Image(systemName: model.items.isEmpty ? "wifi.slash" : "magnifyingglass")
                .font(FlashTextStyle.onboardingCardTitle)
                .foregroundStyle(FlashStyle.textTertiary)
            Text(
                !model.statusMessage.isEmpty
                    ? model.statusMessage
                    : (model.items.isEmpty ? "Plugin Store is currently offline" : "No matching plugins")
            )
            .font(FlashTextStyle.onboardingBody)
            .foregroundStyle(FlashStyle.textSecondary)
            if model.items.isEmpty && model.statusMessage.isEmpty {
                Text("Check your internet connection or configure a store catalog in Settings.")
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(PanelMetrics.spaceL)
    }
}

private struct StoreCardView: View {
    let item: StoreCardItem
    let isSelected: Bool
    let isDark: Bool
    let onOpen: () -> Void
    let onPrimaryAction: () -> Void
    @State private var isHovered = false

    private static let descriptionLines = 2
    private static let singleLine = 1

    var body: some View {
        let cardShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.cardRadius, style: .continuous)
        let iconShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.cardIconRadius, style: .continuous)
        VStack(alignment: .leading, spacing: StitchStoreMetrics.cardGap) {
            HStack(alignment: .top) {
                Image(systemName: StoreMarketplaceModel.symbolName(for: item.iconKey))
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(
                        item.isNotice
                            ? FlashStyle.stitchDangerHover(dark: isDark)
                            : (isSelected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                    )
                    .frame(width: StitchStoreMetrics.cardIconSize, height: StitchStoreMetrics.cardIconSize)
                    .background(
                        iconShape.fill(
                            isSelected
                                ? FlashStyle.stitchKeycapFill(dark: isDark)
                                : FlashStyle.stitchPillFill(dark: isDark)
                        )
                    )
                    .overlay(
                        iconShape.strokeBorder(
                            FlashStyle.stitchHairline(dark: isDark),
                            lineWidth: PageMetrics.dividerWidth
                        )
                    )

                Spacer(minLength: PanelMetrics.spaceXS)

                Button(action: onPrimaryAction) {
                    Text(badgeLabel)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(
                            item.isInstalled
                                ? FlashStyle.stitchGrantedInk(dark: isDark)
                                : FlashStyle.textSecondary
                        )
                        .padding(.horizontal, StitchStoreMetrics.badgePadH)
                        .padding(.vertical, StitchStoreMetrics.badgePadV)
                        .background(
                            Capsule().fill(
                                item.isInstalled
                                    ? FlashStyle.stitchGrantedTint(dark: isDark)
                                    : (isDark
                                        ? FlashStyle.stitchPillFill(dark: true)
                                        : FlashStyle.onboardingWindowFill(dark: false))
                            )
                        )
                        .overlay(
                            Capsule().strokeBorder(
                                item.isInstalled ? .clear : FlashStyle.stitchBorder(dark: isDark),
                                lineWidth: PageMetrics.dividerWidth
                            )
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
            }

            VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.textStackGap) {
                Text(item.title)
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(Self.singleLine)
                Text(item.subtitle)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(Self.descriptionLines)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }

            Spacer(minLength: .zero)

            VStack(spacing: StitchStoreMetrics.footerTopPad) {
                Rectangle()
                    .fill(FlashStyle.stitchHairline(dark: isDark))
                    .frame(height: PageMetrics.dividerWidth)
                HStack {
                    Text(item.isNative ? "Built-in" : "Extension")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Spacer(minLength: PanelMetrics.spaceXS)
                    Text("Details \u{2192}")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(isSelected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                }
            }
        }
        .padding(StitchStoreMetrics.cardPad)
        .background(
            cardShape.fill(
                isSelected ? FlashStyle.stitchPillFill(dark: isDark) : FlashStyle.stitchCardFill(dark: isDark)
            )
        )
        .overlay(
            cardShape.strokeBorder(
                isSelected
                    ? FlashStyle.stitchSelectedBorder(dark: isDark)
                    : (isHovered
                        ? FlashStyle.stitchBorder(dark: isDark)
                        : FlashStyle.stitchHairline(dark: isDark)),
                lineWidth: PageMetrics.dividerWidth
            )
        )
        .contentShape(cardShape)
        .onHover { isHovered = $0 }
        .onTapGesture(perform: onOpen)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { onOpen() }
        .accessibilityIdentifier("flash.store.card.\(item.id)")
    }

    private var badgeLabel: String {
        if !item.accessory.isEmpty {
            return item.accessory
        }
        return "Install"
    }
}

/// Stitch 38% / 62% split slide-over Detail & Source Drawer preserving `flash.store.drawer.*` AX ids.
public struct StoreDetailDrawerView: View {
    let item: StoreCardItem
    let listItems: [StoreCardItem]
    let lines: [StoreDetailLine]
    let isDark: Bool
    let onSelect: (StoreCardItem) -> Void
    let onBack: () -> Void
    let onPrimary: () -> Void
    let onAlternate: () -> Void
    let onUninstall: () -> Void

    private static let compactDescLines = 2
    private static let singleLine = 1

    public var body: some View {
        GeometryReader { geo in
            let leftWidth = geo.size.width * StitchStoreMetrics.drawerLeftFraction
            HStack(spacing: .zero) {
                compactListColumn
                    .frame(width: leftWidth)
                Rectangle()
                    .fill(FlashStyle.stitchHairline(dark: isDark))
                    .frame(width: PageMetrics.dividerWidth)
                detailColumn
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private var compactListColumn: some View {
        ScrollView {
            VStack(spacing: StitchStoreMetrics.gridGap) {
                ForEach(listItems) { entry in
                    let active = entry.id == item.id
                    let shape = RoundedRectangle(cornerRadius: StitchStoreMetrics.cardRadius, style: .continuous)
                    VStack(alignment: .leading, spacing: PanelMetrics.spaceXS) {
                        HStack {
                            Text(entry.title)
                                .font(FlashTextStyle.onboardingCardTitle)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .lineLimit(Self.singleLine)
                            Spacer(minLength: PanelMetrics.spaceXS)
                            Text(
                                entry.isInstalled
                                    ? "Installed" : (entry.accessory.isEmpty ? "Install" : entry.accessory)
                            )
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(
                                entry.isInstalled
                                    ? FlashStyle.stitchGrantedInk(dark: isDark)
                                    : FlashStyle.textSecondary
                            )
                        }
                        Text(entry.subtitle)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(Self.compactDescLines)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .padding(StitchStoreMetrics.drawerCodePad)
                    .background(
                        shape.fill(
                            active
                                ? FlashStyle.stitchPillFill(dark: isDark)
                                : FlashStyle.stitchCardFill(dark: isDark)
                        )
                    )
                    .overlay(
                        shape.strokeBorder(
                            active
                                ? FlashStyle.stitchSelectedBorder(dark: isDark)
                                : FlashStyle.stitchHairline(dark: isDark),
                            lineWidth: PageMetrics.dividerWidth
                        )
                    )
                    .contentShape(shape)
                    .onTapGesture { onSelect(entry) }
                }
            }
            .padding(StitchStoreMetrics.drawerListPad)
            .padding(.bottom, StitchStoreMetrics.bottomClearance)
        }
        .background(FlashStyle.stitchDrawerListBackdrop(dark: isDark))
    }

    private var detailColumn: some View {
        let iconShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.spotlightIconRadius, style: .continuous)
        let pillShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.ctaRadius, style: .continuous)
        let tagShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.chipRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: StitchStoreMetrics.contentPad) {
            HStack(alignment: .top, spacing: StitchStoreMetrics.drawerCodePad) {
                Image(systemName: StoreMarketplaceModel.symbolName(for: item.iconKey))
                    .font(FlashTextStyle.onboardingPermGlyph)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .frame(
                        width: StitchStoreMetrics.spotlightIconSize,
                        height: StitchStoreMetrics.spotlightIconSize
                    )
                    .background(iconShape.fill(FlashStyle.stitchPillFill(dark: isDark)))
                    .overlay(
                        iconShape.strokeBorder(
                            FlashStyle.stitchBorder(dark: isDark),
                            lineWidth: PageMetrics.dividerWidth
                        )
                    )

                VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.textStackGap) {
                    HStack(spacing: PanelMetrics.spaceS) {
                        Text(item.title)
                            .font(FlashTextStyle.onboardingCardTitle)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("flash.store.drawer")
                        Text(item.isNative ? "Built-in" : "Extension")
                            .font(FlashTextStyle.onboardingBadgeMono)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .padding(.horizontal, StitchStoreMetrics.badgePadH)
                            .padding(.vertical, MenuBarPopoverMetrics.textStackGap)
                            .background(tagShape.fill(FlashStyle.stitchKeycapFill(dark: isDark)))
                    }
                    if let byline = lines.first(where: { $0.kind == .byline })?.text {
                        Text(byline)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    } else {
                        Text(item.isNative ? "Built into Flash" : "Flash Store Extension")
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                }

                Spacer(minLength: PanelMetrics.spaceS)

                Button(action: onBack) {
                    Text("\u{2190} Store")
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .padding(.horizontal, StitchStoreMetrics.drawerCodePad)
                        .padding(.vertical, StitchStoreMetrics.ctaPadV)
                        .background(pillShape.fill(FlashStyle.stitchPillFill(dark: isDark)))
                        .overlay(
                            pillShape.strokeBorder(
                                FlashStyle.stitchBorder(dark: isDark),
                                lineWidth: PageMetrics.dividerWidth
                            )
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityIdentifier("flash.store.drawer.back")
            }

            ScrollView {
                VStack(alignment: .leading, spacing: StitchStoreMetrics.cardGap) {
                    ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                        detailLineView(line)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            Rectangle()
                .fill(FlashStyle.stitchHairline(dark: isDark))
                .frame(height: PageMetrics.dividerWidth)

            HStack(spacing: PanelMetrics.spaceS) {
                Button(action: onPrimary) {
                    Text(primaryTitle)
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.stitchPrimaryInk(dark: isDark))
                        .padding(.horizontal, StitchStoreMetrics.ctaPadH)
                        .padding(.vertical, StitchStoreMetrics.ctaPadV)
                        .background(pillShape.fill(FlashStyle.stitchPrimaryFill(dark: isDark)))
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityIdentifier("flash.store.drawer.primary")

                if !item.isNative {
                    Button(action: onAlternate) {
                        Text("View Source")
                            .font(FlashTextStyle.onboardingCaptionMedium)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .padding(.horizontal, StitchStoreMetrics.ctaPadH)
                            .padding(.vertical, StitchStoreMetrics.ctaPadV)
                            .background(pillShape.fill(FlashStyle.stitchPillFill(dark: isDark)))
                            .overlay(
                                pillShape.strokeBorder(
                                    FlashStyle.stitchBorder(dark: isDark),
                                    lineWidth: PageMetrics.dividerWidth
                                )
                            )
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .accessibilityIdentifier("flash.store.drawer.source")
                }

                if item.isInstalled {
                    Button(action: onUninstall) {
                        Text("Uninstall")
                            .font(FlashTextStyle.onboardingCaptionMedium)
                            .foregroundStyle(FlashStyle.stitchDangerHover(dark: isDark))
                            .padding(.horizontal, StitchStoreMetrics.ctaPadH)
                            .padding(.vertical, StitchStoreMetrics.ctaPadV)
                            .background(pillShape.fill(FlashStyle.stitchPillFill(dark: isDark)))
                            .overlay(
                                pillShape.strokeBorder(
                                    FlashStyle.stitchBorder(dark: isDark),
                                    lineWidth: PageMetrics.dividerWidth
                                )
                            )
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .accessibilityIdentifier("flash.store.drawer.uninstall")
                }
            }
        }
        .padding(.horizontal, StitchStoreMetrics.drawerDetailPad)
        .padding(.top, StitchStoreMetrics.drawerDetailPad)
        .padding(.bottom, StitchStoreMetrics.bottomClearance)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(FlashStyle.stitchDrawerDetailBackdrop(dark: isDark))
    }

    @ViewBuilder
    private func detailLineView(_ line: StoreDetailLine) -> some View {
        let chipShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.chipRadius, style: .continuous)
        let codeShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.drawerCodeRadius, style: .continuous)
        switch line.kind {
        case .title, .byline:
            EmptyView()
        case .paragraph:
            Text(line.text)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
        case .heading:
            Text(line.text.uppercased())
                .font(FlashTextStyle.onboardingBadge)
                .tracking(StitchStoreMetrics.eyebrowTracking)
                .foregroundStyle(FlashStyle.textSecondary)
                .padding(.top, PanelMetrics.spaceXS)
        case .item:
            Text(line.text)
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(line.isNew ? FlashStyle.stitchGrantedInk(dark: isDark) : FlashStyle.textPrimary)
                .padding(.horizontal, StitchStoreMetrics.chipPadH)
                .padding(.vertical, StitchStoreMetrics.chipPadV)
                .background(chipShape.fill(FlashStyle.stitchPillFill(dark: isDark)))
                .overlay(
                    chipShape.strokeBorder(
                        FlashStyle.stitchBorder(dark: isDark),
                        lineWidth: PageMetrics.dividerWidth
                    )
                )
        case .itemNone:
            Text(line.text)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
        case .note:
            Text(line.text)
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.textTertiary)
        case .warning:
            Text(line.text)
                .font(FlashTextStyle.onboardingCaptionMedium)
                .foregroundStyle(FlashStyle.stitchDangerHover(dark: isDark))
        case .code:
            ScrollView(.horizontal, showsIndicators: false) {
                Text(line.text)
                    .font(FlashTextStyle.onboardingBadgeMono)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .textSelection(.enabled)
            }
            .padding(StitchStoreMetrics.drawerCodePad)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(codeShape.fill(FlashStyle.onboardingWindowFill(dark: isDark)))
            .overlay(
                codeShape.strokeBorder(
                    FlashStyle.stitchBorder(dark: isDark),
                    lineWidth: PageMetrics.dividerWidth
                )
            )
        case nil:
            EmptyView()
        }
    }

    private var primaryTitle: String {
        if item.accessory == "Removed by the store" {
            return "Remove Plugin"
        }
        if item.accessory == "Update" {
            return "Update Plugin"
        }
        if item.isInstalled {
            return item.isNative ? "Open Settings" : "Open Plugin"
        }
        return item.isNative ? "Install" : "Install Plugin"
    }
}

/// AppKit host view embedding `StoreMarketplaceView` inside `LauncherPanel`.
/// Mounts its SwiftUI `NSHostingView` only while visible so hidden panels pay zero SwiftUI layout cost.
@MainActor
public final class StoreMarketplaceHostView: NSView {
    public let model = StoreMarketplaceModel()
    private var hostingView: NSHostingView<StoreMarketplaceView>?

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

    public override func layout() {
        super.layout()
        if !isHidden, hostingView == nil {
            syncHostingView()
        }
        hostingView?.frame = bounds
    }

    private func syncHostingView() {
        if isHidden {
            hostingView?.removeFromSuperview()
            hostingView = nil
        } else if hostingView == nil {
            let host = NSHostingView(rootView: StoreMarketplaceView(model: model))
            host.frame = bounds
            host.autoresizingMask = [.width, .height]
            addSubview(host)
            hostingView = host
        } else {
            hostingView?.frame = bounds
        }
    }
}
