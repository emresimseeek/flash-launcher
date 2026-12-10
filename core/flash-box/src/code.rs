//! Deserialization of precompiled Wasmtime components.
//!
//! This is the only module in `flash-box` that contains `unsafe` code: `Component::deserialize`
//! requires the caller to guarantee the bytes were produced by Wasmtime for a matching `Engine`.

use wasmtime::Engine;
use wasmtime::component::Component;

/// Loads a precompiled `.cwasm` component produced by `flash-box compile` and verified by the
/// Flash core against its blake3 digest and engine compatibility hash before crossing the pipe.
pub fn deserialize_component(engine: &Engine, cwasm: &[u8]) -> Result<Component, String> {
    #[expect(
        unsafe_code,
        reason = "Wasmtime Component::deserialize is unsafe because it loads precompiled machine code"
    )]
    // SAFETY: The core verifies the blake3 digest of `compiled.cwasm` against `compiled.key` and
    // checks the helper's blake3 and `--engine` compatibility hash before transmitting these bytes
    // in the preamble. No untrusted `.cwasm` bytes reach this call.
    let res = unsafe { Component::deserialize(engine, cwasm) };
    res.map_err(|e| format!("deserialize failed: {e}"))
}
