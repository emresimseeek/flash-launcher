//! Apple iCloud `CalDAV` write client: `PUT` with `If-None-Match: *` (create), `GET` + minimal
//! edit + `PUT` with `If-Match` and single `412` retry (edit / `EXDATE` delete-this / `PARTSTAT`),
//! and `DELETE` with `If-Match` (delete single or series).

use super::caldav::basic_auth_header;
use super::ics::parse_ics;
use super::ics_write::{
    build_new_ics, delete_ics_occurrence_exdate, edit_ics_master, edit_ics_occurrence,
    serialize_ics, update_ics_partstat,
};
use super::model::{
    AttendeeResponse, CalendarEvent, CalendarProvider, CalendarReason, ICS_RESOURCE_BYTES,
};
use super::transport::{CalendarTransport, is_allowed_provider_url};
use super::write_types::{EventDraft, EventPatch, WriteError, WriteScope};

const CONFLICT_MESSAGE: &str = "This event changed somewhere else. Close and try again.";

/// Creates a new iCloud `CalDAV` event resource via `PUT <calendar_href>/<uid>.ics` with
/// `If-None-Match: *` (RFC 4791 section 5.3.2), retrying once on a dropped network reply.
pub fn create_event(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
    calendar_href: &str,
    uid: &str,
    now_s: i64,
    draft: &EventDraft,
) -> Result<(), WriteError> {
    let base = calendar_href.trim_end_matches('/');
    let url = format!("{base}/{uid}.ics");
    if !is_allowed_provider_url(CalendarProvider::Icloud, &url) {
        return Err(WriteError::Network(CalendarReason::Server));
    }
    let ics = build_new_ics(uid, now_s, user, draft);
    let auth = basic_auth_header(user, password);
    let headers = [
        ("Authorization", auth.as_str()),
        ("Content-Type", "text/calendar; charset=utf-8"),
        ("If-None-Match", "*"),
    ];

    let (reply, retried) = match transport.send(
        CalendarProvider::Icloud,
        "PUT",
        &url,
        &headers,
        Some(ics.as_bytes()),
        ICS_RESOURCE_BYTES,
    ) {
        Ok(r) => (r, false),
        Err(err) if err.reason == CalendarReason::Offline => (
            transport
                .send(
                    CalendarProvider::Icloud,
                    "PUT",
                    &url,
                    &headers,
                    Some(ics.as_bytes()),
                    ICS_RESOURCE_BYTES,
                )
                .map_err(|e| WriteError::Network(e.reason))?,
            true,
        ),
        Err(err) => return Err(WriteError::Network(err.reason)),
    };
    // 412 on retry of `If-None-Match: *` means the initial create already succeeded.
    if retried && reply.status == 412 {
        return Ok(());
    }
    check_caldav_write_status(reply.status, reply.header("retry-after"))
}

/// Edits an iCloud `CalDAV` event resource (`GET` + minimal tree edit + `PUT` with `If-Match`,
/// with a single `412` re-read retry).
pub fn edit_event(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
    event: &CalendarEvent,
    scope: WriteScope,
    patch: &EventPatch,
    now_s: i64,
) -> Result<(), WriteError> {
    if patch.is_empty() {
        return Ok(());
    }
    let href = &event.href;
    if href.is_empty() || !is_allowed_provider_url(CalendarProvider::Icloud, href) {
        return Err(WriteError::FormError(
            "iCloud refused this event.".to_owned(),
        ));
    }
    edit_resource_with_retry(
        transport,
        user,
        password,
        href,
        &event.etag,
        |roots| match scope {
            WriteScope::ThisEvent => edit_ics_occurrence(roots, event, patch, user, now_s),
            WriteScope::Single | WriteScope::AllEvents => {
                edit_ics_master(roots, patch, user, now_s)
            }
        },
    )
}

/// Deletes an iCloud `CalDAV` event:
/// - `Single` or `AllEvents`: `DELETE <href>` with `If-Match` (single `412` re-read retry).
/// - `ThisEvent`: `GET` -> add `EXDATE` & remove override -> `PUT` with `If-Match` (single `412` retry).
pub fn delete_event(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
    event: &CalendarEvent,
    scope: WriteScope,
    now_s: i64,
) -> Result<(), WriteError> {
    let href = &event.href;
    if href.is_empty() || !is_allowed_provider_url(CalendarProvider::Icloud, href) {
        return Err(WriteError::FormError(
            "iCloud refused this event.".to_owned(),
        ));
    }
    if scope == WriteScope::ThisEvent {
        return edit_resource_with_retry(transport, user, password, href, &event.etag, |roots| {
            delete_ics_occurrence_exdate(roots, event, now_s)
        });
    }
    let auth = basic_auth_header(user, password);
    let mut etag = event.etag.clone();
    for attempt in 0..2 {
        let mut headers = vec![("Authorization", auth.as_str())];
        if !etag.is_empty() {
            headers.push(("If-Match", etag.as_str()));
        }
        let reply = transport
            .send(
                CalendarProvider::Icloud,
                "DELETE",
                href,
                &headers,
                None,
                ICS_RESOURCE_BYTES,
            )
            .map_err(|e| WriteError::Network(e.reason))?;
        if reply.status == 412 {
            if attempt == 0 {
                let (_, fresh_etag) = fetch_resource(transport, &auth, href)?;
                etag = fresh_etag;
                continue;
            }
            return Err(WriteError::FormError(CONFLICT_MESSAGE.to_owned()));
        }
        return check_caldav_write_status(reply.status, reply.header("retry-after"));
    }
    Err(WriteError::FormError(CONFLICT_MESSAGE.to_owned()))
}

/// Responds to an iCloud `CalDAV` invitation by updating `PARTSTAT` on the account's own `ATTENDEE`
/// line and writing the resource back with `If-Match` (single `412` retry).
pub fn respond_event(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
    event: &CalendarEvent,
    response: AttendeeResponse,
    now_s: i64,
) -> Result<(), WriteError> {
    let href = &event.href;
    if href.is_empty() || !is_allowed_provider_url(CalendarProvider::Icloud, href) {
        return Err(WriteError::FormError(
            "iCloud refused this event.".to_owned(),
        ));
    }
    edit_resource_with_retry(transport, user, password, href, &event.etag, |roots| {
        update_ics_partstat(roots, event, user, response, now_s)
    })
}

fn edit_resource_with_retry<F>(
    transport: &dyn CalendarTransport,
    user: &str,
    password: &str,
    href: &str,
    fallback_etag: &str,
    mutate: F,
) -> Result<(), WriteError>
where
    F: Fn(&mut [super::ics::IcsComponent]) -> bool,
{
    let auth = basic_auth_header(user, password);
    for attempt in 0..2 {
        let (body, fetched_etag) = fetch_resource(transport, &auth, href)?;
        let etag = if fetched_etag.is_empty() {
            fallback_etag.to_owned()
        } else {
            fetched_etag
        };
        let mut roots =
            parse_ics(&body).map_err(|_| WriteError::Network(CalendarReason::Server))?;
        if !mutate(&mut roots) {
            return Err(WriteError::FormError(
                "iCloud refused this event.".to_owned(),
            ));
        }
        let updated_ics = serialize_ics(&roots);
        let mut headers = vec![
            ("Authorization", auth.as_str()),
            ("Content-Type", "text/calendar; charset=utf-8"),
        ];
        if !etag.is_empty() {
            headers.push(("If-Match", etag.as_str()));
        }
        let put_reply = transport
            .send(
                CalendarProvider::Icloud,
                "PUT",
                href,
                &headers,
                Some(updated_ics.as_bytes()),
                ICS_RESOURCE_BYTES,
            )
            .map_err(|e| WriteError::Network(e.reason))?;
        if put_reply.status == 412 {
            if attempt == 0 {
                continue;
            }
            return Err(WriteError::FormError(CONFLICT_MESSAGE.to_owned()));
        }
        return check_caldav_write_status(put_reply.status, put_reply.header("retry-after"));
    }
    Err(WriteError::FormError(CONFLICT_MESSAGE.to_owned()))
}

fn fetch_resource(
    transport: &dyn CalendarTransport,
    auth: &str,
    href: &str,
) -> Result<(Vec<u8>, String), WriteError> {
    let headers = [("Authorization", auth)];
    let reply = transport
        .get(CalendarProvider::Icloud, href, &headers, ICS_RESOURCE_BYTES)
        .map_err(|e| WriteError::Network(e.reason))?;
    check_caldav_write_status(reply.status, reply.header("retry-after"))?;
    let etag = reply.header("etag").unwrap_or("").to_owned();
    Ok((reply.body, etag))
}

fn check_caldav_write_status(status: u16, retry_after: Option<&str>) -> Result<(), WriteError> {
    match status {
        200..=299 => Ok(()),
        401 => Err(WriteError::Unauthorized),
        403 => Err(WriteError::FormError(
            "You can't change events in this calendar.".to_owned(),
        )),
        404 => Err(WriteError::NotFound),
        409 => Err(WriteError::FormError(
            "iCloud refused this event.".to_owned(),
        )),
        412 => Err(WriteError::FormError(CONFLICT_MESSAGE.to_owned())),
        429 | 503 => {
            let delay = retry_after.and_then(|s| s.trim().parse::<u64>().ok());
            Err(WriteError::RateLimited(delay))
        }
        _ => Err(WriteError::Network(CalendarReason::Server)),
    }
}
