//! Runs `Action::RunProgram("image_tools:<json>")` jobs via `ffmpeg` on a background thread.

use std::path::Path;
use std::process::Command;

use flash_core::plugins::image_tools::{IMAGE_TOOLS_PROGRAM_PREFIX, ImageToolJob};

/// Parses and executes an `image_tools:<json>` job using `ffmpeg`.
pub fn run_job(item_key: &str) -> Result<String, String> {
    let raw_json = item_key
        .strip_prefix(IMAGE_TOOLS_PROGRAM_PREFIX)
        .ok_or_else(|| "Invalid image tool payload.".to_owned())?;
    let job: ImageToolJob =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid image tool job: {e}"))?;
    if job.op == "remove_bg" {
        return Err("Remove Background is not available on Linux.".to_owned());
    }
    if job.items.is_empty() {
        return Err("No images to process.".to_owned());
    }

    let mut done = 0usize;
    for item in &job.items {
        if !Path::new(&item.input).is_file() {
            return Err("Source image file was not found.".to_owned());
        }
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-y", "-loglevel", "error", "-i", &item.input]);
        match job.op.as_str() {
            "resize" => {
                if let (Some(w), Some(h)) = (job.width, job.height) {
                    cmd.args([
                        "-vf",
                        &format!("scale={w}:{h}:force_original_aspect_ratio=decrease"),
                    ]);
                } else if let Some(w) = job.width {
                    cmd.args(["-vf", &format!("scale={w}:-2")]);
                } else if let Some(pct) = job.percent {
                    let factor = (f64::from(pct) / 100.0).clamp(0.01, 4.0);
                    cmd.args([
                        "-vf",
                        &format!("scale=trunc(iw*{factor:.4}/2)*2:trunc(ih*{factor:.4}/2)*2"),
                    ]);
                }
            }
            "compress" => {
                let q = job.quality.unwrap_or(80).clamp(1, 100);
                if item.output.to_ascii_lowercase().ends_with(".webp") {
                    cmd.args(["-quality", &q.to_string()]);
                } else {
                    // ffmpeg JPEG qscale ranges 2 (best) .. 31 (smallest).
                    let qscale = ((100 - q) as f32 * 29.0 / 99.0 + 2.0).round() as u8;
                    cmd.args(["-q:v", &qscale.to_string()]);
                }
            }
            "convert" => {}
            other => return Err(format!("Unsupported image operation: {other}")),
        }
        cmd.arg(&item.output);
        let status = cmd
            .status()
            .map_err(|e| format!("Could not run ffmpeg: {e}"))?;
        if !status.success() {
            return Err(format!("ffmpeg failed with status {status}."));
        }
        done += 1;
    }

    if done == 1 {
        Ok("Saved processed image.".to_owned())
    } else {
        Ok(format!("Saved {done} processed images."))
    }
}
