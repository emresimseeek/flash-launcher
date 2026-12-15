use std::io::{self, BufReader, Cursor, Read};

use serde_json::{Value, json};

use super::*;

fn reader(bytes: &[u8]) -> LineReader<Cursor<Vec<u8>>> {
    LineReader::new(Cursor::new(bytes.to_vec()))
}

fn host(bytes: &[u8]) -> Vec<Result<HostMessage, ReadError>> {
    let mut lines = reader(bytes);
    let mut out = Vec::new();
    while let Some(next) = lines.next_message::<HostMessage>() {
        out.push(next);
    }
    out
}

#[test]
fn every_host_message_round_trips() {
    let messages = [
        HostMessage::Config {
            journal: Some(r"C:\Data\taskbar-hidden.json".to_owned()),
            settings: json!({"dock": {"edge": "bottom"}}),
            watchdog: true,
        },
        HostMessage::Activity {
            activity: json!({"timer": {"running": true}}),
        },
        HostMessage::GameMode { on: true },
        HostMessage::RestoreTaskbar,
        HostMessage::Ping { seq: 7 },
        HostMessage::Quit,
    ];
    for message in messages {
        let line = encode(&message).unwrap_or_default();
        assert_eq!(line.last(), Some(&b'\n'));
        let decoded: HostMessage = decode(&line[..line.len() - 1]).unwrap_or(HostMessage::Quit);
        assert_eq!(decoded, message);
    }
}

#[test]
fn every_helper_message_round_trips() {
    let messages = [
        HelperMessage::Hello { pid: 42 },
        HelperMessage::Ready {
            surfaces: vec!["dock".to_owned()],
        },
        HelperMessage::Pong { seq: u64::MAX },
        HelperMessage::Action {
            name: "open_launcher".to_owned(),
            args: Value::Null,
        },
        HelperMessage::SettingsPatch {
            patch: json!({"pins": []}),
        },
        HelperMessage::State {
            taskbar_hidden: false,
            appbar_px: 0,
            surfaces: Vec::new(),
            top_px: 0,
        },
        HelperMessage::Fault {
            code: FaultCode::RestoreIncomplete,
        },
    ];
    for message in messages {
        let line = encode(&message).unwrap_or_default();
        let decoded: Result<HelperMessage, _> = decode(&line[..line.len() - 1]);
        assert_eq!(decoded, Ok(message));
    }
}

#[test]
fn the_wire_form_is_snake_case_with_type_and_version() {
    let line = encode(&HostMessage::GameMode { on: true }).unwrap_or_default();
    let value: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
    assert_eq!(value, json!({"t": "game_mode", "v": 1, "on": true}));

    let line = encode(&HelperMessage::Hello { pid: 9 }).unwrap_or_default();
    let value: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
    assert_eq!(value, json!({"t": "hello", "v": 1, "pid": 9}));

    let line = encode(&HelperMessage::State {
        taskbar_hidden: true,
        appbar_px: 48,
        surfaces: vec!["dock".to_owned()],
        top_px: 0,
    })
    .unwrap_or_default();
    let value: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
    assert_eq!(
        value,
        json!({"t": "state", "v": 1, "taskbar_hidden": true, "appbar_px": 48, "surfaces": ["dock"], "top_px": 0})
    );

    let line = encode(&HelperMessage::Fault {
        code: FaultCode::ExplorerHung,
    })
    .unwrap_or_default();
    assert_eq!(
        line,
        b"{\"code\":\"explorer_hung\",\"t\":\"fault\",\"v\":1}\n"
    );
}

#[test]
fn the_lines_the_csharp_host_writes_decode() {
    // Byte-for-byte what Flash.Kit's ShellHelperProtocol writes.
    let got = host(
        b"{\"t\":\"ping\",\"v\":1,\"seq\":3}\n{\"t\":\"quit\",\"v\":1}\n{\"t\":\"restore_taskbar\",\"v\":1}\n",
    );
    assert_eq!(
        got,
        vec![
            Ok(HostMessage::Ping { seq: 3 }),
            Ok(HostMessage::Quit),
            Ok(HostMessage::RestoreTaskbar)
        ]
    );
    let got = host(
        b"{\"t\":\"config\",\"v\":1}\n{\"t\":\"config\",\"v\":1,\"journal\":\"C:\\\\Data\\\\taskbar-hidden.json\"}\n{\"t\":\"game_mode\",\"v\":1,\"on\":true}\n",
    );
    assert_eq!(
        got,
        vec![
            Ok(HostMessage::Config {
                journal: None,
                settings: Value::Null,
                watchdog: false,
            }),
            Ok(HostMessage::Config {
                journal: Some(r"C:\Data\taskbar-hidden.json".to_owned()),
                settings: Value::Null,
                watchdog: false,
            }),
            Ok(HostMessage::GameMode { on: true }),
        ]
    );
}

#[test]
fn bad_lines_are_reported_and_the_stream_goes_on() {
    let got = host(
        b"not json\n[1,2]\n{\"v\":1}\n{\"t\":\"ping\",\"seq\":1}\n{\"t\":\"ping\",\"v\":2,\"seq\":1}\n{\"t\":\"warp\",\"v\":1}\n{\"t\":\"ping\",\"v\":1,\"seq\":\"x\"}\n{\"t\":\"ping\",\"v\":1,\"seq\":5}\n",
    );
    assert_eq!(
        got,
        vec![
            Err(ReadError::Malformed),
            Err(ReadError::Malformed),
            Err(ReadError::Malformed),
            Err(ReadError::UnsupportedVersion),
            Err(ReadError::UnsupportedVersion),
            Err(ReadError::UnknownType),
            Err(ReadError::Malformed),
            Ok(HostMessage::Ping { seq: 5 }),
        ]
    );
}

#[test]
fn an_overlong_line_is_skipped_whole() {
    let mut bytes = vec![b'x'; 40];
    bytes.extend_from_slice(b"\n{\"t\":\"quit\",\"v\":1}\n");
    let mut lines = LineReader::with_limit(Cursor::new(bytes), 32);
    assert_eq!(
        lines.next_message::<HostMessage>(),
        Some(Err(ReadError::TooLong))
    );
    assert_eq!(
        lines.next_message::<HostMessage>(),
        Some(Ok(HostMessage::Quit))
    );
    assert_eq!(lines.next_message::<HostMessage>(), None);
}

#[test]
fn an_overlong_line_across_many_reads_never_buffers_past_the_cap() {
    // A one-byte buffer forces a fill per byte, the worst case for the accumulation.
    let mut bytes = vec![b'y'; 10_000];
    bytes.extend_from_slice(b"\n{\"t\":\"ping\",\"v\":1,\"seq\":1}");
    let mut lines = LineReader::with_limit(BufReader::with_capacity(1, Cursor::new(bytes)), 64);
    assert_eq!(
        lines.next_line().map(|l| l.map(<[u8]>::len)),
        Some(Err(ReadError::TooLong))
    );
    assert!(lines.line.capacity() <= 128);
    assert_eq!(
        lines.next_message::<HostMessage>(),
        Some(Ok(HostMessage::Ping { seq: 1 }))
    );
}

#[test]
fn an_overlong_last_line_without_newline_is_too_long_then_eof() {
    let mut lines = LineReader::with_limit(Cursor::new(vec![b'z'; 100]), 10);
    assert_eq!(
        lines.next_line().map(|l| l.map(<[u8]>::len)),
        Some(Err(ReadError::TooLong))
    );
    assert!(lines.next_line().is_none());
}

#[test]
fn blank_lines_crlf_and_a_final_line_without_newline() {
    let got = host(b"\n\r\n   \n{\"t\":\"ping\",\"v\":1,\"seq\":1}\r\n{\"t\":\"quit\",\"v\":1}");
    assert_eq!(
        got,
        vec![Ok(HostMessage::Ping { seq: 1 }), Ok(HostMessage::Quit)]
    );
}

#[test]
fn empty_input_is_eof() {
    assert_eq!(host(b""), Vec::new());
    assert_eq!(host(b"\n\n"), Vec::new());
}

#[test]
fn invalid_utf8_is_malformed() {
    assert_eq!(
        host(b"{\"t\":\"\xff\",\"v\":1}\n"),
        vec![Err(ReadError::Malformed)]
    );
}

struct Failing;

impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }
}

#[test]
fn a_failing_stream_is_an_io_error() {
    let mut lines = LineReader::new(BufReader::new(Failing));
    assert_eq!(
        lines.next_line().map(|l| l.map(<[u8]>::len)),
        Some(Err(ReadError::Io(io::ErrorKind::BrokenPipe)))
    );
}

struct Interrupted {
    once: bool,
    rest: Cursor<Vec<u8>>,
}

impl Read for Interrupted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.once {
            self.once = false;
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        self.rest.read(buf)
    }
}

#[test]
fn an_interrupted_read_is_retried() {
    let inner = Interrupted {
        once: true,
        rest: Cursor::new(b"{\"t\":\"quit\",\"v\":1}\n".to_vec()),
    };
    let mut lines = LineReader::new(BufReader::new(inner));
    assert_eq!(
        lines.next_message::<HostMessage>(),
        Some(Ok(HostMessage::Quit))
    );
}

#[test]
fn every_read_error_maps_to_a_fault() {
    assert_eq!(ReadError::TooLong.fault(), FaultCode::LineTooLong);
    assert_eq!(ReadError::Malformed.fault(), FaultCode::MalformedLine);
    assert_eq!(
        ReadError::UnsupportedVersion.fault(),
        FaultCode::UnsupportedVersion
    );
    assert_eq!(ReadError::UnknownType.fault(), FaultCode::UnknownMessage);
    assert_eq!(
        ReadError::Io(io::ErrorKind::UnexpectedEof).fault(),
        FaultCode::MalformedLine
    );
}

#[test]
fn write_message_flushes_one_line() {
    let mut out = Vec::new();
    assert!(write_message(&mut out, &HelperMessage::Pong { seq: 1 }).is_ok());
    assert_eq!(out, b"{\"seq\":1,\"t\":\"pong\",\"v\":1}\n");
    let mut lines = LineReader::new(out.as_slice());
    assert!(lines.next_line().is_some());
    assert!(lines.next_line().is_none());
}

#[test]
fn a_byte_order_mark_opening_the_stream_is_skipped_once() {
    let got = host(b"\xEF\xBB\xBF{\"t\":\"quit\",\"v\":1}\n\xEF\xBB\xBF{\"t\":\"quit\",\"v\":1}\n");
    assert_eq!(got, vec![Ok(HostMessage::Quit), Err(ReadError::Malformed)]);
}
