//! Safe ScreenCast recording pipeline: `gst-launch-1.0 pipewiresrc fd=0 -> pnmenc -> fdsink`
//! bridged into `ffmpeg` (MP4 H.264 or animated GIF). Always stops cleanly and leaves zero zombies.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::portal::PortalStream;

const BRIDGE_BUF_BYTES: usize = 64 * 1024;
const FFMPEG_FINISH_TIMEOUT: Duration = Duration::from_secs(20);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_COLLISION_ATTEMPTS: usize = 999;

/// Output container format for screen recordings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecorderFormat {
    Mp4,
    Gif,
}

impl RecorderFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Gif => "gif",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4 (H.264)",
            Self::Gif => "GIF",
        }
    }
}

/// Optional center-crop preset applied in `ffmpeg`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecorderRegion {
    FullStream,
    Center960x540,
    Center640x480,
}

impl RecorderRegion {
    pub const fn title(self) -> &'static str {
        match self {
            Self::FullStream => "Portal Pick",
            Self::Center960x540 => "Center 960\u{00D7}540",
            Self::Center640x480 => "Center 640\u{00D7}480",
        }
    }
}

/// Checks whether the required external tools and GStreamer elements are available.
pub fn check_dependencies() -> Result<(), String> {
    if !command_exists("gst-launch-1.0") || !gst_element_exists("pipewiresrc") {
        return Err(
            "Install gstreamer, gst-plugin-pipewire, and ffmpeg (or wf-recorder as an alternative) to record the screen.".to_owned(),
        );
    }
    if !gst_element_exists("pnmenc") {
        return Err(
            "Install gst-plugins-good (pnmenc) and ffmpeg (or wf-recorder) to record the screen."
                .to_owned(),
        );
    }
    if !command_exists("ffmpeg") {
        return Err("Install ffmpeg (or wf-recorder) to encode screen recordings.".to_owned());
    }
    Ok(())
}

fn command_exists(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn gst_element_exists(name: &str) -> bool {
    Command::new("gst-inspect-1.0")
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Picks a collision-free output path under `$XDG_VIDEOS_DIR` / `~/Videos` (or `~/Pictures`).
pub fn allocate_output_path(format: RecorderFormat) -> Result<PathBuf, String> {
    let base_dir = gtk4::glib::user_special_dir(gtk4::glib::UserDirectory::Videos)
        .or_else(|| gtk4::glib::user_special_dir(gtk4::glib::UserDirectory::Pictures))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .ok_or_else(|| "Could not determine output folder for recording.".to_owned())?;
    if let Err(e) = std::fs::create_dir_all(&base_dir) {
        return Err(format!("Could not create recording folder: {e}"));
    }
    let stamp = gtk4::glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%Y%m%d-%H%M%S").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "recording".to_owned());
    let ext = format.extension();
    for attempt in 0..=MAX_COLLISION_ATTEMPTS {
        let name = if attempt == 0 {
            format!("flash-recording-{stamp}.{ext}")
        } else {
            format!("flash-recording-{stamp}-{attempt}.{ext}")
        };
        let path = base_dir.join(name);
        if !path.exists() {
            return Ok(path);
        }
    }
    Err("Could not allocate a unique recording filename.".to_owned())
}

/// Builds the `ffmpeg` filtergraph for `format` and `region`.
pub fn build_ffmpeg_filter(format: RecorderFormat, region: RecorderRegion) -> String {
    let crop = match region {
        RecorderRegion::FullStream => None,
        RecorderRegion::Center960x540 => Some("crop='min(960,iw)':'min(540,ih)'"),
        RecorderRegion::Center640x480 => Some("crop='min(640,iw)':'min(480,ih)'"),
    };
    match (format, crop) {
        (RecorderFormat::Gif, Some(c)) => format!(
            "{c},scale='min(960,iw)':-2:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=256[p];[s1][p]paletteuse=dither=bayer"
        ),
        (RecorderFormat::Gif, None) => {
            "scale='min(960,iw)':-2:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=256[p];[s1][p]paletteuse=dither=bayer"
                .to_owned()
        }
        (RecorderFormat::Mp4, Some(c)) => format!("{c},scale='trunc(iw/2)*2':'trunc(ih/2)*2'"),
        (RecorderFormat::Mp4, None) => "scale='trunc(iw/2)*2':'trunc(ih/2)*2'".to_owned(),
    }
}

/// Outcome returned when a recording session finishes finalizing.
pub struct RecordingOutput {
    pub path: PathBuf,
    pub bytes: u64,
}

/// Live recording session handle. Stopping kills `gst-launch-1.0` so `ffmpeg.stdin` hits EOF
/// and finalizes a playable MP4/GIF file cleanly.
pub struct ActivePipeline {
    stop_flag: Arc<AtomicBool>,
    gst_child: Arc<Mutex<Option<Child>>>,
    worker: Option<JoinHandle<Result<RecordingOutput, String>>>,
}

impl ActivePipeline {
    pub fn start(
        portal: PortalStream,
        output_path: PathBuf,
        format: RecorderFormat,
        region: RecorderRegion,
        fps: u32,
        max_duration: Duration,
        on_done: impl FnOnce(Result<RecordingOutput, String>) + Send + 'static,
    ) -> Result<Self, String> {
        let pipeline_caps = format!("video/x-raw,format=RGB,framerate={fps}/1");
        let node_prop = format!("path={}", portal.node_id);
        let mut gst = Command::new("gst-launch-1.0")
            .args([
                "-q",
                "-e",
                "pipewiresrc",
                "fd=0",
                &node_prop,
                "do-timestamp=true",
                // A still screen sends no frames; repeating the last one keeps the time right and
                // lets the reader below see its deadline.
                "keepalive-time=100",
                "!",
                "videoconvert",
                "!",
                "videorate",
                "!",
                &pipeline_caps,
                "!",
                "pnmenc",
                "!",
                "fdsink",
                "fd=1",
            ])
            .stdin(Stdio::from(portal.pw_fd))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not start gst-launch-1.0: {e}"))?;

        let mut gst_stdout = gst
            .stdout
            .take()
            .ok_or_else(|| "gst-launch-1.0 stdout pipe unavailable.".to_owned())?;

        let vf = build_ffmpeg_filter(format, region);
        let fps_s = fps.to_string();
        let mut ff_cmd = Command::new("ffmpeg");
        ff_cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "image2pipe",
            "-vcodec",
            "ppm",
            "-framerate",
            &fps_s,
            "-i",
            "pipe:0",
            "-vf",
            &vf,
        ]);
        match format {
            RecorderFormat::Mp4 => {
                ff_cmd.args([
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-crf",
                    "23",
                    "-pix_fmt",
                    "yuv420p",
                    "-movflags",
                    "+faststart",
                ]);
            }
            RecorderFormat::Gif => {
                ff_cmd.args(["-loop", "0"]);
            }
        }
        ff_cmd
            .arg(&output_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let mut ffmpeg = match ff_cmd.spawn() {
            Ok(child) => child,
            Err(e) => {
                let _ = gst.kill();
                let _ = gst.wait();
                return Err(format!("Could not start ffmpeg: {e}"));
            }
        };
        let mut ff_stdin = match ffmpeg.stdin.take() {
            Some(s) => s,
            None => {
                let _ = gst.kill();
                let _ = gst.wait();
                let _ = ffmpeg.kill();
                let _ = ffmpeg.wait();
                return Err("ffmpeg stdin pipe unavailable.".to_owned());
            }
        };

        let portal_session = portal.session;
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_for_worker = Arc::clone(&stop_flag);
        let gst_arc = Arc::new(Mutex::new(Some(gst)));
        let gst_for_worker = Arc::clone(&gst_arc);

        let worker = thread::Builder::new()
            .name("flash-rec-pipe".to_owned())
            .spawn(move || {
                // Keep the ScreenCast portal session open for the entire lifetime of gst-launch-1.0.
                let _session = portal_session;
                let deadline = Instant::now() + max_duration;
                let mut buf = vec![0u8; BRIDGE_BUF_BYTES];
                let mut total_bytes = 0u64;
                while !stop_for_worker.load(Ordering::Relaxed) && Instant::now() < deadline {
                    match gst_stdout.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            total_bytes += n as u64;
                            if ff_stdin.write_all(&buf[..n]).is_err() {
                                break;
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                // Close ffmpeg stdin first so it flushes trailers / moov atom cleanly.
                let _ = ff_stdin.flush();
                drop(ff_stdin);

                // Ensure gst-launch-1.0 is stopped and reaped.
                if let Ok(mut guard) = gst_for_worker.lock()
                    && let Some(mut child) = guard.take()
                {
                    let _ = child.kill();
                    let _ = child.wait();
                }

                // Wait for ffmpeg to finalize within the deadline.
                let ff_deadline = Instant::now() + FFMPEG_FINISH_TIMEOUT;
                let ff_ok = loop {
                    match ffmpeg.try_wait() {
                        Ok(Some(st)) => break st.success(),
                        Ok(None) => {
                            if Instant::now() >= ff_deadline {
                                let _ = ffmpeg.kill();
                                let _ = ffmpeg.wait();
                                break false;
                            }
                            thread::sleep(POLL_INTERVAL);
                        }
                        Err(_) => {
                            let _ = ffmpeg.kill();
                            let _ = ffmpeg.wait();
                            break false;
                        }
                    }
                };

                let result = if total_bytes == 0 {
                    let _ = std::fs::remove_file(&output_path);
                    Err("No frames were captured from the ScreenCast stream.".to_owned())
                } else if !ff_ok {
                    Err("ffmpeg failed while finalizing the recording.".to_owned())
                } else {
                    match std::fs::metadata(&output_path) {
                        Ok(meta) if meta.len() > 0 => Ok(RecordingOutput {
                            path: output_path,
                            bytes: meta.len(),
                        }),
                        _ => Err("Recording file is empty or unreadable.".to_owned()),
                    }
                };
                let ret = result
                    .as_ref()
                    .map(|o| RecordingOutput {
                        path: o.path.clone(),
                        bytes: o.bytes,
                    })
                    .map_err(Clone::clone);
                on_done(result);
                ret
            })
            .map_err(|e| format!("Could not start recorder worker: {e}"))?;

        Ok(Self {
            stop_flag,
            gst_child: gst_arc,
            worker: Some(worker),
        })
    }

    /// Signals stop and immediately kills `gst-launch-1.0` so `ffmpeg` finishes cleanly.
    pub fn request_stop(&self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Ok(mut guard) = self.gst_child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Stops capture and waits for the encoder thread to exit (used on app quit).
    pub fn stop_and_wait(mut self) {
        self.request_stop();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ActivePipeline {
    fn drop(&mut self) {
        self.request_stop();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_ffmpeg_filters_for_mp4_and_gif() {
        let gif = build_ffmpeg_filter(RecorderFormat::Gif, RecorderRegion::Center960x540);
        assert!(gif.contains("crop='min(960,iw)':'min(540,ih)'"));
        assert!(gif.contains("palettegen"));

        let mp4 = build_ffmpeg_filter(RecorderFormat::Mp4, RecorderRegion::FullStream);
        assert!(mp4.contains("trunc(iw/2)*2"));
        assert!(!mp4.contains("crop="));
    }
}
