import AppKit
import FlashCore
import UniformTypeIdentifiers

extension AppDelegate {
    /// Wires `text-1` callbacks between `ActionExecutor`, `LauncherController`, and Settings.
    func wireTextTools(executor: ActionExecutor, controller: LauncherController) {
        let dateWords = DateWordsProvider()
        executor.onOpenQuicklink = { [weak self, weak executor, weak controller] id, inlineArg, alternate, origin in
            guard let self, let executor, let core = self.core else { return }
            let stripValues =
                controller?.argumentStripView?.isHidden == false
                ? (controller?.argumentStripView?.values() ?? [])
                : []
            let args: [String] = !stripValues.isEmpty ? stripValues : (inlineArg.isEmpty ? [] : [inlineArg])
            let req = SnippetRenderRequest(
                utcOffsetSeconds: dateWords.utcOffsetSeconds(),
                clipboardUnrecorded: false,
                dateWords: dateWords.currentWords(),
                argumentValues: args
            )
            do throws(FlashError) {
                let rendered = try core.renderQuicklink(id: id, request: req)
                if !rendered.launch.isEmpty {
                    if origin == .panel { controller?.hide(.action) }
                    executor.perform(.openWith(app: rendered.launch, target: rendered.link), row: nil, origin: origin)
                } else if rendered.kind == .path {
                    if origin == .panel { controller?.hide(.action) }
                    executor.perform(.openFile(rendered.link), row: nil, origin: origin)
                } else if rendered.opensInFlash != alternate,
                    controller?.webPanel != nil,
                    (try? core.webCheck(rendered.link))?.target == .panel
                {
                    executor.perform(
                        .openWebPanel(rendered.link),
                        row: origin == .panel ? controller?.session.selectedRow : nil,
                        origin: origin)
                } else {
                    if origin == .panel { controller?.hide(.action) }
                    if rendered.preferExistingTab,
                        BrowserExtensionBridge.focusOrOpenTab(core: core, url: rendered.link)
                    {
                        executor.onStatus?(nil, .link, origin)
                    } else {
                        executor.perform(.openURL(rendered.link), row: nil, origin: origin)
                    }
                }
            } catch {
                self.services.log.write(.info, "quicklink render failed: \(error.kind)")
                executor.onStatus?("That link could not be opened", .link, origin)
            }
        }
        executor.onShowQrCode = { [weak controller] text in
            guard let controller else { return }
            let effective =
                !text.isEmpty
                ? text
                : (controller.argumentStripView?.values().first(where: { !$0.isEmpty }) ?? "")
            controller.show()
            controller.showQRCodeOverlay(effective)
        }
        hub?.onPromptArguments = { [weak self] request, done in
            guard let self, let core = self.core, let sid = Int64(request.text),
                let snippet = (try? core.snippetList())?.first(where: { $0.id == sid }),
                let defs = try? core.itemArguments(itemKey: "snippets:\(sid)"), !defs.isEmpty
            else {
                done(nil)
                return
            }
            let alert = NSAlert()
            alert.messageText = snippet.name
            alert.addButton(withTitle: "Insert")
            alert.addButton(withTitle: "Cancel")
            let strip = ArgumentStripView(frame: .zero)
            strip.configure(arguments: defs)
            let width =
                CGFloat(defs.count) * CGFloat(FlashTokens.Launcher.argumentFieldWidth)
                + CGFloat(max(0, defs.count - 1)) * CGFloat(FlashTokens.Launcher.argumentFieldGap)
            strip.frame = NSRect(
                x: .zero, y: .zero, width: width, height: CGFloat(FlashTokens.Launcher.footerButtonHeight))
            alert.accessoryView = strip
            guard alert.runModal() == .alertFirstButtonReturn, strip.isValid else {
                done(nil)
                return
            }
            let req = SnippetRenderRequest(
                utcOffsetSeconds: dateWords.utcOffsetSeconds(),
                clipboardUnrecorded: false,
                dateWords: dateWords.currentWords(),
                argumentValues: strip.values()
            )
            done(try? core.renderSnippet(snippet.text, request: req))
        }
        controller.onCopyPNG = { [weak self] png in
            self?.services.pasteboard.copyImageData(png, typeIdentifier: UTType.png.identifier)
        }
        controller.onPastePlainText = { [weak self] text in
            _ = self?.paster?.paste(text, restore: true)
        }
        controller.onSaveAsQuicklink = { [weak self] name, path in
            guard let self else { return }
            self.openSettings(.quicklinks(itemKey: nil))
            self.settingsModel?.pendingQuicklinkDraft = QuicklinkDraft(
                id: nil, name: name, url: path, openWith: "", tags: "")
        }
        controller.onSaveAsSnippet = { [weak self] text in
            guard let self else { return }
            self.openSettings(.general)
            self.settingsModel?.page = .snippets
            self.settingsModel?.snippetEditor.startNew(text: text)
        }
    }
}
