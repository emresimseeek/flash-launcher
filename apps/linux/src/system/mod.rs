//! System Monitor (`/proc`, `/sys`, GIO filesystem info), Bento live cards, and process control.

pub mod bento;
pub mod css;
pub mod hooks;
pub mod processes;
pub mod sampler;
pub mod ticker;
pub mod widgets_strip;

pub use bento::MonitorBento;
pub use css::build_css;
pub use processes::read_processes_snapshot;
pub use sampler::{MonitorBentoSnapshot, TemperatureReading};
pub use ticker::{MonitorConsumer, MonitorTicker};
pub use widgets_strip::WidgetStrip;
