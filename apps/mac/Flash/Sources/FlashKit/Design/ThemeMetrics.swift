import CoreGraphics
import Foundation

/// Sizes of the settings and release-notes windows, from the tokens.
public enum SettingsMetrics {
    public static let width: CGFloat = 920
    public static let height: CGFloat = 660
    public static let activationDelay: Duration = .milliseconds(40)
    public static let centerDivisor: CGFloat = 2
    public static let sidebarWidth: CGFloat = 232
    /// Fixed width of the installed-plugins list column in Settings > Plugins master-detail.
    public static let pluginsListWidth: CGFloat = 232
    public static let sidebarIcon: CGFloat = 24
    public static let iconRadius = CGFloat(FlashTokens.Radius.control)
    public static let rowMinHeight = CGFloat(FlashTokens.Settings.rowHeight)
    public static let controlMinWidth = CGFloat(FlashTokens.Settings.controlMinWidth)
    public static let sheetWidth = CGFloat(FlashTokens.Settings.sheetWidth)
    public static let listMinHeight = CGFloat(FlashTokens.Settings.listMinHeight)
    public static let sheetSpacing = CGFloat(FlashTokens.Space.m)
    public static let sheetPadding = CGFloat(FlashTokens.Space.xl)
    /// The page title's inset; the grouped form draws its own.
    public static let titleInset = CGFloat(FlashTokens.Space.xl)
    public static let titleTop = CGFloat(FlashTokens.Space.l)
    public static let notesWidth: CGFloat = 520
    public static let notesHeight: CGFloat = 480
    public static let notesLineSpacing = CGFloat(FlashTokens.Space.s)
    public static let notesBulletGap = CGFloat(FlashTokens.Space.xs)
    public static let notesBlank = CGFloat(FlashTokens.Space.xs)
    public static let notesPadding = CGFloat(FlashTokens.Space.xl)
    public static let editorMinHeight = CGFloat(FlashTokens.Settings.editorMinHeight)
    public static let editorMaxHeight = CGFloat(FlashTokens.Settings.editorMaxHeight)
    public static let onboardingWidth: CGFloat = 460
    public static let onboardingHeight: CGFloat = 250
    public static let reviewWidth: CGFloat = 500
    public static let reviewHeight: CGFloat = 420
    public static let welcomeWidth: CGFloat = 820
    public static let welcomeHeight: CGFloat = 540
    public static let rowSpacing = CGFloat(FlashTokens.Space.s)
    public static let groupSpacing = CGFloat(FlashTokens.Space.l)
    public static let cardRadius: CGFloat = 12
    public static let headerHeight: CGFloat = 44
    public static let trafficLightClearance: CGFloat = 76
    public static let footerHeight: CGFloat = 40
    public static let headerBrandMark: CGFloat = 28
    public static let tabBarPadding: CGFloat = 4
    public static let tabPadH: CGFloat = 12
    public static let tabPadV: CGFloat = 5
    public static let sidebarPadH: CGFloat = 8
    public static let sidebarPadV: CGFloat = 6
    public static let sidebarRowPadH: CGFloat = 10
    public static let sidebarRowPadV: CGFloat = 5
    public static let sidebarRowRadius: CGFloat = 8
    public static let sidebarRowGap: CGFloat = 2
    public static let capsulePad: CGFloat = 4
    public static let capsuleButtonPadH: CGFloat = 14
    public static let capsuleButtonPadV: CGFloat = 5
    public static let capsuleDividerHeight: CGFloat = 16
    public static let capsuleShadowRadius: CGFloat = 12
    public static let capsuleShadowY: CGFloat = 6
    public static let keycapPadH: CGFloat = 6
    public static let keycapPadV: CGFloat = 3
    public static let keycapRadius: CGFloat = 6
    public static let auraWidth: CGFloat = 760
    public static let auraHeight: CGFloat = 220
    public static let auraOffsetY: CGFloat = -110
    public static let auraBlur: CGFloat = 56
    public static let windowPadH: CGFloat = 28
    public static let windowPadV: CGFloat = 20
    public static let generalMaxWidth: CGFloat = 680
    public static let shortcutsMaxWidth: CGFloat = 840
    public static let accountMaxWidth: CGFloat = 780
    public static let advancedMaxWidth: CGFloat = 740
    public static let cardPadH: CGFloat = 16
    public static let cardPadV: CGFloat = 14
    public static let cardCompactPadV: CGFloat = 12
    public static let cardGap: CGFloat = 16
    public static let splitGap: CGFloat = 24
    public static let toggleWidth: CGFloat = 40
    public static let toggleHeight: CGFloat = 24
    public static let toggleKnob: CGFloat = 20
    public static let togglePad: CGFloat = 2
    public static let pillButtonRadius: CGFloat = 8
    public static let pillButtonPadH: CGFloat = 12
    public static let pillButtonPadV: CGFloat = 5
    public static let cardShadowRadius: CGFloat = 6
    public static let cardShadowY: CGFloat = 1
    public static let segmentedPad: CGFloat = 2
    public static let segmentedItemPadH: CGFloat = 10
    public static let segmentedItemPadV: CGFloat = 4
    public static let segmentedItemRadius: CGFloat = 6
    public static let shortcutAliasCol: CGFloat = 96
    public static let shortcutHotkeyCol: CGFloat = 152
    public static let rowIconBox: CGFloat = 24
    public static let sidebarSquircleSize: CGFloat = 22
    public static let sidebarSquircleRadius: CGFloat = 5.5
    public static let moduleIconBox: CGFloat = 40
    public static let moduleIconRadius: CGFloat = 10
    public static let sheetIconBox: CGFloat = 44
    public static let sheetPaddingCompact: CGFloat = 24
    public static let avatarSize: CGFloat = 40
    public static let welcomeMarkSize: CGFloat = 52
    public static let welcomeCardIconSize: CGFloat = 38
    public static let welcomeCardIconRadius: CGFloat = 10
    public static let welcomeCardPadding: CGFloat = 18
    public static let welcomeCardGap: CGFloat = 14
    public static let welcomeStatusDot: CGFloat = 6
    public static let welcomeCornerGlow: CGFloat = 120
    public static let welcomeCornerBlur: CGFloat = 28
    public static let welcomePillPadH: CGFloat = 12
    public static let welcomePillPadV: CGFloat = 5
    public static let welcomeDotSpacing: CGFloat = 8
    public static let welcomeTinyGap: CGFloat = 4
    public static let welcomeSmallGap: CGFloat = 6
    public static let welcomeStripIconSize: CGFloat = 28
    public static let fallbackVersion = "0.1.0"
    public static let raycastToolbarHeight: CGFloat = 62
    public static let raycastTabWidth: CGFloat = 78
    public static let raycastTabHeight: CGFloat = 48
    public static let raycastTabRadius: CGFloat = 8
    public static let raycastTabSpacing: CGFloat = 6
    public static let raycastTabInnerGap: CGFloat = 4
    public static let raycastToolbarPadV: CGFloat = 8
    public static let raycastFooterHeight: CGFloat = 28
    public static let raycastFooterPadH: CGFloat = 24
}

/// Exact pixel metrics matching the four Stitch Onboarding screens (`820 x 540` borderless).
public enum OnboardingMetrics {
    public static let width: CGFloat = 820
    public static let height: CGFloat = 540
    public static let windowCornerRadius: CGFloat = 14
    public static let padH: CGFloat = 32
    public static let padV: CGFloat = 28
    public static let topSpacer: CGFloat = 24
    public static let permTopSpacer: CGFloat = 8
    public static let footerHeight: CGFloat = 40
    public static let beamLineWidth: CGFloat = 1.5
    public static let windowBeamDuration: Double = 7.0
    public static let cardBeamDuration: Double = 5.0
    public static let keycapBeamDuration: Double = 4.5
    public static let breatheDuration: Double = 5.5
    public static let readyAuraDuration: Double = 4.5
    public static let breatheScaleMin: CGFloat = 0.95
    public static let breatheScaleMax: CGFloat = 1.08
    public static let scaleRest: CGFloat = 1.0
    public static let iconBreatheMax: CGFloat = 1.03
    public static let breatheOpacityMin: Double = 0.65
    public static let breatheOpacityMax: Double = 1.0

    // Step 1: Welcome
    public static let heroIconSize: CGFloat = 104
    public static let heroIconBottom: CGFloat = 28
    public static let heroIconShadowRadius: CGFloat = 24
    public static let heroIconShadowY: CGFloat = 16
    public static let heroTitleBottom: CGFloat = 12
    public static let heroTitleTracking: CGFloat = -0.84
    public static let titleTracking: CGFloat = -0.60
    public static let heroSubtitleMaxWidth: CGFloat = 400
    public static let heroAuraWidth: CGFloat = 620
    public static let heroAuraHeight: CGFloat = 440
    public static let heroAuraBlur: CGFloat = 48

    // Step 2: Choose Your Hotkey
    public static let hotkeyAuraWidth: CGFloat = 500
    public static let hotkeyAuraHeight: CGFloat = 220
    public static let hotkeyAuraOffsetY: CGFloat = -96
    public static let hotkeyHeaderBottom: CGFloat = 32
    public static let hotkeyCardWidth: CGFloat = 300
    public static let hotkeyCardGap: CGFloat = 20
    public static let hotkeyCardPadding: CGFloat = 20
    public static let hotkeyCardInnerGap: CGFloat = 16
    public static let hotkeyCardRadius: CGFloat = 14
    public static let hotkeyStagePadV: CGFloat = 20
    public static let hotkeyStageRadius: CGFloat = 12
    public static let hotkeyKeyHeight: CGFloat = 48
    public static let hotkeyModMinWidth: CGFloat = 52
    public static let hotkeySpaceMinWidth: CGFloat = 108
    public static let hotkeyKeyPadH: CGFloat = 16
    public static let hotkeySpacePadH: CGFloat = 24
    public static let hotkeyKeyGap: CGFloat = 12
    public static let hotkeyKeyRadius: CGFloat = 12
    public static let hotkeyCardShadowRadius: CGFloat = 16
    public static let hotkeyCardShadowY: CGFloat = 12
    public static let hotkeyBelowCardsGap: CGFloat = 24
    public static let badgePadH: CGFloat = 10
    public static let badgePadV: CGFloat = 3

    // Step 3: Optional Permissions
    public static let permAuraWidth: CGFloat = 640
    public static let permAuraHeight: CGFloat = 300
    public static let permHeaderBottom: CGFloat = 20
    public static let permGridMaxWidth: CGFloat = 716
    public static let permCardGap: CGFloat = 14
    public static let permCardPadding: CGFloat = 18
    public static let permCardRadius: CGFloat = 14
    public static let permCardContentGap: CGFloat = 12
    public static let permCardMinHeight: CGFloat = 208
    public static let permIconSize: CGFloat = 38
    public static let permIconRadius: CGFloat = 11
    public static let permCornerGlowSize: CGFloat = 144
    public static let permCornerGlowOffset: CGFloat = -40
    public static let permCornerGlowBlur: CGFloat = 28
    public static let permFooterTopPad: CGFloat = 10
    public static let permFooterHeight: CGFloat = 36
    public static let permAllowHeight: CGFloat = 28
    public static let permAllowPadH: CGFloat = 12
    public static let permBelowCardsGap: CGFloat = 14
    public static let permGuidanceRadius: CGFloat = 10
    public static let permGuidancePadH: CGFloat = 14
    public static let permGuidancePadV: CGFloat = 10
    public static let permGuidanceGap: CGFloat = 10
    public static let permGuidanceMinHeight: CGFloat = 42
    public static let permCountPillPadH: CGFloat = 9
    public static let permCountPillPadV: CGFloat = 3
    public static let closeButtonSize: CGFloat = 26
    public static let closeButtonInset: CGFloat = 14
    public static let stepTransitionSeconds: Double = 0.18

    // Step 4: Press Your Hotkey
    public static let readyAuraWidth: CGFloat = 320
    public static let readyAuraHeight: CGFloat = 144
    public static let readyAuraBlur: CGFloat = 32
    public static let readyKeyHeight: CGFloat = 56
    public static let readyModMinWidth: CGFloat = 60
    public static let readySpaceMinWidth: CGFloat = 152
    public static let readySpacePadH: CGFloat = 32
    public static let readyKeyGap: CGFloat = 12
    public static let readyKeyBottom: CGFloat = 32
    public static let readyTitleBottom: CGFloat = 10
    public static let readySubtitleMaxWidth: CGFloat = 420
    public static let readyKeyShadowRadius: CGFloat = 16
    public static let readyKeyShadowY: CGFloat = 12

    // Bottom Chrome
    public static let dotSize: CGFloat = 6
    public static let dotGap: CGFloat = 8
    public static let capsulePad: CGFloat = 4
    public static let capsulePrimaryPadH: CGFloat = 16
    public static let capsuleSecondaryPadH: CGFloat = 12
    public static let capsuleButtonPadV: CGFloat = 6
    public static let capsuleButtonGap: CGFloat = 8
    public static let capsuleSecondaryGap: CGFloat = 6
    public static let capsuleDividerHeight: CGFloat = 16
    public static let capsuleKeycapPadH: CGFloat = 6
    public static let capsuleKeycapPadV: CGFloat = 2
    public static let capsuleKeycapRadius: CGFloat = 6
    public static let capsuleShadowRadius: CGFloat = 14
    public static let capsuleShadowY: CGFloat = 8
    public static let bevelOffsetY: CGFloat = 3
    public static let linkPadH: CGFloat = 14
    public static let linkPadV: CGFloat = 6
    public static let tinyGap: CGFloat = 4
    public static let smallGap: CGFloat = 6
    public static let titleSubGap: CGFloat = 8
}

/// Physics and timing constants for the Onboarding completion celebration confetti burst.
public enum ConfettiMetrics {
    public static let burstSeconds: Double = 0.36
    public static let cleanupSeconds: Double = 3.8
    public static let fadeDuration: Double = 0.6
    public static let fadeDelay: Double = 3.0
    public static let leftOriginXFraction: CGFloat = 0.0
    public static let rightOriginXFraction: CGFloat = 1.0
    public static let originYFraction: CGFloat = 0.0
    public static let emitterWidth: CGFloat = 24
    public static let emitterHeight: CGFloat = 24
    public static let birthRate: Float = 240
    public static let lifetime: Float = 3.4
    public static let lifetimeRange: Float = 0.7
    public static let velocity: CGFloat = 1480
    public static let velocityRange: CGFloat = 420
    public static let leftAngle: CGFloat = .pi * 0.34
    public static let rightAngle: CGFloat = .pi * 0.66
    public static let emissionRange: CGFloat = .pi * 0.22
    public static let gravityY: CGFloat = -680
    public static let spin: CGFloat = 4.6
    public static let spinRange: CGFloat = 5.4
    public static let scale: CGFloat = 1.0
    public static let scaleRange: CGFloat = 0.4
    public static let alphaSpeed: Float = -0.22
    public static let ribbonWidth: CGFloat = 14
    public static let ribbonHeight: CGFloat = 7
    public static let ribbonRadius: CGFloat = 2
    public static let squareSide: CGFloat = 9
}

/// Token-backed metrics for the launcher panel's border beam, atmospheric sheen, row tiles, scrim, and floating action capsule.
public enum PanelChromeMetrics {
    public static let sheenHeight: CGFloat = 130
    public static let sheenStartPoint = CGPoint(x: 0.5, y: 0.0)
    public static let sheenEndPoint = CGPoint(x: 1.0, y: 1.0)
    public static let sheenLocations: [NSNumber] = [0.0, 1.0]
    public static let beamWidth: CGFloat = 1.5
    public static let beamInset: CGFloat = 0.75
    public static let beamDuration: CFTimeInterval = 7.0
    public static let beamLocations: [NSNumber] = [0.0, 0.667, 0.806, 0.917, 1.0]
    public static let beamStaticAngle: CGFloat = -.pi * 0.22
    public static let beamFullTurn: CGFloat = -.pi * 2
    public static let beamStartPoint = CGPoint(x: 0.5, y: 0.5)
    public static let beamEndPoint = CGPoint(x: 0.5, y: 0.0)
    public static let bottomScrimHeight: CGFloat = 68
    /// The bottom fade mask runs from the top of a surface to its bottom; a layer's unit space
    /// runs bottom-up unless its geometry is flipped.
    public static func bottomFadeStart(flipped: Bool) -> CGPoint { CGPoint(x: 0.5, y: flipped ? 0 : 1) }
    public static func bottomFadeEnd(flipped: Bool) -> CGPoint { CGPoint(x: 0.5, y: flipped ? 1 : 0) }
    public static let listBottomInset: CGFloat = 52
    public static let capsulePadH = CGFloat(FlashTokens.Space.xs)
    public static let capsulePadV: CGFloat = 5
    public static let capsuleInsetRight: CGFloat = 8
    public static let capsuleInsetBottom: CGFloat = 8
    public static let capsuleHeight = CGFloat(FlashTokens.Launcher.footerButtonHeight) + capsulePadV * 2
    public static let capsuleCornerRadius = capsuleHeight / 2
    public static let capsuleShadowRadius: CGFloat = 10
    public static let capsuleShadowOffsetY: CGFloat = -2
    public static let capsuleShadowOpacity: Float = 0.35
    /// The floating footer zone: the capsule and its bottom inset, over the scrolling rows.
    public static let floatingFooterHeight = capsuleHeight + capsuleInsetBottom * 2
    /// The hairline under the search row stays delicate over the glass (Raycast v2 barely draws one).
    public static let searchDividerOpacity: Float = 0.6
    public static let rowHeight = CGFloat(FlashTokens.Launcher.rowHeight)
    public static let rowVerticalInset: CGFloat = 0
    public static let rowIconTileSize: CGFloat = 26
    public static let rowIconTileRadius: CGFloat = 6.5
    public static let rowTemplateGlyphSize: CGFloat = 14.5
    public static let rowAppIconSize: CGFloat = 26
    public static let menuBarGlyphSize: CGFloat = 16
    public static let rowTextGap: CGFloat = 12
    public static let rowSubtitleGap: CGFloat = 12
    public static let keycapPaddingH: CGFloat = 5
    public static let actionsWidth: CGFloat = 340
    public static let actionsIconSize: CGFloat = 15
    public static let actionsIconGap: CGFloat = 9
    public static let actionsFilterIconSize: CGFloat = 13
    public static let actionsFilterIconGap: CGFloat = 8
    public static let actionsRowRadius = CGFloat(FlashTokens.Radius.control)
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
    public static let nightlyEdgeHeight: CGFloat = 1.5
    public static let nightlyEdgeStartPoint = CGPoint(x: 0.0, y: 0.5)
    public static let nightlyEdgeEndPoint = CGPoint(x: 1.0, y: 0.5)
    public static let nightlyEdgeLocations: [NSNumber] = [0.0, 0.16, 0.5, 0.84, 1.0]
    public static let nightlyPillHeight: CGFloat = 20
    public static let nightlyPillPadH: CGFloat = 8
    public static let nightlyDotSize: CGFloat = 6
    public static let nightlyPillGap: CGFloat = 5
    public static let menuBarBadgeDotSize: CGFloat = 4.5
    public static let menuBarBadgeInset: CGFloat = 0.5
}

/// Token-backed metrics for the Clipboard History split-pane list and live preview card.
public enum ClipboardPreviewMetrics {
    public static let listWidth: CGFloat = 270
    public static let studioListRatio: CGFloat = 0.37
    public static let studioMaxListWidth: CGFloat = 350
    public static let paneInsetTop: CGFloat = 12
    public static let paneInsetH: CGFloat = 14
    public static let paneInsetBottom: CGFloat = 12
    public static let cardPadding: CGFloat = 16
    public static let cardRadius = CGFloat(FlashTokens.Radius.popover)
    public static let footerTopGap: CGFloat = 10
    public static let footerInnerTop: CGFloat = 10
    public static let footerHeight: CGFloat = 16
    public static let footerMetaGap: CGFloat = 10
    public static let infoRowHeight: CGFloat = 22
    public static let infoHeaderGap: CGFloat = 6
    public static let infoRowGap: CGFloat = 2
    public static let infoIconSize: CGFloat = 14
    public static let infoIconGap: CGFloat = 6
    public static let infoLabelWidth: CGFloat = 96
    public static let linkPillHeight: CGFloat = 24
    public static let linkPillPadH: CGFloat = 9
    public static let linkPillRadius: CGFloat = 7
    public static let linkPillGap: CGFloat = 10
    public static let swatchHeight: CGFloat = 112
    public static let swatchRadius: CGFloat = 10
    public static let swatchGap: CGFloat = 14
    public static let imageRadius: CGFloat = 8
    public static let lineHeightMultiple: CGFloat = 1.5
    public static let stackedGap: CGFloat = 2
    public static let maxPreviewCharacters = 16_384
    public static let maxCacheEntries = 32
    public static let halfDivisor: CGFloat = 2
}

/// Sizes for plugin pages, grids, agendas, and forms, from the tokens.
public enum PageMetrics {
    public static let blockGap = CGFloat(FlashTokens.Page.blockGap)
    public static let listIndent = CGFloat(FlashTokens.Page.listIndent)
    public static let quoteBarWidth = CGFloat(FlashTokens.Page.quoteBarWidth)
    public static let metaLabelWidth = CGFloat(FlashTokens.Page.metaLabelWidth)
    public static let gridGap = CGFloat(FlashTokens.Grid.gap)
    public static let gridTitleHeight = CGFloat(FlashTokens.Grid.titleHeight)
    public static let gridInset = CGFloat(FlashTokens.Grid.inset)
    public static let agendaTimeWidth = CGFloat(FlashTokens.Agenda.timeWidth)
    public static let formLabelWidth = CGFloat(FlashTokens.Form.labelWidth)
    public static let formFieldGap = CGFloat(FlashTokens.Form.fieldGap)
    public static let formTextAreaHeight = CGFloat(FlashTokens.Form.textAreaHeight)
    public static let formTokenHeight = CGFloat(FlashTokens.Form.tokenHeight)
    public static let formSuggestionRows = Int(FlashTokens.Form.suggestionRows)
    public static let spaceSmall = CGFloat(FlashTokens.Space.s)
    public static let spaceExtraSmall = CGFloat(FlashTokens.Space.xs)
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
}

/// Sizes for the Notion Calendar-style day and week window, from the tokens.
public enum CalendarMetrics {
    public static let windowWidth = CGFloat(FlashTokens.Calendar.windowWidth)
    public static let windowHeight = CGFloat(FlashTokens.Calendar.windowHeight)
    public static let sidebarWidth = CGFloat(FlashTokens.Calendar.sidebarWidth)
    public static let toolbarHeight = CGFloat(FlashTokens.Calendar.toolbarHeight)
    public static let dayHeaderHeight = CGFloat(FlashTokens.Calendar.dayHeaderHeight)
    public static let timeColumnWidth = CGFloat(FlashTokens.Calendar.timeColumnWidth)
    public static let hourHeight = CGFloat(FlashTokens.Calendar.hourHeight)
    public static let allDayHeight = CGFloat(FlashTokens.Calendar.allDayHeight)
    public static let dotSize = CGFloat(FlashTokens.Calendar.dotSize)
    public static let nowLineHeight = CGFloat(FlashTokens.Calendar.nowLineHeight)
    public static let minEventHeight = CGFloat(FlashTokens.Calendar.minEventHeight)
    public static let popoverWidth = CGFloat(FlashTokens.Calendar.popoverWidth)
    public static let eventRadius = CGFloat(FlashTokens.Calendar.eventRadius)
    public static let spaceExtraSmall = CGFloat(FlashTokens.Space.xs)
    public static let spaceSmall = CGFloat(FlashTokens.Space.s)
    public static let spaceMedium = CGFloat(FlashTokens.Space.m)
    public static let spaceLarge = CGFloat(FlashTokens.Space.l)
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    public static let eventFillOpacity = 0.16
    public static let eventHoverFillOpacity = 0.23
    public static let eventSelectedFillOpacity = 0.30
    public static let eventStrokeOpacity = 0.40
    public static let eventSelectedStrokeOpacity = 0.90
    public static let halfHourDividerOpacity = 0.32
    public static let todayColumnTintOpacity = 0.045
    public static let activeWeekBandOpacity = 0.075
    public static let hoverFillOpacity = 0.08
    public static let badgeFillOpacity = 0.14
    public static let rsvpSelectedFillOpacity = 0.22
    public static let accentBarWidth = CGFloat(FlashTokens.Page.quoteBarWidth)
    public static let accentBarInset: CGFloat = 3
    public static let minDisplayDurationMinutes: Double = 20
    public static let minutesPerHour: Double = 60
    public static let compactEventMaxMinutes: Double = 38
    public static let tallEventMinMinutes: Double = 70
    public static let secondaryTimeColumnWidth = CGFloat(FlashTokens.Calendar.timeColumnWidth)
    public static let searchFieldWidth: CGFloat = 192
    public static let miniMonthCellSize: CGFloat = 24
    public static let miniMonthDotSize: CGFloat = 3.5
    public static let miniMonthRowSpacing: CGFloat = 2
    public static let miniMonthBandRadius: CGFloat = 6
    public static let dragHandleHeight: CGFloat = 8
    public static let resizeGripWidth: CGFloat = 22
    public static let resizeGripHeight: CGFloat = 3
    public static let resizeGripOpacity = 0.55
    public static let dragGhostFillOpacity = 0.24
    public static let dragGhostStrokeOpacity = 0.85
    public static let menuBarPopoverWidth: CGFloat = 328
    public static let menuBarPopoverMaxListHeight: CGFloat = 260
    public static let menuBarHeroCornerRadius: CGFloat = 10
    public static let nowDotSize: CGFloat = 7
    public static let nowDotHalfSize: CGFloat = 3.5
    public static let nowBadgeHeight: CGFloat = 16
    public static let nowBadgeRadius: CGFloat = 4
    public static let nowBadgePadH: CGFloat = 4
    public static let hourLabelOffsetY: CGFloat = -7
    public static let createDragMinDistance: CGFloat = 6
    public static let resizeDragMinDistance: CGFloat = 4
    public static let checkboxSize: CGFloat = 13
    public static let checkboxRadius: CGFloat = 3.5
    public static let toolbarControlHeight: CGFloat = 28
    public static let toolbarIconSize: CGFloat = 28
    public static let toolbarDividerHeight: CGFloat = 14
    public static let segmentedPad: CGFloat = 2
    public static let segmentedItemPadH: CGFloat = 10
    public static let segmentedItemPadV: CGFloat = 4
    public static let segmentedItemRadius: CGFloat = 6
    public static let inspectorCardRadius: CGFloat = 10
    public static let inspectorCardPad: CGFloat = 12
    public static let inspectorBadgePadH: CGFloat = 8
    public static let inspectorBadgePadV: CGFloat = 3
    public static let todayIndicatorHeight: CGFloat = 2
    public static let dayNumberPillSize: CGFloat = 24
    public static let closeButtonSize: CGFloat = 24
}

/// Sizes for the Clean Keyboard floating lock overlay, from the tokens.
public enum CleanKeyboardMetrics {
    public static let width = CGFloat(FlashTokens.CleanKeyboard.width)
    public static let padding = CGFloat(FlashTokens.CleanKeyboard.padding)
    public static let gap = CGFloat(FlashTokens.CleanKeyboard.gap)
    public static let radius = CGFloat(FlashTokens.CleanKeyboard.radius)
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
}

/// Sizes for the floating Markdown Notes and Flash Tasks window, from the tokens.
public enum NotesMetrics {
    public static let windowWidth: CGFloat = 860
    public static let windowHeight: CGFloat = 580
    public static let sidebarWidth: CGFloat = 244
    public static let toolbarHeight: CGFloat = 46
    public static let footerHeight: CGFloat = 32
    public static let editorPadding: CGFloat = 24
    public static let editorMaxWidth: CGFloat = 680
    public static let taskRowHeight = CGFloat(FlashTokens.Notes.taskRowHeight)
    public static let quickAddHeight: CGFloat = 36
    public static let searchFieldHeight: CGFloat = 30
    public static let badgeRadius = CGFloat(FlashTokens.Notes.badgeRadius)
    public static let checkboxSize = CGFloat(FlashTokens.Notes.checkboxSize)
    public static let spaceExtraSmall = CGFloat(FlashTokens.Space.xs)
    public static let spaceSmall = CGFloat(FlashTokens.Space.s)
    public static let spaceMedium = CGFloat(FlashTokens.Space.m)
    public static let spaceLarge = CGFloat(FlashTokens.Space.l)
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
    public static let pillRadius: CGFloat = 7
    public static let pillHeight: CGFloat = 26
    public static let pillPadH: CGFloat = 10
    public static let statusDotSize: CGFloat = 6
    public static let badgeOpacity = 0.16
    public static let singleLine = 1
}
