import AppKit
import FlashCore
import SwiftUI

/// Raycast v2 in-launcher Store: a quiet `All Extensions` header with an `All Categories` menu,
/// then a dense vertical list (icon, title over a muted one-line description, install status and
/// type on the right) with the launcher's whisper selection pill. Click or Enter opens the
/// detail drawer.
public struct StoreMarketplaceView: View {
    @Bindable var model: StoreMarketplaceModel
    @Environment(\.colorScheme) private var colorScheme

    public init(model: StoreMarketplaceModel) {
        self.model = model
    }

    private var isDark: Bool {
        FlashThemeStore.shared.theme.isDark(appearanceIsDark: colorScheme == .dark)
    }

    public var body: some View {
        rootContent.flashThemed()
    }

    /// The view itself; `body` adds the active theme (`FlashThemedRoot`).
    @ViewBuilder private var rootContent: some View {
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
                VStack(alignment: .leading, spacing: .zero) {
                    listHeader
                    ScrollViewReader { proxy in
                        ScrollView(showsIndicators: false) {
                            LazyVStack(spacing: .zero) {
                                if model.filteredItems.isEmpty {
                                    emptyState
                                } else {
                                    ForEach(Array(model.filteredItems.enumerated()), id: \.element.id) { idx, item in
                                        StoreListRowView(
                                            item: item,
                                            isSelected: idx == model.selectedIndex,
                                            isDark: isDark,
                                            onOpen: {
                                                model.selectedIndex = idx
                                                model.openDrawer(for: item)
                                            }
                                        )
                                        .id(item.id)
                                    }
                                }
                            }
                            .padding(.horizontal, StitchStoreMetrics.listRowInsetH)
                            .padding(.bottom, StitchStoreMetrics.listBottomClearance)
                        }
                        .onChange(of: model.selectedIndex) { _, index in
                            let items = model.filteredItems
                            guard items.indices.contains(index) else { return }
                            proxy.scrollTo(items[index].id)
                        }
                    }
                }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.store.marketplace")
    }

    /// Raycast's Title Case section label; the category menu sits in the search row (`StoreCategoryMenu`).
    private var listHeader: some View {
        HStack(spacing: StitchStoreMetrics.listMenuGap) {
            Text(model.selectedCategory == .all ? "All Extensions" : model.selectedCategory.rawValue)
                .font(FlashTextStyle.storeSection)
                .foregroundStyle(FlashStyle.textSecondary)
            Spacer(minLength: PanelMetrics.spaceS)
        }
        .padding(.horizontal, StitchStoreMetrics.listHeaderPadH)
        .padding(.top, StitchStoreMetrics.listHeaderTop)
        .frame(height: StitchStoreMetrics.listHeaderHeight)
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

/// One Raycast v2 Store row: 22 pt squircle icon, title over a muted one-line description, then the
/// install status (icon + word) and the plugin type on the right.
private struct StoreListRowView: View {
    let item: StoreCardItem
    let isSelected: Bool
    let isDark: Bool
    let onOpen: () -> Void
    @State private var isHovered = false

    private static let singleLine = 1

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: StitchStoreMetrics.listRowRadius, style: .continuous)
        HStack(spacing: StitchStoreMetrics.listIconGap) {
            StoreItemIconView(
                item: item, isSelected: isSelected, isDark: isDark, size: StitchStoreMetrics.listIconSize,
                radius: StitchStoreMetrics.listIconRadius)
            VStack(alignment: .leading, spacing: StitchStoreMetrics.listTextGap) {
                Text(item.title)
                    .font(FlashTextStyle.storeTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(Self.singleLine)
                Text(item.subtitle)
                    .font(FlashTextStyle.storeTitle)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(Self.singleLine)
                    .truncationMode(.tail)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: StitchStoreMetrics.listTrailingGap) {
                HStack(spacing: StitchStoreMetrics.listStatusIconGap) {
                    Image(systemName: statusSymbol)
                        .font(FlashTextStyle.storeTitle)
                        .foregroundStyle(statusTint)
                    Text(statusLabel)
                        .font(FlashTextStyle.storeTitle)
                        .foregroundStyle(item.isInstalled ? FlashStyle.textSecondary : FlashStyle.textPrimary)
                }
                Text(item.isNative ? "Built-in" : "Extension")
                    .font(FlashTextStyle.storeTitle)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            .lineLimit(Self.singleLine)
            .fixedSize()
        }
        .padding(.horizontal, StitchStoreMetrics.listRowPadH)
        .frame(height: StitchStoreMetrics.listRowHeight)
        .background(
            shape.fill(
                isSelected
                    ? FlashStyle.raycastRowSelectedFill(dark: isDark)
                    : (isHovered ? FlashStyle.raycastRowHoverFill(dark: isDark) : FlashStyle.clear))
        )
        .contentShape(shape)
        .onHover { isHovered = $0 }
        .onTapGesture(perform: onOpen)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { onOpen() }
        .accessibilityIdentifier("flash.store.card.\(item.id)")
    }

    private var statusLabel: String {
        if !item.accessory.isEmpty {
            return item.accessory
        }
        return item.isNotice ? "" : "Install"
    }

    private var statusSymbol: String {
        if item.accessory == "Update" { return "arrow.triangle.2.circlepath" }
        return item.isInstalled ? "checkmark.circle.fill" : "arrow.down.circle"
    }

    private var statusTint: Color {
        if item.accessory == "Update" { return FlashStyle.accentText }
        return item.isInstalled ? FlashStyle.stitchGrantedInk(dark: isDark) : FlashStyle.textSecondary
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
                            FlashStyle.stitchStoreSurfaceFill(dark: isDark, selected: active, hovered: false)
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
        let pillShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.ctaRadius, style: .continuous)
        let tagShape = RoundedRectangle(cornerRadius: StitchStoreMetrics.chipRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: StitchStoreMetrics.contentPad) {
            HStack(alignment: .top, spacing: StitchStoreMetrics.drawerCodePad) {
                StoreItemIconView(
                    item: item, isSelected: true, isDark: isDark,
                    size: StitchStoreMetrics.spotlightIconSize,
                    radius: StitchStoreMetrics.spotlightIconRadius)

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
    /// The `All Categories` menu, which the launcher mounts at the right of its search row.
    public private(set) lazy var categoryMenu: NSView = NSHostingView(rootView: StoreCategoryMenu(model: model))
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
            wantsLayer = true
            layer?.backgroundColor = FlashColor.clearCGColor
            let host = NSHostingView(rootView: StoreMarketplaceView(model: model))
            host.wantsLayer = true
            host.layer?.backgroundColor = FlashColor.clearCGColor
            host.frame = bounds
            host.autoresizingMask = [.width, .height]
            addSubview(host)
            hostingView = host
        } else {
            hostingView?.frame = bounds
        }
    }
}

private struct StoreItemIconView: View {
    let item: StoreCardItem
    let isSelected: Bool
    let isDark: Bool
    let size: CGFloat
    let radius: CGFloat

    var body: some View {
        if let image = StoreMarketplaceModel.cachedIconImage(for: item.iconKey) {
            let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
            Image(nsImage: image)
                .resizable()
                .scaledToFit()
                .padding(PanelMetrics.spaceXS)
                .frame(width: size, height: size)
                .background(
                    shape.fill(
                        FlashStyle.stitchStoreSurfaceFill(dark: isDark, selected: isSelected, hovered: false)
                    )
                )
                .overlay(
                    shape.strokeBorder(
                        FlashStyle.stitchHairline(dark: isDark),
                        lineWidth: PageMetrics.dividerWidth
                    )
                )
        } else {
            RaycastSquircleIcon(
                systemName: StoreMarketplaceModel.symbolName(for: item.iconKey, itemID: item.id),
                tone: .forStoreItem(
                    iconKey: item.iconKey, itemID: item.id, title: item.title, isNotice: item.isNotice),
                size: size,
                cornerRadius: radius
            )
        }
    }
}

/// Raycast's Store search-row menu: a list glyph, the category name and a chevron.
struct StoreCategoryMenu: View {
    @Bindable var model: StoreMarketplaceModel

    private var title: String {
        model.selectedCategory == .all ? "All Categories" : model.selectedCategory.rawValue
    }

    var body: some View {
        Menu {
            ForEach(StoreCategory.allCases) { category in
                Button(category == .all ? "All Categories" : category.rawValue) {
                    model.selectedCategory = category
                }
                .accessibilityIdentifier("flash.store.cat.\(category.rawValue.lowercased())")
            }
        } label: {
            HStack(spacing: StitchStoreMetrics.listMenuGap) {
                Image(systemName: "list.bullet.rectangle")
                    .font(FlashTextStyle.storeTitle)
                Text(title)
                    .font(FlashTextStyle.storeTitle)
            }
            .foregroundStyle(FlashStyle.textSecondary)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.visible)
        .fixedSize()
        .accessibilityIdentifier("flash.store.categories")
        .flashThemed()
    }
}
