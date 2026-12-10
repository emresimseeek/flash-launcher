import CFlash

extension Core {
    /// Formats a picked sRGB colour (`0xRRGGBBAA`) into a `.copyText` action with its lower-case
    /// hex string (`#rrggbb`, or `#rrggbbaa` when alpha is not `0xff`). Requires `.colorPicker`.
    public func colorPicked(rgba: UInt32) throws(FlashError) -> FlashAction {
        var action = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        try check { flash_color_picked(handle, rgba, &action, $0) }
        return try FlashAction(taking: action)
    }
}
