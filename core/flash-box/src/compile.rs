//! `flash-box compile`: validates a WebAssembly component against the import allowlist and
//! precompiles it into `.cwasm` bytes preceded by a JSON header line.

use std::io::{Read, Write};

use flash_plugin_protocol::imports::lookup_box_import;
use flash_plugin_protocol::limits::{BOX_CWASM_BYTES, BOX_WASM_BYTES};
use serde::{Deserialize, Serialize};
use wasmtime::component::Component;

use crate::engine::{build_engine, engine_hash};

/// 8-byte WebAssembly Component Model binary magic + version header.
pub const COMPONENT_MAGIC: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];

const REQUIRED_EXPORTS: &[&str] = &["dispatch", "notify"];

/// First line written to stdout by `flash-box compile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileHeader {
    /// 16 lowercase hex chars identifying the engine compatibility hash.
    pub engine: String,
    /// Exact byte length of the `.cwasm` payload immediately following the header LF.
    pub bytes: usize,
}

/// Validates and precompiles `wasm` bytes, returning `(CompileHeader, cwasm_bytes)`.
pub fn compile_bytes(wasm: &[u8]) -> Result<(CompileHeader, Vec<u8>), String> {
    if wasm.len() > BOX_WASM_BYTES {
        return Err("too large".to_owned());
    }
    if wasm.len() < COMPONENT_MAGIC.len() || wasm[..COMPONENT_MAGIC.len()] != COMPONENT_MAGIC {
        return Err("not a component".to_owned());
    }
    let engine = build_engine()?;
    let component =
        Component::from_binary(&engine, wasm).map_err(|_| "not a component".to_owned())?;
    let ty = component.component_type();

    for (name, _) in ty.imports(&engine) {
        if lookup_box_import(name).is_none() {
            return Err(format!("import outside allowlist: {name}"));
        }
    }
    let exports: Vec<&str> = ty.exports(&engine).map(|(name, _)| name).collect();
    for required in REQUIRED_EXPORTS {
        if !exports.contains(required) {
            return Err(format!("missing export: {required}"));
        }
    }

    let cwasm = engine
        .precompile_component(wasm)
        .map_err(|_| "compile failed".to_owned())?;
    if cwasm.len() > BOX_CWASM_BYTES {
        return Err("compiled output too large".to_owned());
    }
    let header = CompileHeader {
        engine: engine_hash(&engine),
        bytes: cwasm.len(),
    };
    Ok((header, cwasm))
}

/// Runs `flash-box compile` reading `.wasm` from `input` and writing header + `.cwasm` to `output`.
pub fn run_compile<R: Read, W: Write>(mut input: R, mut output: W) -> Result<(), String> {
    let mut wasm = Vec::new();
    input
        .by_ref()
        .take((BOX_WASM_BYTES + 1) as u64)
        .read_to_end(&mut wasm)
        .map_err(|_| "stdin read failed".to_owned())?;
    let (header, cwasm) = compile_bytes(&wasm)?;
    let mut line = serde_json::to_string(&header).map_err(|_| "header encode failed".to_owned())?;
    line.push('\n');
    output
        .write_all(line.as_bytes())
        .map_err(|_| "stdout write failed".to_owned())?;
    output
        .write_all(&cwasm)
        .map_err(|_| "stdout write failed".to_owned())?;
    output.flush().map_err(|_| "stdout flush failed".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compile_rejects_non_component_and_oversize_inputs() {
        assert_eq!(compile_bytes(b"not wasm").unwrap_err(), "not a component");
        let huge = vec![0u8; BOX_WASM_BYTES + 1];
        assert_eq!(compile_bytes(&huge).unwrap_err(), "too large");
    }
}
