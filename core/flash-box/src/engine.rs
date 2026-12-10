//! Shared Wasmtime `Engine` configuration for both `compile` and `run`.

use std::hash::{DefaultHasher, Hash, Hasher};

use wasmtime::{Config, Engine};

/// Builds the single Wasmtime engine configuration used by `flash-box compile` and `flash-box run`.
pub fn build_engine() -> Result<Engine, String> {
    let mut config = Config::new();
    config.wasm_component_model(true);
    config.wasm_component_model_async(true);
    config.concurrency_support(true);
    config.epoch_interruption(true);
    Engine::new(&config).map_err(|e| format!("engine init failed: {e}"))
}

/// Computes the 16-char lowercase hex compatibility hash for `engine`.
///
/// Both `compile` and `run` come from the same `flash-box` binary, and any binary update is caught
/// first by the core's blake3 hash of the helper executable.
#[must_use]
pub fn engine_hash(engine: &Engine) -> String {
    let mut hasher = DefaultHasher::new();
    engine.precompile_compatibility_hash().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}
