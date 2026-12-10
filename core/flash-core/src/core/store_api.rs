//! Core public API methods for the in-app Plugin Store.

use std::path::Path;

use crate::error::Error;
use crate::lists_plugin::{StoreDetailLine, encode_store_detail};
use crate::results::AlignedBytes;

use super::Core;

impl Core {
    /// Returns typed detail lines for a store entry, source file, or submission (`item_key`).
    /// Reads RAM only and never blocks on disk or network.
    pub fn store_detail(&self, item_key: &str) -> Result<Vec<StoreDetailLine>, Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.store_enabled {
            return Err(Error::InvalidArgument { what: "store" });
        }
        let Some(store) = &self.store else {
            return Err(Error::NotFound { what: "store" });
        };
        store.detail_lines(item_key)
    }

    /// Encodes `store_detail(item_key)` into a `FLASH_LIST_KIND_STORE_DETAIL` list block.
    pub fn store_detail_list(&self, item_key: &str) -> Result<AlignedBytes, Error> {
        let lines = self.store_detail(item_key)?;
        encode_store_detail(&lines)
    }

    /// Walks `folder`, runs plugin checks, and encodes a publish draft for `"store-publish"`.
    /// Blocks on filesystem I/O; never call on the UI thread.
    pub fn store_publish_prepare(&self, folder: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        if !self.store_enabled {
            return Err(Error::InvalidArgument { what: "store" });
        }
        let Some(store) = &self.store else {
            return Err(Error::NotFound { what: "store" });
        };
        store.publish_prepare(Path::new(folder))
    }

    /// Test hook: redirects store index/blob fetches to a local fixture folder and pins its root key.
    pub fn test_set_store_source(&self, folder: &str, root_key_hex: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let Some(store) = &self.store else {
            return Err(Error::NotFound { what: "store" });
        };
        store.test_set_source(folder, root_key_hex)
    }

    /// Enqueues a background store task triggered by `Action::StoreTask`.
    pub(super) fn enqueue_store_task(&self, task: &str) {
        let Some(store) = &self.store else {
            return;
        };
        match task {
            "check" => store
                .runtime()
                .enqueue(crate::store::worker::StoreCommand::Check { forced: true }),
            "publish" => {
                store
                    .runtime()
                    .enqueue(crate::store::worker::StoreCommand::UploadDraft {
                        bearer_token: String::new(),
                    });
            }
            "refresh" => {
                store
                    .runtime()
                    .enqueue(crate::store::worker::StoreCommand::RefreshSubmissions {
                        bearer_token: String::new(),
                    });
            }
            _ => {}
        }
    }

    /// Returns whether the `flash.store` background worker thread is currently running.
    #[must_use]
    pub fn store_is_worker_running(&self) -> bool {
        self.store
            .as_ref()
            .is_some_and(|s| s.runtime().is_worker_running())
    }

    /// Uploads the currently prepared publish draft using `bearer_token`.
    pub fn store_upload_draft(&self, bearer_token: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let Some(store) = &self.store else {
            return Err(Error::NotFound { what: "store" });
        };
        store.upload_draft(bearer_token);
        Ok(())
    }

    /// Refreshes persisted publish submissions using `bearer_token`.
    pub fn store_refresh_submissions(&self, bearer_token: &str) -> Result<(), Error> {
        self.refuse_when_closing()?;
        let Some(store) = &self.store else {
            return Err(Error::NotFound { what: "store" });
        };
        store.refresh_submissions(bearer_token);
        Ok(())
    }
}
