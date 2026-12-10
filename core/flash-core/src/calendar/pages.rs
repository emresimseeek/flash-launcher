//! Native page stack owner for `native.calendar` forms (Create Event, Edit Event, Edit This/All
//! Events, and 1-step Cancel Meeting confirmation).
//!
//! Compiles forms directly through `PageStore` (no JSON process host) and routes `page_get`,
//! `page_actions`, `page_activate`, `page_close`, `page_state`, `form_submit`, and `form_suggest`
//! for owner `"native.calendar"`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use crate::abi_pages::PageInfo;
use crate::action::Action;
use crate::error::Error;
use crate::lists::row_actions_block;
use crate::plugins::external::pages::{PageActionLookup, PageStore};
use crate::results::AlignedBytes;
use crate::sync::lock;

use super::forms::{
    InitialEditValues, WritableCalendarOption, build_cancel_confirm_form, build_create_form,
    build_edit_form, suggest_attendees, validate_create_submit, validate_edit_submit,
};
use super::model::{CALENDAR_NATIVE_OWNER, CalendarEvent};
use super::service::CalendarService;
use super::write_types::{CalendarWriteJob, WriteScope};

/// Metadata tracking what a pushed `native.calendar` form page submits.
pub(super) enum CalendarFormContext {
    Create {
        calendars: Vec<WritableCalendarOption>,
        local_tz_id: String,
    },
    Edit {
        item_key: String,
        scope: WriteScope,
        initial: InitialEditValues,
        supports_video: bool,
        local_tz_id: String,
    },
    ConfirmCancel {
        item_key: String,
        scope: WriteScope,
    },
}

/// Native page store owned by [`CalendarService`] for `"native.calendar"` pages.
pub(super) struct CalendarPages {
    store: PageStore,
    contexts: Mutex<HashMap<u32, CalendarFormContext>>,
}

impl CalendarPages {
    pub(super) fn new() -> Self {
        Self {
            store: PageStore::default(),
            contexts: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn push_form(
        &self,
        page: flash_plugin_protocol::pages::Page,
        fallback_title: &str,
        ctx: CalendarFormContext,
    ) -> Option<u32> {
        let compiled = self.store.compile(page, fallback_title, false, true);
        let page_no = self.store.push(CALENDAR_NATIVE_OWNER, compiled)?;
        lock(&self.contexts).insert(page_no, ctx);
        Some(page_no)
    }

    pub(super) fn page_get(&self, page_no: u32) -> Result<(PageInfo, AlignedBytes), Error> {
        self.store.page_get(CALENDAR_NATIVE_OWNER, page_no)
    }

    pub(super) fn page_actions(&self, page_no: u32) -> Result<AlignedBytes, Error> {
        let actions = self.store.page_actions(CALENDAR_NATIVE_OWNER, page_no)?;
        row_actions_block(&actions)
    }

    pub(super) fn page_state(&self, page_no: u32) -> Result<AlignedBytes, Error> {
        self.store.page_state(CALENDAR_NATIVE_OWNER, page_no)
    }

    pub(super) fn page_close(&self, page_no: u32) -> u32 {
        let top = self.store.close(CALENDAR_NATIVE_OWNER, page_no);
        let mut ctxs = lock(&self.contexts);
        if page_no == 0 {
            ctxs.clear();
        } else {
            ctxs.retain(|&k, _| k < page_no);
        }
        top
    }

    pub(super) fn finish_errors(&self, errors: &BTreeMap<String, String>) -> Option<u32> {
        self.store
            .finish_submit_errors(CALENDAR_NATIVE_OWNER, errors)
    }

    pub(super) fn lookup_action(&self, page_no: u32, pick: u32) -> Result<PageActionLookup, Error> {
        self.store
            .lookup_page_action(CALENDAR_NATIVE_OWNER, page_no, pick)
    }

    pub(super) fn prepare_submit(
        &self,
        page_no: u32,
        values: &BTreeMap<String, String>,
    ) -> Result<Option<(String, flash_pages::form::ValidatedSubmit)>, Error> {
        self.store
            .prepare_form_submit(CALENDAR_NATIVE_OWNER, page_no, values)
    }

    pub(super) fn prepare_suggest(
        &self,
        page_no: u32,
        field_no: u32,
        text: &str,
    ) -> Result<Option<(String, String)>, Error> {
        self.store
            .prepare_form_suggest(CALENDAR_NATIVE_OWNER, page_no, field_no, text)
    }

    pub(super) fn set_suggestions(
        &self,
        view_id: &str,
        field_id: &str,
        items: Vec<flash_plugin_protocol::message::SuggestItem>,
    ) -> Option<u32> {
        self.store
            .set_suggestions(CALENDAR_NATIVE_OWNER, view_id, field_id, items)
    }
}

impl CalendarService {
    /// Opens the Create Event form in the `native.calendar` page stack and posts `SHOW_PAGE`.
    pub fn open_create_form(&self) -> Result<u32, Error> {
        if !self.is_enabled() {
            return Err(Error::NotFound { what: "calendar" });
        }
        let calendars = self.writable_calendar_options();
        if calendars.is_empty() {
            self.post_message("Connect a writable calendar first.");
            return Err(Error::NotFound {
                what: "writable calendar",
            });
        }
        let (zone, local_tz_id) = self.locale_zone_and_id();
        let page = build_create_form(self.now_secs(), zone.as_ref(), &calendars);
        let _ = self.pages.page_close(0);
        let page_no = self
            .pages
            .push_form(
                page,
                "Create Event",
                CalendarFormContext::Create {
                    calendars,
                    local_tz_id,
                },
            )
            .ok_or(Error::InvalidArgument {
                what: "calendar form",
            })?;
        self.post_show_page(page_no);
        Ok(page_no)
    }

    /// Opens the Edit Event / Edit This Event / Edit All Events form for `event`.
    pub fn open_edit_form(&self, event: &CalendarEvent, scope: WriteScope) -> Result<u32, Error> {
        if !self.is_enabled() {
            return Err(Error::NotFound { what: "calendar" });
        }
        if !event.can_edit() {
            self.post_message("You can't edit this event.");
            return Err(Error::InvalidArgument {
                what: "event is read-only",
            });
        }
        let (zone, local_tz_id) = self.locale_zone_and_id();
        let (label, supports_video) =
            self.calendar_label_and_video(event.calendar_id, &event.calendar_name);
        let (page, initial) = build_edit_form(event, scope, zone.as_ref(), &label);
        let _ = self.pages.page_close(0);
        let page_no = self
            .pages
            .push_form(
                page,
                "Edit Event",
                CalendarFormContext::Edit {
                    item_key: event.item_key.clone(),
                    scope,
                    initial,
                    supports_video,
                    local_tz_id,
                },
            )
            .ok_or(Error::InvalidArgument {
                what: "calendar form",
            })?;
        self.post_show_page(page_no);
        Ok(page_no)
    }

    /// Opens the 1-step Cancel Meeting confirmation form for a meeting with attendees.
    pub fn open_cancel_confirm_form(
        &self,
        event: &CalendarEvent,
        scope: WriteScope,
    ) -> Result<u32, Error> {
        if !self.is_enabled() {
            return Err(Error::NotFound { what: "calendar" });
        }
        let page = build_cancel_confirm_form(event, scope);
        let _ = self.pages.page_close(0);
        let page_no = self
            .pages
            .push_form(
                page,
                "Cancel Meeting",
                CalendarFormContext::ConfirmCancel {
                    item_key: event.item_key.clone(),
                    scope,
                },
            )
            .ok_or(Error::InvalidArgument {
                what: "calendar form",
            })?;
        self.post_show_page(page_no);
        Ok(page_no)
    }

    /// Reads `(PageInfo, list_block)` for a `native.calendar` page.
    pub fn page_get(&self, page_no: u32) -> Result<(PageInfo, AlignedBytes), Error> {
        self.pages.page_get(page_no)
    }

    /// Lists page-level actions for a `native.calendar` page.
    pub fn page_actions(&self, page_no: u32) -> Result<AlignedBytes, Error> {
        self.pages.page_actions(page_no)
    }

    /// Activates page action `pick` on a `native.calendar` page (pick 0 submits form defaults).
    pub fn page_activate(
        self: &std::sync::Arc<Self>,
        page_no: u32,
        pick: u32,
    ) -> Result<Action, Error> {
        match self.pages.lookup_action(page_no, pick)? {
            PageActionLookup::FormSubmit { defaults } => {
                self.form_submit(page_no, &defaults)?;
                Ok(Action::Pending)
            }
            PageActionLookup::Plugin { .. } => Err(Error::NotFound {
                what: "page action",
            }),
        }
    }

    /// Closes `page_no` (0 closes all) on the `native.calendar` stack.
    pub fn page_close(&self, page_no: u32) -> u32 {
        self.pages.page_close(page_no)
    }

    /// Reads the `PAGE_STATE` list block for a `native.calendar` page.
    pub fn page_state(&self, page_no: u32) -> Result<AlignedBytes, Error> {
        self.pages.page_state(page_no)
    }

    /// Validates and submits a `native.calendar` form page, queueing the write on `flash.calendar`.
    pub fn form_submit(
        self: &std::sync::Arc<Self>,
        page_no: u32,
        values: &BTreeMap<String, String>,
    ) -> Result<(), Error> {
        if self.pages.prepare_submit(page_no, values)?.is_none() {
            self.post_page_state(page_no);
            return Ok(());
        }
        let job_res = {
            let ctxs = lock(&self.pages.contexts);
            let Some(ctx) = ctxs.get(&page_no) else {
                return Err(Error::NotFound { what: "page" });
            };
            match ctx {
                CalendarFormContext::Create {
                    calendars,
                    local_tz_id,
                } => validate_create_submit(values, calendars, local_tz_id)
                    .map(|draft| Some(CalendarWriteJob::Create { page_no, draft })),
                CalendarFormContext::Edit {
                    item_key,
                    scope,
                    initial,
                    supports_video,
                    local_tz_id,
                } => validate_edit_submit(values, initial, *supports_video, local_tz_id).map(
                    |patch| {
                        if patch.is_empty() {
                            None
                        } else {
                            Some(CalendarWriteJob::Edit {
                                page_no,
                                item_key: item_key.clone(),
                                scope: *scope,
                                patch,
                            })
                        }
                    },
                ),
                CalendarFormContext::ConfirmCancel { item_key, scope } => {
                    Ok(Some(CalendarWriteJob::Delete {
                        page_no,
                        item_key: item_key.clone(),
                        scope: *scope,
                        is_meeting_cancel: true,
                    }))
                }
            }
        };

        match job_res {
            Ok(Some(job)) => {
                self.post_page_state(page_no);
                self.enqueue_write(job);
            }
            Ok(None) => {
                // Edit submitted with zero changes: close form cleanly without a network request.
                let top = self.pages.page_close(page_no);
                self.post_show_page(top);
                self.post_message("Event saved");
            }
            Err(errs) => {
                let _ = self.pages.finish_errors(&errs);
                self.post_page_state(page_no);
            }
        }
        Ok(())
    }

    /// Computes live attendee suggestions from the RAM snapshot for `attendees` field.
    pub fn form_suggest(&self, page_no: u32, field_no: u32, text: &str) -> Result<(), Error> {
        if let Some((view_id, field_id)) = self.pages.prepare_suggest(page_no, field_no, text)? {
            let snap = self.snapshot();
            let items = suggest_attendees(&snap, text);
            let _ = self.pages.set_suggestions(&view_id, &field_id, items);
        }
        self.post_page_state(page_no);
        Ok(())
    }

    /// Dispatches a calendar event write action by `item_key` and `op`:
    /// - `"create"`: opens the native Create Event form (`item_key` ignored).
    /// - `"edit"` / `"edit-all"`: opens the native Edit Event / This / All form.
    /// - `"delete"` / `"delete-all"`: deletes immediately when no attendees, else opens 1-step
    ///   Cancel Meeting confirmation form.
    /// - `"delete-confirmed"` / `"delete-all-confirmed"`: executes delete/cancel directly (used
    ///   after an explicit confirmation dialog in the Calendar window).
    /// - `"accept"` / `"tentative"` / `"decline"`: responds to a received invitation.
    pub fn dispatch_event_action(
        self: &std::sync::Arc<Self>,
        item_key: &str,
        op: &str,
    ) -> Result<(), Error> {
        if !self.is_enabled() {
            return Err(Error::NotFound { what: "calendar" });
        }
        if op == "create" {
            self.open_create_form()?;
            return Ok(());
        }
        let normalized_key = item_key
            .strip_prefix("calendar:")
            .filter(|s| s.starts_with("calendar:"))
            .unwrap_or(item_key);
        let ev = self
            .snapshot()
            .events
            .iter()
            .find(|e| e.item_key == normalized_key)
            .cloned()
            .ok_or(Error::NotFound {
                what: "calendar event",
            })?;
        let single_or_this = if ev.is_recurring() {
            WriteScope::ThisEvent
        } else {
            WriteScope::Single
        };
        match op {
            "edit" => {
                self.open_edit_form(&ev, single_or_this)?;
                Ok(())
            }
            "edit-all" => {
                self.open_edit_form(&ev, WriteScope::AllEvents)?;
                Ok(())
            }
            "delete" => self.start_delete_event(&ev, single_or_this, false),
            "delete-all" => self.start_delete_event(&ev, WriteScope::AllEvents, false),
            "delete-confirmed" => self.start_delete_event(&ev, single_or_this, true),
            "delete-all-confirmed" => self.start_delete_event(&ev, WriteScope::AllEvents, true),
            "accept" => self.start_respond_event(&ev, super::model::AttendeeResponse::Accepted),
            "tentative" => self.start_respond_event(&ev, super::model::AttendeeResponse::Tentative),
            "decline" => self.start_respond_event(&ev, super::model::AttendeeResponse::Declined),
            _ => Err(Error::InvalidArgument {
                what: "calendar action",
            }),
        }
    }

    fn start_delete_event(
        self: &std::sync::Arc<Self>,
        ev: &CalendarEvent,
        scope: WriteScope,
        already_confirmed: bool,
    ) -> Result<(), Error> {
        if !ev.can_delete() {
            return Err(Error::InvalidArgument {
                what: "event cannot be deleted",
            });
        }
        if !already_confirmed && ev.delete_requires_confirmation() {
            self.open_cancel_confirm_form(ev, scope)?;
            return Ok(());
        }
        self.enqueue_write(CalendarWriteJob::Delete {
            page_no: 0,
            item_key: ev.item_key.clone(),
            scope,
            is_meeting_cancel: ev.has_other_attendees(),
        });
        Ok(())
    }

    fn start_respond_event(
        self: &std::sync::Arc<Self>,
        ev: &CalendarEvent,
        response: super::model::AttendeeResponse,
    ) -> Result<(), Error> {
        if !ev.can_respond() {
            return Err(Error::InvalidArgument {
                what: "event is not an invitation",
            });
        }
        self.enqueue_write(CalendarWriteJob::Respond {
            item_key: ev.item_key.clone(),
            response,
        });
        Ok(())
    }

    pub(super) fn writable_calendar_options(&self) -> Vec<WritableCalendarOption> {
        let st = lock(&self.state);
        let acc_map: HashMap<i64, (&str, super::model::CalendarProvider)> = st
            .accounts
            .iter()
            .filter(|a| !a.removing)
            .filter_map(|a| {
                super::model::CalendarProvider::from_u32(a.provider)
                    .map(|p| (a.id, (a.address.as_str(), p)))
            })
            .collect();
        let mut out = Vec::new();
        for src in &st.sources {
            if !src.writable || !src.shown {
                continue;
            }
            let Some(&(addr, provider)) = acc_map.get(&src.account_id) else {
                continue;
            };
            let label = if addr.is_empty() {
                src.name.clone()
            } else {
                format!("{} ({addr})", src.name)
            };
            let supports_video = st
                .source_video_support
                .get(&src.id)
                .copied()
                .unwrap_or(provider != super::model::CalendarProvider::Icloud);
            out.push(WritableCalendarOption {
                calendar_id: u64::try_from(src.id).unwrap_or(0),
                provider,
                label,
                is_default: src.is_default,
                supports_video,
            });
        }
        out
    }

    pub(super) fn calendar_label_and_video(
        &self,
        calendar_id: u64,
        fallback_name: &str,
    ) -> (String, bool) {
        let cal_i64 = i64::try_from(calendar_id).unwrap_or(-1);
        let st = lock(&self.state);
        if let Some(src) = st.sources.iter().find(|s| s.id == cal_i64) {
            let acc = st.accounts.iter().find(|a| a.id == src.account_id);
            let provider = acc
                .and_then(|a| super::model::CalendarProvider::from_u32(a.provider))
                .unwrap_or(super::model::CalendarProvider::Google);
            let addr = acc.map_or("", |a| a.address.as_str());
            let label = if addr.is_empty() {
                src.name.clone()
            } else {
                format!("{} ({addr})", src.name)
            };
            let supports_video = st
                .source_video_support
                .get(&src.id)
                .copied()
                .unwrap_or(provider != super::model::CalendarProvider::Icloud);
            return (label, supports_video);
        }
        (fallback_name.to_owned(), false)
    }

    pub(super) fn locale_zone_and_id(
        &self,
    ) -> (Option<crate::plugins::calculator::zones::Zone>, String) {
        let st = lock(&self.state);
        let tz_id = st.local_tz_id.clone().unwrap_or_default();
        let zone = if tz_id.is_empty() {
            None
        } else {
            crate::plugins::calculator::zones::zone_by_id(&tz_id)
        };
        (zone, tz_id)
    }

    pub(super) fn post_show_page(&self, page_no: u32) {
        self.emit_notice(crate::notice::Notice::PluginAction {
            plugin: CALENDAR_NATIVE_OWNER.to_owned(),
            action: Action::ShowPage(format!("{CALENDAR_NATIVE_OWNER}\n{page_no}")),
            origin: crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
        });
    }

    pub(super) fn post_page_state(&self, page_no: u32) {
        self.emit_notice(crate::notice::Notice::PageState {
            plugin: CALENDAR_NATIVE_OWNER.to_owned(),
            page_no,
        });
    }

    pub(super) fn post_message(&self, message: &str) {
        self.emit_notice(crate::notice::Notice::PluginAction {
            plugin: CALENDAR_NATIVE_OWNER.to_owned(),
            action: Action::ShowMessage(message.to_owned()),
            origin: crate::abi::PLUGIN_ACTION_ORIGIN_SCOPE,
        });
    }

    fn emit_notice(&self, notice: crate::notice::Notice) {
        if self.is_closing() {
            return;
        }
        let cb = lock(&self.on_notice).clone();
        if let Some(cb) = cb {
            cb(notice);
        }
    }
}
