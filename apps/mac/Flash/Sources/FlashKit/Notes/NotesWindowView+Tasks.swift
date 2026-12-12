import FlashCore
import SwiftUI

extension NotesWindowView {
    // MARK: Tasks Tab

    var tasksPane: some View {
        VStack(spacing: 0) {
            taskQuickAddBar
            hairline
            taskFilterBar
            hairline
            taskListBody
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(FlashStyle.bgWindow)
    }

    private var taskQuickAddBar: some View {
        HStack(spacing: NotesMetrics.spaceSmall) {
            HStack(spacing: NotesMetrics.spaceSmall) {
                Image(systemName: "plus")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
                TextField(
                    "Add a task (!high, !med, today, tomorrow, YYYY-MM-DD)…",
                    text: $model.quickAddText
                )
                .textFieldStyle(.plain)
                .font(FlashTextStyle.body)
                .focused($focus, equals: .quickAdd)
                .onSubmit {
                    model.addTaskFromQuickAdd()
                    focus = .quickAdd
                }
                .onKeyPress(.downArrow) {
                    model.selectAdjacentTask(delta: 1)
                    return .handled
                }
                .onKeyPress(.upArrow) {
                    model.selectAdjacentTask(delta: -1)
                    return .handled
                }
                .accessibilityIdentifier("flash.tasks.quick-add")
            }
            .padding(.horizontal, NotesMetrics.spaceMedium)
            .frame(height: NotesMetrics.quickAddHeight)
            .background(
                RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                    .fill(FlashStyle.fillField)
            )
            .overlay(
                RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                    .strokeBorder(
                        focus == .quickAdd ? FlashStyle.strokeControl : FlashStyle.strokeDivider,
                        lineWidth: NotesMetrics.dividerWidth
                    )
            )

            Menu {
                ForEach(FlashTaskPriorityLevel.allCases) { level in
                    Button(level.displayName) {
                        model.quickAddPriority = level
                    }
                }
            } label: {
                Text(model.quickAddPriority == .none ? "Priority" : model.quickAddPriority.displayName)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .accessibilityIdentifier("flash.tasks.quick-add-priority")

            Menu {
                Button("No Due Date") { model.quickAddDueDate = "" }
                Button("Today") { model.quickAddDueDate = model.todayString }
                Button("Tomorrow") { model.quickAddDueDate = model.tomorrowString }
            } label: {
                Text(model.quickAddDueDate.isEmpty ? "Due" : model.quickAddDueDate)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .accessibilityIdentifier("flash.tasks.quick-add-due")

            Button("Add") {
                model.addTaskFromQuickAdd()
                focus = .quickAdd
            }
            .buttonStyle(StitchPrimaryButtonStyle())
            .disabled(model.quickAddText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .accessibilityIdentifier("flash.tasks.quick-add-submit")
        }
        .padding(.horizontal, NotesMetrics.spaceMedium)
        .padding(.vertical, NotesMetrics.spaceSmall)
        .background(FlashStyle.bgElevated)
    }

    private var taskFilterBar: some View {
        HStack(spacing: NotesMetrics.spaceExtraSmall) {
            ForEach(FlashTaskFilter.allCases) { filter in
                let selected = model.taskFilter == filter
                let count = model.taskCount(for: filter)
                Button {
                    model.taskFilter = filter
                } label: {
                    Text("\(filter.title) (\(count))")
                        .font(selected ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption)
                        .foregroundStyle(selected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                        .padding(.horizontal, NotesMetrics.pillPadH)
                        .frame(height: NotesMetrics.pillHeight)
                        .background(
                            RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                                .fill(selected ? FlashStyle.fillSelected : FlashStyle.clear)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                                .strokeBorder(
                                    selected ? FlashStyle.strokeControl : FlashStyle.clear,
                                    lineWidth: NotesMetrics.dividerWidth
                                )
                        )
                        .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityIdentifier("flash.tasks.filter.\(filter.rawValue)")
            }
            Spacer(minLength: 0)
            Button {
                model.setMoveCheckedTasksDown(!model.moveCheckedTasksDown)
            } label: {
                Image(
                    systemName: model.moveCheckedTasksDown
                        ? "arrow.down.to.line.circle.fill" : "arrow.down.to.line.circle"
                )
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(model.moveCheckedTasksDown ? FlashStyle.accentText : FlashStyle.textSecondary)
                .frame(width: NotesMetrics.pillHeight, height: NotesMetrics.pillHeight)
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())
            .help(model.moveCheckedTasksDown ? "Completed tasks stay in All, at the bottom" : "Move Checked Tasks Down")
            .accessibilityLabel("Move Checked Tasks Down")
            .accessibilityValue(model.moveCheckedTasksDown ? "On" : "Off")
            .accessibilityIdentifier("flash.tasks.move-checked-down")
        }
        .padding(.horizontal, NotesMetrics.spaceMedium)
        .padding(.vertical, NotesMetrics.spaceSmall)
    }

    @ViewBuilder
    private var taskListBody: some View {
        if model.filteredTasks.isEmpty {
            VStack(spacing: NotesMetrics.spaceSmall) {
                Spacer(minLength: 0)
                Text("No tasks in \(model.taskFilter.title)")
                    .font(FlashTextStyle.body)
                    .foregroundStyle(FlashStyle.textSecondary)
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                LazyVStack(spacing: NotesMetrics.spaceExtraSmall) {
                    ForEach(model.filteredTasks) { task in
                        taskRow(task)
                    }
                }
                .padding(NotesMetrics.spaceMedium)
            }
        }
    }

    private func taskRow(_ task: FlashTaskItem) -> some View {
        let isFocused = model.focusedTaskID == task.id
        let isHovered = hoveredTaskID == task.id
        return HStack(spacing: NotesMetrics.spaceSmall) {
            Button {
                model.focusedTaskID = task.id
                model.toggleTask(id: task.id)
            } label: {
                Image(systemName: task.isCompleted ? "checkmark.circle.fill" : "circle")
                    .font(FlashTextStyle.body)
                    .foregroundStyle(task.isCompleted ? FlashStyle.statusSuccess : FlashStyle.textSecondary)
                    .frame(width: NotesMetrics.checkboxSize, height: NotesMetrics.checkboxSize)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityLabel(task.isCompleted ? "Reopen Task" : "Complete Task")

            VStack(alignment: .leading, spacing: NotesMetrics.spaceExtraSmall) {
                Text(task.title)
                    .font(FlashTextStyle.body)
                    .strikethrough(task.isCompleted)
                    .foregroundStyle(task.isCompleted ? FlashStyle.textTertiary : FlashStyle.textPrimary)
                    .lineLimit(NotesMetrics.singleLine)
                if !task.notes.isEmpty {
                    Text(task.notes)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(NotesMetrics.singleLine)
                }
            }

            Spacer(minLength: 0)

            if !task.dueDate.isEmpty {
                let overdue = !task.isCompleted && task.dueDate < model.todayString
                Text(task.dueDate == model.todayString ? "Today" : task.dueDate)
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(overdue ? FlashStyle.statusDanger : FlashStyle.textSecondary)
            }

            if task.priority != .none {
                priorityBadge(task.priority)
            }

            if isHovered || isFocused {
                Menu {
                    ForEach(FlashTaskPriorityLevel.allCases) { level in
                        Button("Priority: \(level.displayName)") {
                            model.setTaskPriority(id: task.id, priority: level)
                        }
                    }
                    Divider()
                    Button("Due Today") { model.setTaskDueDate(id: task.id, dueDate: model.todayString) }
                    Button("Due Tomorrow") { model.setTaskDueDate(id: task.id, dueDate: model.tomorrowString) }
                    Button("Clear Due Date") { model.setTaskDueDate(id: task.id, dueDate: "") }
                } label: {
                    Image(systemName: "ellipsis.circle")
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                .menuStyle(.borderlessButton)

                Button {
                    model.deleteTask(id: task.id)
                } label: {
                    Image(systemName: "trash")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Delete Task")
            }
        }
        .padding(.horizontal, NotesMetrics.spaceMedium)
        .frame(minHeight: NotesMetrics.taskRowHeight)
        .background(
            RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                .fill(isFocused ? FlashStyle.fillSelected : (isHovered ? FlashStyle.fillHover : FlashStyle.bgCard))
        )
        .overlay(
            RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                .strokeBorder(
                    isFocused ? FlashStyle.strokeControl : FlashStyle.clear,
                    lineWidth: NotesMetrics.dividerWidth
                )
        )
        .contentShape(Rectangle())
        .onTapGesture {
            model.focusedTaskID = task.id
        }
        .onHover { inside in
            hoveredTaskID = inside ? task.id : (hoveredTaskID == task.id ? nil : hoveredTaskID)
        }
        .accessibilityIdentifier("flash.tasks.row.\(task.id)")
    }

    private func priorityBadge(_ priority: FlashTaskPriorityLevel) -> some View {
        let color: Color
        switch priority {
        case .high: color = FlashStyle.statusDanger
        case .medium: color = FlashStyle.accentText
        case .low, .none: color = FlashStyle.textSecondary
        }
        return Text(priority.displayName)
            .font(FlashTextStyle.badge)
            .foregroundStyle(color)
            .padding(.horizontal, NotesMetrics.spaceSmall)
            .padding(.vertical, NotesMetrics.spaceExtraSmall)
            .background(
                RoundedRectangle(cornerRadius: NotesMetrics.badgeRadius, style: .continuous)
                    .fill(color.opacity(NotesMetrics.badgeOpacity))
            )
    }
}
