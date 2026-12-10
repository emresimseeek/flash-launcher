//! System Monitor, IP Address, Bluetooth, and Wi-Fi feed entry points on `Core`.

use crate::abi_monitor::{RadioPower, RadioStatus};
use crate::core::Core;
use crate::error::Error;
use crate::plugins::bluetooth::BluetoothDeviceRecord;
use crate::plugins::ip_addresses::IpAddressRecord;
use crate::plugins::monitor::MonitorSample;
use crate::plugins::wifi::WifiNetworkRecord;

impl Core {
    /// Feeds a new raw System Monitor sample. Posts `ResultsStale` when accepted.
    pub fn set_monitor_sample(&self, sample: MonitorSample) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.builtin(self.monitor.as_ref(), "monitor")?;
        plugin.set_sample(sample)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Drops kept System Monitor samples without posting `ResultsStale`.
    pub fn clear_monitor(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.builtin(self.monitor.as_ref(), "monitor")?;
        plugin.clear();
        Ok(())
    }

    /// Replaces the held IP Address snapshot and posts `ResultsStale`.
    ///
    /// An empty slice publishes the `"No network connection"` placeholder row. Leaving the scope
    /// clears held rows via `Plugin::scope_left` without posting `ResultsStale`.
    pub fn set_ip_addresses(&self, records: &[IpAddressRecord]) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.builtin(self.ip_addresses.as_ref(), "ip_addresses")?;
        plugin.set_records(records)?;
        self.search.mark_stale();
        Ok(())
    }

    /// Replaces the held Bluetooth Devices snapshot and radio status.
    ///
    /// A count of 0 with `power == RadioPower::Unknown` clears the scope without posting
    /// `ResultsStale`; any other feed posts `ResultsStale`.
    pub fn set_bluetooth_devices(
        &self,
        status: RadioStatus,
        records: &[BluetoothDeviceRecord],
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.builtin(self.bluetooth.as_ref(), "bluetooth")?;
        plugin.set_devices(status, records)?;
        if !(records.is_empty() && status.power == RadioPower::Unknown) {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Replaces the held Wi-Fi snapshot and radio status.
    ///
    /// A count of 0 with `power == RadioPower::Unknown` clears the scope without posting
    /// `ResultsStale`; any other feed posts `ResultsStale`.
    pub fn set_wifi_networks(
        &self,
        status: RadioStatus,
        records: &[WifiNetworkRecord],
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let plugin = self.builtin(self.wifi.as_ref(), "wifi")?;
        plugin.set_networks(status, records)?;
        if !(records.is_empty() && status.power == RadioPower::Unknown) {
            self.search.mark_stale();
        }
        Ok(())
    }

    /// Retired no-op hook retained for Bridge v1 ABI compatibility.
    pub fn test_set_speed_test_fake(&self, _output: Vec<u8>, _exit_code: i32) -> Result<(), Error> {
        self.refuse_when_closing()?;
        Ok(())
    }
}
