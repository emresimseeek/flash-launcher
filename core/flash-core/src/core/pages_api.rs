//! Core entry points for plugin layouts, images, pushed pages, forms, `help.md`, and the
//! scenario test feed hook.

use std::collections::BTreeMap;

use super::Core;
use crate::abi_pages::{BlockLayoutInfo, ImageOpenResult, PageInfo};
use crate::action::Action;
use crate::error::Error;
use crate::lists_pages::build_block_layout_list;
use crate::results::AlignedBytes;

impl Core {
    /// Returns layout metadata and an optional `FLASH_LIST_KIND_BLOCK_LAYOUT` block for
    /// `(query_no, block_no)`.
    pub fn block_layout(
        &self,
        query_no: u64,
        block_no: u64,
    ) -> Result<(BlockLayoutInfo, Option<AlignedBytes>), Error> {
        self.refuse_when_closing_lock_free()?;
        if self.calendar_enabled
            && self.calendar.is_enabled()
            && let Some(row_ids) = self.search.block_calendar_rows(query_no, block_no)?
        {
            let (info, records) =
                crate::plugins::calendar::build_calendar_agenda_layout(&self.calendar, &row_ids);
            let list = if records.is_empty() {
                None
            } else {
                Some(build_block_layout_list(&records)?)
            };
            return Ok((info, list));
        }
        let Some((plugin, is_page_scope)) = self.search.block_plugin_scope(query_no, block_no)?
        else {
            return Ok((BlockLayoutInfo::default(), None));
        };
        let Some(external) = self.external.as_deref() else {
            return Ok((BlockLayoutInfo::default(), None));
        };
        let now_ms = self.clock.now_ms();
        let (tz, hour_12) = self.current_locale_tz();
        let (info, records) = external.block_layout_for_plugin(
            &plugin,
            query_no,
            is_page_scope,
            now_ms,
            tz.as_ref(),
            hour_12,
        );
        let list = if records.is_empty() {
            None
        } else {
            Some(build_block_layout_list(&records)?)
        };
        Ok((info, list))
    }

    /// Resolves and verifies an image reference for `plugin`. May read up to 16 bytes of a file;
    /// call off the UI thread.
    pub fn plugin_image_open(
        &self,
        plugin: &str,
        image_ref: &str,
    ) -> Result<ImageOpenResult, Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.image_open(plugin, image_ref)
    }

    /// Reads `(PageInfo, list_block)` for `(plugin, page_no)`. RAM only.
    pub fn page_get(&self, plugin: &str, page_no: u32) -> Result<(PageInfo, AlignedBytes), Error> {
        self.refuse_when_closing_lock_free()?;
        if plugin == crate::calendar::CALENDAR_NATIVE_OWNER {
            if !self.calendar_enabled {
                return Err(Error::NotFound { what: "page" });
            }
            return self.calendar.page_get(page_no);
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.page_get(plugin, page_no)
    }

    /// Lists page-level actions for `(plugin, page_no)` as a `ROW_ACTIONS` list block. RAM only.
    pub fn page_actions(&self, plugin: &str, page_no: u32) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        if plugin == crate::calendar::CALENDAR_NATIVE_OWNER {
            if !self.calendar_enabled {
                return Err(Error::NotFound { what: "page" });
            }
            return self.calendar.page_actions(page_no);
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.page_actions(plugin, page_no)
    }

    /// Activates page action `pick` on `(plugin, page_no)`.
    pub fn page_activate(&self, plugin: &str, page_no: u32, pick: u32) -> Result<Action, Error> {
        self.refuse_when_closing_lock_free()?;
        if plugin == crate::calendar::CALENDAR_NATIVE_OWNER {
            if !self.calendar_enabled {
                return Err(Error::NotFound { what: "page" });
            }
            return self.calendar.page_activate(page_no, pick);
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.page_activate(plugin, page_no, pick)
    }

    /// Closes `page_no` and every page above it (0 closes all), returning the new top page number.
    pub fn page_close(&self, plugin: &str, page_no: u32) -> Result<u32, Error> {
        self.refuse_when_closing_lock_free()?;
        if plugin == crate::calendar::CALENDAR_NATIVE_OWNER {
            if !self.calendar_enabled {
                return Ok(0);
            }
            return Ok(self.calendar.page_close(page_no));
        }
        let Some(external) = self.external.as_deref() else {
            return Ok(0);
        };
        Ok(external.page_close(plugin, page_no))
    }

    /// Reads and compiles `<plugin folder>/help.md` into a `PAGE_DOCUMENT` list block.
    /// Reads a file from disk; call off the UI thread.
    pub fn plugin_help(&self, plugin: &str) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.plugin_help(plugin)
    }

    /// Reads the `PAGE_STATE` list block for `(plugin, page_no)`. RAM only.
    pub fn page_state(&self, plugin: &str, page_no: u32) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        if plugin == crate::calendar::CALENDAR_NATIVE_OWNER {
            if !self.calendar_enabled {
                return Err(Error::NotFound { what: "page" });
            }
            return self.calendar.page_state(page_no);
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.page_state(plugin, page_no)
    }

    /// Validates and submits a form page's values.
    pub fn form_submit(
        &self,
        plugin: &str,
        page_no: u32,
        values: &BTreeMap<String, String>,
    ) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if plugin == crate::calendar::CALENDAR_NATIVE_OWNER {
            if !self.calendar_enabled {
                return Err(Error::NotFound { what: "page" });
            }
            return self.calendar.form_submit(page_no, values);
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.form_submit(plugin, page_no, values)
    }

    /// Requests recipient suggestions for `(plugin, page_no, field_no, text)`.
    pub fn form_suggest(
        &self,
        plugin: &str,
        page_no: u32,
        field_no: u32,
        text: &str,
    ) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if plugin == crate::calendar::CALENDAR_NATIVE_OWNER {
            if !self.calendar_enabled {
                return Err(Error::NotFound { what: "page" });
            }
            return self.calendar.form_suggest(page_no, field_no, text);
        }
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.form_suggest(plugin, page_no, field_no, text)
    }

    /// Test hook: feeds a JSON reply line into an installed plugin without spawning a process.
    pub fn test_plugin_feed(&self, plugin: &str, kind: &str, json: &str) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.test_feed(plugin, kind, json)
    }

    /// Lazily compiles a plugin row's split-view detail (`RowDetail`) into a `PAGE_DOCUMENT` list
    /// block (`api >= 1.12`).
    pub fn plugin_row_detail(
        &self,
        query_no: u64,
        block_no: u64,
        row: u32,
    ) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        let resolved = self.search.resolve(query_no, block_no, row)?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.row_detail_for_key(&resolved.key, &resolved.arg)
    }

    /// Activates any plugin row action by 0-based `action_index` (`0..20`), bypassing the 8-pick
    /// limit (`api >= 1.12`).
    pub fn activate_plugin_action(
        &self,
        query_no: u64,
        block_no: u64,
        row: u32,
        action_index: u32,
    ) -> Result<Action, Error> {
        self.refuse_when_closing_lock_free()?;
        let resolved = self.search.resolve(query_no, block_no, row)?;
        let external = self
            .external
            .as_deref()
            .ok_or(Error::NotFound { what: "plugins" })?;
        external.activate_action_for_key(&resolved.key, &resolved.arg, action_index)
    }

    fn current_locale_tz(&self) -> (Option<jiff::tz::TimeZone>, bool) {
        let Some(calc) = &self.calculator else {
            return (None, false);
        };
        calc.current_locale_tz()
    }
}
