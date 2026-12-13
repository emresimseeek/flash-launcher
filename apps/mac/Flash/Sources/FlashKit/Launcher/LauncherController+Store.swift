import AppKit
import FlashCore
import Foundation

extension LauncherController {
    /// Wires store marketplace callbacks once when the panel is created.
    func bindStoreMarketplace() {
        let model = content.storeMarketplace.model
        model.onActivateRow = { [weak self] rowIndex, pick in
            guard let self else { return }
            self.session.select(row: rowIndex)
            self.session.activate(pick: pick)
        }
        model.onRequestDetail = { [weak self] item in
            guard let self, let core = self.core else { return [] }
            let itemKey = item.id
            return (try? core.storeDetail(itemKey: itemKey)) ?? []
        }
    }

    /// Moves keyboard selection in the Store Marketplace list (and open drawer) and syncs the
    /// underlying `SearchSession` row so `⌘K` actions and the footer follow along.
    func moveStoreSelection(by delta: Int) -> Bool {
        guard session.scope == .store, content.showsStoreMarketplace else { return false }
        let model = content.storeMarketplace.model
        if let item = model.moveSelection(by: delta) {
            session.select(row: item.rowIndex)
            updateFooter()
        }
        return true
    }

    /// Jumps keyboard selection in the Store Marketplace for PageUp / PageDown / Home / End.
    func jumpStoreSelection(_ key: ListJumpKey, visibleRows: Int) -> Bool {
        guard session.scope == .store, content.showsStoreMarketplace else { return false }
        let model = content.storeMarketplace.model
        let count = model.filteredItems.count
        guard count > 0 else { return true }
        let step = max(1, visibleRows - 1)
        let target: Int
        switch key {
        case .pageUp: target = model.selectedIndex - step
        case .pageDown: target = model.selectedIndex + step
        case .sectionUp: target = 0
        case .sectionDown: target = count - 1
        }
        if let item = model.jumpSelection(to: target) {
            session.select(row: item.rowIndex)
            updateFooter()
        }
        return true
    }

    /// Handles `↩` inside the Store Marketplace: opens the selected extension's detail drawer (or
    /// triggers the primary Install/Open action when the drawer is already open).
    func activateStoreSelection() -> Bool {
        guard session.scope == .store, content.showsStoreMarketplace else { return false }
        let model = content.storeMarketplace.model
        if let open = model.drawerItem {
            model.activate(open, pick: .primary)
            return true
        }
        guard let item = model.selectedItem else { return true }
        session.select(row: item.rowIndex)
        if item.isNotice || item.iconKey == "storeicon:publish" {
            model.activate(item, pick: .primary)
        } else {
            model.openDrawer(for: item)
        }
        updateFooter()
        return true
    }

    /// Closes the Store detail drawer on Escape before leaving the Store scope.
    func dismissStoreDrawerIfOpen() -> Bool {
        guard session.scope == .store, content.showsStoreMarketplace else { return false }
        let model = content.storeMarketplace.model
        guard model.drawerItem != nil else { return false }
        model.closeDrawer()
        return true
    }

    /// Refreshes home safety notices and re-queries any active Store scope when the catalog or
    /// install state updates asynchronously.
    public func storeChanged() {
        homeInputsChanged()
        switch session.scope {
        case .store, .storeSource, .storePublish:
            session.refreshActiveStoreScope()
        default:
            break
        }
    }

    /// Projects the delivered block into the 3-column Store Marketplace Grid or updates the
    /// Store Source monospaced text pane.
    func syncStoreViews(block: RowBlock?) {
        switch session.scope {
        case .store:
            var cards: [StoreCardItem] = []
            if let block {
                cards.reserveCapacity(block.count)
                for idx in 0..<block.count {
                    guard let row = block.row(at: idx) else { continue }
                    let key =
                        (try? core?.rowItemKey(
                            queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(idx)))
                        ?? "store:row.\(idx)"
                    cards.append(
                        StoreCardItem(
                            id: key,
                            rowIndex: idx,
                            title: row.title,
                            subtitle: row.subtitle,
                            iconKey: row.iconKey,
                            accessory: row.accessory,
                            isNotice: row.kind == ResultRow.storeNoticeKind
                        ))
                }
            }
            content.storeMarketplace.model.update(items: cards, query: session.text)
            log.write(.info, "store scope rows=\(cards.count)")
        case .storeSource:
            refreshStoreSourceSelection()
        default:
            break
        }
    }

    /// Loads the selected source file's lines into the monospaced source viewer pane.
    func refreshStoreSourceSelection() {
        guard case .storeSource = session.scope,
            let block = session.block,
            let core
        else {
            content.storeSourcePane.clear()
            return
        }
        let idx = session.selection
        guard idx >= 0, idx < block.count else {
            content.storeSourcePane.clear()
            return
        }
        if let key = try? core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(idx)),
            let lines = try? core.storeDetail(itemKey: key)
        {
            content.storeSourcePane.update(lines: lines)
        } else {
            content.storeSourcePane.clear()
        }
    }

    /// Prompts for a plugin folder via `NSOpenPanel` (directories only), calls
    /// `core.storePublishPrepare` off the main thread, and opens `"store-publish"`.
    func openPublishFolderPanel() {
        guard let core else { return }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.prompt = "Publish"
        panel.begin { [weak self] response in
            guard response == .OK, let folderURL = panel.url else { return }
            DispatchQueue.global(qos: .utility).async { [weak self] in
                let preparedError: (kind: String, message: String)?
                do {
                    try core.storePublishPrepare(folder: folderURL)
                    preparedError = nil
                } catch let error as FlashError {
                    preparedError = ("\(error.kind)", error.message)
                } catch {
                    preparedError = ("unknown", error.localizedDescription)
                }
                DispatchQueue.main.async {
                    guard let self else { return }
                    if let error = preparedError {
                        self.log.write(.info, "store publish prepare failed: \(error.kind)")
                        self.transientMessage = error.message
                        self.showMessage()
                    } else {
                        _ = self.enterScope(named: "store-publish")
                    }
                }
            }
        }
    }
}
