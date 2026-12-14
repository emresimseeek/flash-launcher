use super::*;

fn saturation(rgb: [u8; 3]) -> f32 {
    let max = f32::from(*rgb.iter().max().unwrap_or(&0));
    let min = f32::from(*rgb.iter().min().unwrap_or(&0));
    if max == 0.0 { 0.0 } else { (max - min) / max }
}

#[test]
fn idle_has_no_glow_and_activities_have_their_own() {
    assert_eq!(ambient(Live::Idle, None, Some([255, 0, 0])), None);
    assert_eq!(ambient(Live::Dictation, None, None), Some(vivid(DICTATION)));
    assert_eq!(
        ambient(Live::Timer, Some(TimerMode::Break), None),
        Some(vivid(BREAK))
    );
    assert_eq!(ambient(Live::Media, None, None), Some(vivid(MEDIA)));
}

#[test]
fn a_cover_colour_wins_over_the_media_default() {
    let art = [20, 120, 60];
    assert_eq!(ambient(Live::Media, None, Some(art)), Some(vivid(art)));
}

#[test]
fn vivid_lifts_muddy_colours_and_keeps_the_hue() {
    let out = vivid([60, 40, 30]);
    assert!(saturation(out) >= 0.44, "{out:?}");
    assert!(
        out[0] >= 200 && out[0] > out[1] && out[1] > out[2],
        "{out:?}"
    );
}

#[test]
fn vivid_keeps_greys_grey() {
    let out = vivid([90, 90, 90]);
    assert!(saturation(out) < 0.1, "{out:?}");
    assert!(out[0] >= 200);
}

#[test]
fn dominant_prefers_the_saturated_part_of_a_cover() {
    let mut pixels = Vec::new();
    for _ in 0..80 {
        pixels.extend_from_slice(&[128, 128, 128, 255]);
    }
    for _ in 0..20 {
        // Blue in BGRA.
        pixels.extend_from_slice(&[230, 40, 20, 255]);
    }
    let rgb = dominant(&pixels).unwrap_or([0, 0, 0]);
    assert!(rgb[2] > rgb[0] + 40, "{rgb:?}");
}

#[test]
fn dominant_skips_transparent_pixels_and_empty_images() {
    assert_eq!(dominant(&[]), None);
    assert_eq!(dominant(&[0, 0, 255, 0, 0, 0, 255, 10]), None);
}
