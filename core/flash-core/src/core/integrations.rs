//! Core methods for the Projects and Obsidian integrations: app-supplied Xcode paths, explicit
//! scope release, and the test-only integration home override.

use std::path::PathBuf;

use crate::abi::{BookmarkSource, MAX_APP_STRING_BYTES, ProjectSource, Scope};
use crate::error::Error;
use crate::plugins::browsers::SuppliedBookmark;
use crate::plugins::browsers::limits::{
    MAX_BOOKMARK_ID_BYTES, MAX_SUPPLIED_BOOKMARKS, MAX_URL_BYTES,
};
use crate::plugins::browsers::readers::has_control_char;
use crate::plugins::files;

use super::Core;

impl Core {
    /// Supplies app-read project paths for `source` (currently [`ProjectSource::Xcode`]).
    ///
    /// Accepts up to 64 clean absolute paths of at most 4096 bytes each. When the Projects scope
    /// is open, the paths are merged into the running or completed load; when the scope is closed,
    /// disabled, or the integrations flag is off, the supply is accepted and dropped.
    pub fn projects_supply(&self, source: ProjectSource, paths: &[&str]) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if paths.len() > files::MAX_BLOCKED {
            return Err(Error::InvalidArgument {
                what: "paths.count",
            });
        }
        if paths.iter().any(|p| {
            p.is_empty() || p.len() > files::MAX_CHANGE_PATH_BYTES || !files::is_clean_absolute(p)
        }) {
            return Err(Error::InvalidArgument { what: "paths.path" });
        }
        let ProjectSource::Xcode = source;
        if let Some(projects) = &self.projects {
            let owned: Vec<String> = paths.iter().map(|s| (*s).to_owned()).collect();
            projects.supply_xcode(owned);
        }
        Ok(())
    }

    /// Supplies app-read bookmarks for `source` (currently [`BookmarkSource::Safari`]).
    ///
    /// Accepts up to `MAX_SUPPLIED_BOOKMARKS` valid records. When `Scope::Bookmarks` is loading
    /// or open, the records are merged into the scope's RAM-only view; otherwise they are dropped.
    pub fn bookmarks_supply(
        &self,
        source: BookmarkSource,
        records: &[SuppliedBookmark],
    ) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if records.len() > MAX_SUPPLIED_BOOKMARKS {
            return Err(Error::InvalidArgument {
                what: "records.count",
            });
        }
        for rec in records {
            if rec.id.is_empty()
                || rec.id.len() > MAX_BOOKMARK_ID_BYTES
                || has_control_char(&rec.id)
            {
                return Err(Error::InvalidArgument { what: "records.id" });
            }
            if rec.url.len() > MAX_URL_BYTES || has_control_char(&rec.url) {
                return Err(Error::InvalidArgument {
                    what: "records.url",
                });
            }
            if rec.title.len() > MAX_APP_STRING_BYTES || has_control_char(&rec.title) {
                return Err(Error::InvalidArgument {
                    what: "records.title",
                });
            }
            // LF is permitted as the folder path separator; other control bytes are refused.
            if rec.folder.len() > MAX_APP_STRING_BYTES
                || rec
                    .folder
                    .bytes()
                    .any(|b| (b < 0x20 && b != b'\n') || b == 0x7F)
            {
                return Err(Error::InvalidArgument {
                    what: "records.folder",
                });
            }
        }
        let BookmarkSource::Safari = source;
        if let Some(bookmarks) = &self.bookmarks {
            bookmarks.supply_safari(records.to_vec());
        }
        Ok(())
    }

    /// Tells the core that the panel left `scope` (Esc, Backspace on empty, or hide while in it).
    ///
    /// Releases any on-demand loaded list for `scope` off the caller's thread and cancels a
    /// running load. For scopes without on-demand lists this is a fast no-op. Allowed inside the
    /// event callback.
    pub fn scope_left(&self, scope: Scope) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        match scope {
            Scope::Projects => {
                if let Some(projects) = &self.projects {
                    projects.leave_scope();
                }
            }
            Scope::Obsidian => {
                if let Some(obsidian) = &self.obsidian {
                    obsidian.leave_scope();
                }
            }
            Scope::BrowserHistory => {
                if let Some(browser_history) = &self.browser_history {
                    browser_history.leave_scope();
                }
            }
            Scope::Bookmarks => {
                if let Some(bookmarks) = &self.bookmarks {
                    bookmarks.leave_scope();
                }
            }
            Scope::IpAddresses => {
                if let Some(ip_addresses) = &self.ip_addresses {
                    crate::plugin::Plugin::scope_left(ip_addresses.as_ref(), Scope::IpAddresses);
                }
            }
            Scope::Store | Scope::StoreSource | Scope::StorePublish => {
                if let Some(store) = &self.store {
                    store.on_scope_left(scope);
                }
            }
            Scope::WebHistory => {
                if let Some(web_history) = &self.web_history {
                    web_history.drop_view();
                }
            }
            Scope::BrowserTabs => {
                if let Some(browser_tabs) = &self.browser_tabs {
                    browser_tabs.leave_scope();
                }
            }
            Scope::Screenshots => {
                if let Some(screenshots) = &self.screenshots {
                    screenshots.clear_view();
                }
            }
            Scope::Contacts
            | Scope::Reminders
            | Scope::ReminderAdd
            | Scope::AppNotes
            | Scope::AppNoteCreate => {
                self.personal.clear_on_leave(scope);
            }
            Scope::GitRepos | Scope::SshHosts => {
                self.pack16_a.leave_scope(scope);
            }
            Scope::Docker => {
                self.pack16_c.leave_scope(scope);
            }
            Scope::ShortcutCheatsheet | Scope::Otp => {
                self.pack16_e.leave_scope(scope);
            }
            _ => {}
        }
        Ok(())
    }

    /// Releases on-demand integration lists when navigating to another scope or home.
    pub(super) fn release_other_integration_scopes(&self, entering: Scope) {
        if entering != Scope::Projects
            && let Some(projects) = &self.projects
        {
            projects.leave_scope();
        }
        if entering != Scope::Obsidian
            && let Some(obsidian) = &self.obsidian
        {
            obsidian.leave_scope();
        }
        if entering != Scope::BrowserHistory
            && let Some(browser_history) = &self.browser_history
        {
            browser_history.leave_scope();
        }
        if entering != Scope::Bookmarks
            && let Some(bookmarks) = &self.bookmarks
        {
            bookmarks.leave_scope();
        }
        if entering != Scope::WebHistory
            && let Some(web_history) = &self.web_history
        {
            web_history.drop_view();
        }
        if entering != Scope::BrowserTabs
            && let Some(browser_tabs) = &self.browser_tabs
        {
            browser_tabs.leave_scope();
        }
        if entering != Scope::Screenshots
            && let Some(screenshots) = &self.screenshots
        {
            screenshots.clear_view();
        }
        self.personal.clear_on_enter(entering);
        if !matches!(
            entering,
            Scope::Store | Scope::StoreSource | Scope::StorePublish
        ) && let Some(store) = &self.store
        {
            store.on_scope_left(Scope::Store);
        }
        self.pack16_a.leave_other_scopes(entering);
        self.pack16_c.leave_other_scopes(entering);
        self.pack16_e.leave_other_scopes(entering);
    }

    /// Test hook: sets the home folder that the Projects and Obsidian readers treat as `<home>`.
    pub fn set_integration_home(&self, home: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if home.is_empty() || home.len() > files::MAX_CHANGE_PATH_BYTES {
            return Err(Error::InvalidArgument { what: "home" });
        }
        let path = PathBuf::from(home);
        if let Some(projects) = &self.projects {
            projects.set_home_override(path.clone());
        }
        if let Some(obsidian) = &self.obsidian {
            obsidian.set_home_override(path.clone());
        }
        if let Some(browser_history) = &self.browser_history {
            browser_history.set_home_override(path.clone());
        }
        if let Some(bookmarks) = &self.bookmarks {
            bookmarks.set_home_override(path.clone());
        }
        self.pack16_a.set_integration_home(path);
        Ok(())
    }
}
