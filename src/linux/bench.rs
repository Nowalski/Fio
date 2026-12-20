//! `--bench SECONDS`: play one file privately and muted, then print one JSON
//! line about what this process did. It measures this build on this machine;
//! comparing builds needs the paired procedure in bench/PERFORMANCE_GATE.md.
use super::Desktop;
use std::time::Instant;

/// User plus system CPU time of this process, in 1/100 s clock ticks.
#[cfg(target_os = "macos")]
pub(super) fn cpu_ticks() -> u64 {
    unsafe extern "C" {
        fn clock() -> u64;
    }
    // CLOCKS_PER_SEC is 1,000,000 on macOS.
    (unsafe { clock() }) / 10_000
}
/// User plus system CPU time of this process, in clock ticks.
#[cfg(not(target_os = "macos"))]
pub(super) fn cpu_ticks() -> u64 {
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .and_then(|stat| parse_ticks(&stat))
        .unwrap_or(0)
}

/// Fields 14 and 15 (utime, stime) follow the parenthesized command name.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn parse_ticks(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace().skip(11);
    Some(fields.next()?.parse::<u64>().ok()? + fields.next()?.parse::<u64>().ok()?)
}

/// Median, 95th percentile and maximum, by nearest rank.
pub(super) fn spread(values: &[f32]) -> Option<(f32, f32, f32)> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(f32::total_cmp);
    let rank = |q: f64| v[((q * v.len() as f64).ceil() as usize).clamp(1, v.len()) - 1];
    Some((rank(0.5), rank(0.95), v[v.len() - 1]))
}

pub(super) fn report(app: &Desktop, began: Instant, cpu: u64, from: f64) -> String {
    let wall = began.elapsed().as_secs_f64();
    // USER_HZ is 100 on every mainstream Linux build.
    let cpu_s = cpu_ticks().saturating_sub(cpu) as f64 / 100.;
    let paints = app.surface.paint_times();
    let durations: Vec<f32> = paints.iter().map(|p| p.1).collect();
    let (p50, p95, max) = spread(&durations).unwrap_or_default();
    // Gaps between paint starts: cadence as this process presented it.
    let gaps: Vec<f32> = paints
        .windows(2)
        .map(|w| (w[1].0 - w[0].0) as f32)
        .collect();
    let (g50, g95, gmax) = spread(&gaps).unwrap_or_default();
    let int = |k: &str| app.player.number(k).unwrap_or(-1.);
    serde_json::json!({
        "platform": std::env::consts::OS,
        "mpv": app.player.get("mpv-version"),
        "render": if app.surface.gl() { "opengl" } else { "software" },
        "hwdec": app.player.get("hwdec-current"),
        "video": format!("{}x{} {}", int("width"), int("height"), app.player.get("video-codec")),
        "window": format!("{}x{}", int("osd-width"), int("osd-height")),
        "seconds": wall,
        "media_seconds": app.position - from,
        "paints": paints.len(),
        "paint_fps": paints.len() as f64 / wall,
        "container_fps": app.player.number("container-fps"),
        "paint_ms_p50": p50,
        "paint_ms_p95": p95,
        "paint_ms_max": max,
        "paint_gap_ms_p50": g50,
        "paint_gap_ms_p95": g95,
        "paint_gap_ms_max": gmax,
        "cpu_percent_of_one_core": 100. * cpu_s / wall,
        "frame_drops": int("frame-drop-count"),
        "decoder_drops": int("decoder-frame-drop-count"),
        "delayed_frames": int("vo-delayed-frame-count"),
        "mistimed_frames": int("mistimed-frame-count"),
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_fields_and_percentiles() {
        let stat = "123 (fio player) S 1 2 3 4 5 6 7 8 9 10 250 75 0 0 20";
        assert_eq!(parse_ticks(stat), Some(325));
        assert_eq!(parse_ticks("garbage"), None);
        let v: Vec<f32> = (1..=100).map(|i| i as f32).collect();
        assert_eq!(spread(&v), Some((50., 95., 100.)));
        assert_eq!(spread(&[]), None);
    }
}
