//! Flash's glass: the platform-neutral numbers ([`math`]) and, on Windows, the composition effect
//! graph ([`effects`]) and the live glass layer of each shell window ([`engine`]).

pub mod math;

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "COM objects that describe Direct2D effects to the compositor"
)]
pub mod effects;

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "composition interop: desktop window targets and Direct2D drawing surfaces"
)]
pub mod engine;

#[cfg(windows)]
pub mod rim;
