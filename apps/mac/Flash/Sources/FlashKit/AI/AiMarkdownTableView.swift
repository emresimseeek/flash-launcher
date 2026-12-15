import SwiftUI

/// Renders a GFM Markdown table inside a horizontally scrollable, token-styled bordered card
/// with shaded headers, subtle alternating row stripes, and column alignments.
struct AiMarkdownTableView: View, Equatable {
    let headers: [String]
    let alignments: [AiTableAlignment]
    let rows: [[String]]
    let isDark: Bool

    nonisolated static func == (lhs: AiMarkdownTableView, rhs: AiMarkdownTableView) -> Bool {
        lhs.headers == rhs.headers && lhs.alignments == rhs.alignments && lhs.rows == rhs.rows
            && lhs.isDark == rhs.isDark
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.tableBorderRadius, style: .continuous)
        ScrollView(.horizontal, showsIndicators: false) {
            Grid(alignment: .leading, horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    ForEach(Array(headers.enumerated()), id: \.offset) { col, header in
                        tableCell(
                            text: header,
                            alignment: alignment(for: col),
                            isHeader: true
                        )
                    }
                }
                .background(AiMetrics.tableHeaderFill(dark: isDark))

                ForEach(Array(rows.enumerated()), id: \.offset) { rowIndex, row in
                    Rectangle()
                        .fill(FlashStyle.strokeDivider)
                        .frame(height: AiMetrics.dividerWidth)
                        .gridCellUnsizedAxes(.horizontal)

                    GridRow {
                        ForEach(Array(row.enumerated()), id: \.offset) { col, value in
                            tableCell(
                                text: value,
                                alignment: alignment(for: col),
                                isHeader: false
                            )
                        }
                    }
                    .background(rowIndex % 2 == 1 ? AiMetrics.tableStripeFill(dark: isDark) : FlashStyle.clear)
                }
            }
        }
        .background(shape.fill(AiMetrics.codeCardFill(dark: isDark)))
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
    }

    private func alignment(for column: Int) -> AiTableAlignment {
        alignments.indices.contains(column) ? alignments[column] : .leading
    }

    private func tableCell(text: String, alignment: AiTableAlignment, isHeader: Bool) -> some View {
        Text(AiMarkdownParser.inlineAttributed(text, dark: isDark))
            .font(isHeader ? FlashTextStyle.captionMedium : FlashTextStyle.body)
            .foregroundStyle(FlashStyle.textPrimary)
            .multilineTextAlignment(textAlignment(for: alignment))
            .frame(
                minWidth: AiMetrics.tableMinColumnWidth,
                maxWidth: AiMetrics.tableMaxColumnWidth,
                alignment: alignment.frameAlignment
            )
            .padding(.horizontal, AiMetrics.tableCellPadH)
            .padding(.vertical, AiMetrics.tableCellPadV)
    }

    private func textAlignment(for alignment: AiTableAlignment) -> TextAlignment {
        switch alignment {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }
}
