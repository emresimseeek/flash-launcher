import SwiftUI

/// Root 3-pane standalone desktop workspace for **Flash Sparks**.
struct SparksWindowView: View {
    @Bindable var model: SparksWorkspaceModel

    var body: some View {
        ZStack {
            FlashStyle.bgWindow
                .ignoresSafeArea()
                .allowsHitTesting(false)

            HStack(spacing: 0) {
                SparksSidebarView(model: model)
                    .frame(width: SparksMetrics.sidebarWidth)
                Rectangle()
                    .fill(FlashStyle.strokeDivider)
                    .frame(width: SparksMetrics.dividerWidth)
                    .ignoresSafeArea()

                centerPane
                    .frame(maxWidth: .infinity, maxHeight: .infinity)

                if model.isInspectorVisible && model.sidebarTab == .threads {
                    Rectangle()
                        .fill(FlashStyle.strokeDivider)
                        .frame(width: SparksMetrics.dividerWidth)
                        .ignoresSafeArea()
                    SparksInspectorView(model: model)
                        .frame(width: SparksMetrics.inspectorWidth)
                }
            }
            .ignoresSafeArea()
        }
        .scrollEdgeEffectHidden()
        .foregroundStyle(FlashStyle.textPrimary)
        .sheet(isPresented: $model.showingCreatePrSheet) {
            SparksCreatePrSheet(model: model)
        }
        .sheet(isPresented: $model.showingMultiReviewSheet) {
            SparksMultiReviewSheet(model: model)
        }
        .sheet(isPresented: $model.showingNewAutomationSheet) {
            SparksNewAutomationSheet(model: model)
        }
        .sheet(isPresented: $model.showingMachinesSheet) {
            SparksMachinesSheet(model: model)
        }
        .sheet(isPresented: $model.showingHandoffSheet) {
            SparksHandoffSheet(model: model)
        }
        .accessibilityIdentifier("flash.sparks.workspace")
    }

    @ViewBuilder
    private var centerPane: some View {
        switch model.sidebarTab {
        case .threads:
            SparksStreamView(model: model)
        case .mcp:
            SparksProjectMcpView(model: model)
        case .automations:
            SparksAutomationsView(model: model)
        case .skills:
            SparksSkillsView(model: model)
        }
    }
}
