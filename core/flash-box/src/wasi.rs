//! Hand-written WASI 0.2 subset for `flash-box`: serves clocks and OS randomness, and defines
//! explicit traps for every imported function/resource of every other allowlisted WASI interface.
//!
//! Never uses `Linker::define_unknown_imports_as_traps`, so any unallowlisted import fails
//! instantiation immediately.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use flash_plugin_protocol::imports::{ImportHandling, lookup_box_import};
use wasmtime::Engine;
use wasmtime::component::types::ComponentItem;
use wasmtime::component::{Component, Linker, ResourceType, Val};

/// Defines every WASI interface imported by `component` that appears in `BOX_IMPORTS`, refusing
/// any unallowlisted import immediately.
pub fn add_wasi_subset<T: Send + 'static>(
    engine: &Engine,
    component: &Component,
    linker: &mut Linker<T>,
) -> Result<(), String> {
    let origin = Instant::now();
    let comp_ty = component.component_type();
    for (name, item) in comp_ty.imports(engine) {
        if name == "flash:plugin/host@1.0.0" {
            continue;
        }
        let Some(handling) = lookup_box_import(name) else {
            return Err(format!("disallowed import: {name}"));
        };
        match handling {
            ImportHandling::Served => define_served(engine, linker, name, &item.ty, origin)?,
            ImportHandling::Trap => define_traps(engine, linker, name, &item.ty)?,
        }
    }
    Ok(())
}

fn define_served<T: Send + 'static>(
    engine: &Engine,
    linker: &mut Linker<T>,
    interface: &str,
    item: &ComponentItem,
    origin: Instant,
) -> Result<(), String> {
    let mut inst = linker
        .instance(interface)
        .map_err(|e| format!("linker instance {interface}: {e}"))?;

    if interface.starts_with("wasi:clocks/monotonic-clock@") {
        inst.func_wrap("now", move |_store, (): ()| -> wasmtime::Result<(u64,)> {
            let ns = u64::try_from(origin.elapsed().as_nanos()).unwrap_or(u64::MAX);
            Ok((ns,))
        })
        .map_err(|e| format!("define monotonic-clock.now: {e}"))?;
        inst.func_wrap("resolution", |_store, (): ()| -> wasmtime::Result<(u64,)> {
            Ok((1,))
        })
        .map_err(|e| format!("define monotonic-clock.resolution: {e}"))?;
        define_remaining_traps(engine, &mut inst, interface, item, &["now", "resolution"])?;
        return Ok(());
    }

    if interface.starts_with("wasi:clocks/wall-clock@") {
        inst.func_new("now", |_store, _ty, _params, results| {
            let dur = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            if let Some(slot) = results.first_mut() {
                *slot = Val::Record(vec![
                    ("seconds".to_owned(), Val::U64(dur.as_secs())),
                    ("nanoseconds".to_owned(), Val::U32(dur.subsec_nanos())),
                ]);
            }
            Ok(())
        })
        .map_err(|e| format!("define wall-clock.now: {e}"))?;
        inst.func_new("resolution", |_store, _ty, _params, results| {
            if let Some(slot) = results.first_mut() {
                *slot = Val::Record(vec![
                    ("seconds".to_owned(), Val::U64(0)),
                    ("nanoseconds".to_owned(), Val::U32(1)),
                ]);
            }
            Ok(())
        })
        .map_err(|e| format!("define wall-clock.resolution: {e}"))?;
        return Ok(());
    }

    if interface.starts_with("wasi:random/random@")
        || interface.starts_with("wasi:random/insecure@")
    {
        inst.func_wrap(
            "get-random-bytes",
            |_store, (len,): (u64,)| -> wasmtime::Result<(Vec<u8>,)> {
                let cap = usize::try_from(len).unwrap_or(0).min(1024 * 1024);
                let mut buf = vec![0u8; cap];
                getrandom::fill(&mut buf)
                    .map_err(|_| wasmtime::format_err!("os randomness failed"))?;
                Ok((buf,))
            },
        )
        .map_err(|e| format!("define random.get-random-bytes: {e}"))?;
        inst.func_wrap(
            "get-random-u64",
            |_store, (): ()| -> wasmtime::Result<(u64,)> {
                let mut buf = [0u8; 8];
                getrandom::fill(&mut buf)
                    .map_err(|_| wasmtime::format_err!("os randomness failed"))?;
                Ok((u64::from_le_bytes(buf),))
            },
        )
        .map_err(|e| format!("define random.get-random-u64: {e}"))?;
        return Ok(());
    }

    if interface.starts_with("wasi:random/insecure-seed@") {
        inst.func_wrap(
            "insecure-seed",
            |_store, (): ()| -> wasmtime::Result<((u64, u64),)> {
                let mut buf = [0u8; 16];
                getrandom::fill(&mut buf)
                    .map_err(|_| wasmtime::format_err!("os randomness failed"))?;
                let a = u64::from_le_bytes(buf[0..8].try_into().unwrap_or([0; 8]));
                let b = u64::from_le_bytes(buf[8..16].try_into().unwrap_or([0; 8]));
                Ok(((a, b),))
            },
        )
        .map_err(|e| format!("define insecure-seed: {e}"))?;
    }

    Ok(())
}

fn define_traps<T: Send + 'static>(
    engine: &Engine,
    linker: &mut Linker<T>,
    interface: &str,
    item: &ComponentItem,
) -> Result<(), String> {
    let mut inst = linker
        .instance(interface)
        .map_err(|e| format!("linker trap instance {interface}: {e}"))?;
    define_remaining_traps(engine, &mut inst, interface, item, &[])
}

fn define_remaining_traps<T: Send + 'static>(
    engine: &Engine,
    inst: &mut wasmtime::component::LinkerInstance<'_, T>,
    interface: &str,
    item: &ComponentItem,
    skip: &[&str],
) -> Result<(), String> {
    if let ComponentItem::ComponentInstance(inst_ty) = item {
        for (export_name, export_item) in inst_ty.exports(engine) {
            if skip.contains(&export_name) {
                continue;
            }
            match export_item.ty {
                ComponentItem::ComponentFunc(_) => {
                    let iface = interface.to_owned();
                    let func_name = export_name.to_owned();
                    inst.func_new(export_name, move |_store, _ty, _params, _results| {
                        Err(wasmtime::format_err!(
                            "blocked WASI call: {iface}#{func_name}"
                        ))
                    })
                    .map_err(|e| format!("define trap {interface}#{export_name}: {e}"))?;
                }
                ComponentItem::Resource(_) => {
                    inst.resource(export_name, ResourceType::host::<()>(), |_store, _rep| {
                        Ok(())
                    })
                    .map_err(|e| format!("define trap resource {interface}#{export_name}: {e}"))?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}
