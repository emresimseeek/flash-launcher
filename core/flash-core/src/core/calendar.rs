//! Core entry points and startup helpers for calendar accounts, calendars, events, Up Next,
//! panel-shown notifications, and the offline fixture source test hook.

use std::path::PathBuf;
use std::sync::Arc;

use crate::calendar::model::format_up_next_subtitle;
use crate::calendar::window::{compute_upcoming_valid_s, select_up_next};
use crate::calendar::{CalendarProvider, CalendarService, DEFAULT_UPCOMING_MINUTES};
use crate::clock::CoreClock;
use crate::error::Error;
use crate::home::{self, HomeInput, HomeRequest, HomeSections, OwnedUpNextRow};
use crate::lists_calendar::{
    build_calendar_accounts_list, build_calendar_events_list, build_calendars_list,
};
use crate::notice::Notice;
use crate::plugins::calculator::Locale;
use crate::plugins::calendar::CalendarPlugin;
use crate::plugins::commands::CommandsPlugin;
use crate::results::AlignedBytes;
use crate::results::BlockBuilder;
use crate::search::LastBlock;
use crate::settings::Value;
use crate::writer::WriterHandle;

use super::{Core, CoreConfig, db_dir};

/// Builds the [`CalendarService`] and [`CalendarPlugin`] without touching disk or spawning threads.
pub(super) fn build_calendar(
    config: &CoreConfig,
    clock: &Arc<CoreClock>,
    commands: &Arc<CommandsPlugin>,
) -> (Arc<CalendarService>, Arc<CalendarPlugin>) {
    let service = CalendarService::new(
        db_dir(&config.data_dir),
        Arc::clone(clock),
        config.host_services.clone(),
    );
    let plugin = Arc::new(CalendarPlugin::new(
        Arc::clone(&service),
        Arc::clone(commands),
        config.calendar,
    ));
    (service, plugin)
}

impl Core {
    /// Attaches the writer, OAuth service, event sink, commands subtitle hook, and initial
    /// `[calendar]` settings during core startup.
    pub(super) fn attach_calendar(&self, writer: WriterHandle) {
        self.calendar.attach_writer(writer);
        self.calendar.attach_oauth(Arc::clone(&self.oauth));
        let search_for_cb = Arc::clone(&self.search);
        self.calendar.set_on_change(Arc::new(move |notices, stale| {
            search_for_cb.post(Notice::CalendarChanged { notices });
            if stale {
                search_for_cb.mark_stale();
            }
        }));
        let search_for_notice = Arc::clone(&self.search);
        self.calendar.set_on_notice(Arc::new(move |notice| {
            search_for_notice.post(notice);
        }));
        if let Some(commands) = &self.commands {
            commands.attach_calendar(Arc::clone(&self.calendar));
        }
        if !self.calendar_enabled {
            return;
        }
        let snap = self.settings.snapshot();
        let enabled = snap
            .section("calendar")
            .and_then(|t| t.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let upcoming_minutes = snap
            .section("calendar")
            .and_then(|t| t.get("upcoming_minutes"))
            .and_then(Value::as_integer)
            .unwrap_or(DEFAULT_UPCOMING_MINUTES);
        let dev_mode = self.settings.developer_mode();
        if let Some(commands) = &self.commands {
            commands.set_calendar_enabled(enabled);
        }
        self.calendar
            .apply_settings(enabled, upcoming_minutes, Some(dev_mode), true);
    }

    /// Updates the calendar service's local time zone and hour cycle from `locale`.
    pub(super) fn update_calendar_locale(&self, locale: &Locale) {
        let hour_12 = locale.hour_cycle.is_twelve();
        self.calendar.set_locale(locale.time_zone.clone(), hour_12);
    }

    /// Builds an empty-window home block including store notices and calendar Up Next rows.
    pub(super) fn build_home_block(
        &self,
        req: &HomeRequest,
    ) -> Result<(crate::results::AlignedBytes, HomeSections), Error> {
        let query_no = self.search.begin_home()?;
        let settings = self.settings.snapshot();
        let ranking = self.ranking.snapshot();
        let root_rules = self.root_rules.load();
        let mut builder = BlockBuilder::new();
        let mut last = LastBlock::default();
        let store_notices: Vec<crate::store::OwnedStoreRow> = self
            .store
            .as_ref()
            .filter(|s| s.has_home_notices())
            .map_or_default(|s| s.home_notice_rows());
        let (upcoming_rows, upcoming_valid_s) = self.calendar_home_upcoming();
        let input = HomeInput {
            plugins: &self.plugins,
            settings: &settings,
            ranking: &ranking,
            root_rules: &root_rules,
            store_notices: &store_notices,
            upcoming_rows: &upcoming_rows,
            upcoming_valid_s,
        };
        let (mut block, sections) = home::build(&input, *req, query_no, &mut builder, &mut last)?;
        self.search.keep_home(&mut block, &mut last);
        Ok((block, sections))
    }

    fn calendar_home_upcoming(&self) -> (Vec<OwnedUpNextRow>, u32) {
        if !self.calendar_enabled || !self.calendar.is_enabled() {
            return (Vec::new(), 0);
        }
        let snap = self.calendar.snapshot();
        let now_s = self.calendar.now_secs();
        let (zone, hour_12) = self.calendar.locale_parts();
        let minutes = self.calendar.upcoming_minutes();
        let upcoming = select_up_next(&snap, now_s, zone.as_ref(), minutes);
        let valid_s = compute_upcoming_valid_s(&snap, now_s, zone.as_ref(), minutes);
        let rows = upcoming
            .into_iter()
            .map(|ev| OwnedUpNextRow {
                stable_id: ev.item_key.clone(),
                title: ev.title.clone(),
                subtitle: format_up_next_subtitle(&ev, now_s, zone.as_ref(), hour_12),
                icon_key: ev.icon_key().to_owned(),
            })
            .collect();
        (rows, valid_s)
    }

    /// Notifies the core that the launcher panel finished drawing its first frame.
    ///
    /// Called off the UI thread after the first frame; never blocks and performs only an atomic
    /// check (queueing a calendar sync on the lazy worker when due). Answers `Ok(())` even when
    /// the calendar feature flag is off.
    pub fn panel_shown(&self) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if self.calendar_enabled {
            self.calendar.panel_shown();
        }
        Ok(())
    }

    /// Returns the `FLASH_LIST_KIND_CALENDAR_ACCOUNTS` list block from RAM.
    pub fn calendar_accounts(&self) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        let accounts = self.calendar.accounts();
        build_calendar_accounts_list(&accounts)
    }

    /// Returns the `FLASH_LIST_KIND_CALENDARS` list block from RAM (`account_id == 0` lists all).
    pub fn calendar_list(&self, account_id: u64) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        let cals = self.calendar.calendars(account_id);
        build_calendars_list(&cals)
    }

    /// Returns the `FLASH_LIST_KIND_CALENDAR_EVENTS` list block from the RAM snapshot.
    pub fn calendar_events(&self) -> Result<AlignedBytes, Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        if !self.calendar.is_enabled() {
            return build_calendar_events_list(&[]);
        }
        let snap = self.calendar.snapshot();
        build_calendar_events_list(&snap.events)
    }

    /// Queues connecting a Google, Microsoft, or iCloud calendar account.
    pub fn calendar_account_add(
        &self,
        provider: CalendarProvider,
        user: Option<&str>,
        password: Option<&str>,
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        self.calendar.add_account(provider, user, password)
    }

    /// Queues crash-safe removal of a connected calendar account.
    pub fn calendar_account_remove(&self, account_id: u64) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        self.calendar.remove_account(account_id)
    }

    /// Updates per-calendar visibility flags (`CALENDAR_FLAG_SHOWN`).
    pub fn calendar_set(&self, account_id: u64, calendar_id: u64, flags: u32) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        self.calendar
            .set_calendar_flags(account_id, calendar_id, flags)
    }

    /// Queues a calendar refresh (or account-row load when Calendar is off).
    pub fn calendar_refresh(&self) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        self.calendar.refresh();
        Ok(())
    }

    /// Runs a calendar event write action (`create`, `edit`, `edit-all`, `delete`, `delete-all`,
    /// `delete-confirmed`, `delete-all-confirmed`, `accept`, `tentative`, `decline`).
    pub fn calendar_event_action(&self, item_key: &str, op: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.calendar_enabled {
            return Err(Error::NotFound { what: "calendar" });
        }
        self.calendar.dispatch_event_action(item_key, op)
    }

    /// Test hook: redirects calendar providers to an offline fixture folder (empty restores live).
    pub fn test_set_calendar_source(&self, folder: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let path = if folder.is_empty() {
            None
        } else {
            Some(PathBuf::from(folder))
        };
        self.calendar.set_source_override(path);
        Ok(())
    }

    /// Exposes the underlying [`crate::calendar::CalendarService`] for internal Rust tests.
    #[cfg(test)]
    #[must_use]
    pub fn calendar_service(&self) -> &std::sync::Arc<crate::calendar::CalendarService> {
        &self.calendar
    }
}
