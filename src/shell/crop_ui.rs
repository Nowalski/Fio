//! Reviewable letterbox crop for the open file. Detection only proposes a
//! rectangle; nothing changes until Apply, Reset is one click, and the crop
//! is a renderer view (mpv `video-crop`) that never stretches or edits media.
//! It is not remembered across files or sessions.
use super::*;
use crate::letterbox::{self, Crop, Geometry};

#[derive(Clone, Copy)]
struct Proposal {
    crop: Crop,
    geometry: Geometry,
    frames: u32,
}

#[derive(Default)]
pub(super) struct CropView {
    proposal: Option<Proposal>,
    applied: Option<Crop>,
    sent: Option<Crop>,
    pending: Option<u64>,
    message: Option<(&'static str, bool)>,
}

fn removed(crop: Crop, g: Geometry) -> String {
    let parts = [
        (crop.y, "top"),
        (g.source_h.saturating_sub(crop.y + crop.h), "bottom"),
        (crop.x, "left"),
        (g.source_w.saturating_sub(crop.x + crop.w), "right"),
    ];
    let shown: Vec<_> = parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, side)| format!("{n} px {side}"))
        .collect();
    if shown.is_empty() {
        "Nothing to remove".into()
    } else {
        format!("Removes {}", shown.join(" · "))
    }
}

impl App {
    pub(super) fn crop_available(&self) -> bool {
        self.loaded
            && !self.loading
            && self.info.motion_video()
            && self.compare.is_none()
            && !self.crop_rotated()
    }

    /// Container or user rotation. See `letterbox::source_crop`.
    fn crop_rotated(&self) -> bool {
        self.info.rotate.rem_euclid(360) != 0 || self.state.rotation.rem_euclid(360) != 0
    }

    pub(super) fn crop_applied(&self) -> bool {
        self.crop.applied.is_some()
    }

    /// Keep mpv's renderer crop equal to the reviewed choice. Comparison and
    /// non-video states always show the full frame.
    pub(super) fn crop_sync(&mut self) {
        let wanted = self.crop.applied.filter(|_| self.crop_available());
        if wanted != self.crop.sent {
            self.set("video-crop", &wanted.map(Crop::mpv).unwrap_or_default());
            self.crop.sent = wanted;
        }
    }

    pub(super) fn crop_forget(&mut self) {
        self.crop.proposal = None;
        self.crop.applied = None;
        self.crop.pending = None;
        self.crop.message = None;
        self.crop_sync();
        if self.drawer == Drawer::Crop {
            self.layout_tool();
        }
    }

    pub(super) fn crop_detect(&mut self) {
        if !self.crop_available() || self.crop.pending.is_some() {
            return;
        }
        if self.crop.applied.is_some() {
            self.crop.message = Some(("Reset the crop to measure the full frame again.", true));
        } else {
            self.crop.pending = Some(self.source_generation);
            self.engine.send(Command::Letterbox(self.source_generation));
            self.crop.message = Some(("Measuring this frame…", false));
        }
        self.layout_tool();
    }

    pub(super) fn crop_measured(
        &mut self,
        tag: u64,
        measured: Result<letterbox::Measured, &'static str>,
    ) {
        if self.crop.pending != Some(tag) || tag != self.source_generation {
            return;
        }
        self.crop.pending = None;
        let found = measured.and_then(|m| m.crop().map(|crop| (crop, m.geometry)));
        self.crop.message = match found {
            Ok((Some(found), geometry)) => {
                // Repeated measurements only ever keep more picture.
                let merged = match self.crop.proposal {
                    Some(old)
                        if (old.geometry.source_w, old.geometry.source_h)
                            == (geometry.source_w, geometry.source_h) =>
                    {
                        Proposal {
                            crop: old.crop.union(found),
                            geometry,
                            frames: old.frames + 1,
                        }
                    }
                    _ => Proposal {
                        crop: found,
                        geometry,
                        frames: 1,
                    },
                };
                self.crop.proposal = Some(merged);
                Some(if merged.frames > 1 {
                    (
                        "Combined with earlier frames, keeping the larger picture.",
                        false,
                    )
                } else {
                    (
                        "Review the area, then Apply. Detect on another scene to confirm.",
                        false,
                    )
                })
            }
            Ok((None, _)) => Some(("No black bars found in this frame.", false)),
            Err(why) => Some((why, true)),
        };
        if self.drawer == Drawer::Crop {
            self.layout_tool();
        }
    }

    pub(super) fn crop_apply(&mut self) {
        let Some(p) = self.crop.proposal.filter(|_| self.crop_available()) else {
            return;
        };
        if !p.crop.fits(self.info.width as u32, self.info.height as u32) {
            self.crop.proposal = None;
            self.crop.message = Some(("The picture size changed. Detect again.", true));
            self.layout_tool();
            return;
        }
        self.crop.applied = Some(p.crop);
        self.crop_sync();
        self.crop.message = Some((
            "Cropped for this file. Reset restores the full frame.",
            false,
        ));
        self.notify("Black bars cropped for this file. C opens Crop to reset.");
        self.layout_tool();
    }

    pub(super) fn crop_reset(&mut self, announce: bool) {
        if self.crop.applied.take().is_some() {
            self.crop_sync();
            self.crop.message = Some(("Full frame restored.", false));
            if announce {
                self.notify("Full frame restored.");
            }
        }
        self.layout_tool();
    }

    pub(super) fn layout_crop_tool(&self, put: &mut impl FnMut(usize, i32, i32, i32, i32, bool)) {
        // The proposal is painted; also expose it through the window
        // caption so assistive tools can read it (as Updates does).
        let shown = self.crop.proposal.map(|p| {
            let crop = self.crop.applied.unwrap_or(p.crop);
            format!(
                "{} × {}, {}, {}",
                crop.w,
                crop.h,
                removed(crop, p.geometry).to_lowercase(),
                if self.crop.applied.is_some() {
                    "applied"
                } else {
                    "not applied"
                }
            )
        });
        let caption = match (shown, self.crop.message) {
            (Some(area), Some((note, _))) => format!("Crop black bars  ·  Fio: {area}. {note}"),
            (Some(area), None) => format!("Crop black bars  ·  Fio: {area}"),
            (None, Some((note, _))) => format!("Crop black bars  ·  Fio: {note}"),
            (None, None) => "Crop black bars  ·  Fio".into(),
        };
        if text(self.tool.hwnd) != caption {
            unsafe { SetWindowTextW(self.tool.hwnd, wide(&caption).as_ptr()) };
        }
        let x = 18;
        let a = self.tool.width - 36;
        let half = (a - 8) / 2;
        let available = self.crop_available();
        put(
            CROP_DETECT,
            x,
            200,
            a,
            36,
            available && self.crop.pending.is_none() && self.crop.applied.is_none(),
        );
        put(
            CROP_APPLY,
            x,
            244,
            half,
            36,
            available
                && self
                    .crop
                    .proposal
                    .is_some_and(|p| Some(p.crop) != self.crop.applied),
        );
        put(
            CROP_RESET,
            x + half + 8,
            244,
            a - half - 8,
            36,
            self.crop.applied.is_some(),
        );
    }

    pub(super) fn paint_crop_tool(&self, p: &Canvas, x: i32, a: i32) {
        p.label([x, 82, a, 20], "Picture area", 13, 550, MUTED, LEFT);
        p.fill(x, 106, a, 80, 0x18212d);
        p.fill(
            x,
            106,
            2,
            80,
            if self.crop.applied.is_some() {
                ACCENT
            } else {
                LINE
            },
        );
        let shown = self
            .crop
            .applied
            .and_then(|c| self.crop.proposal.map(|p| (c, p.geometry)))
            .or_else(|| self.crop.proposal.map(|p| (p.crop, p.geometry)));
        if let Some((crop, geometry)) = shown {
            let ratio = letterbox::displayed_ratio(crop, geometry)
                .map(|r| format!("   ·   {r:.2}:1"))
                .unwrap_or_default();
            p.mono(
                [x + 14, 112, a - 28, 30],
                &format!("{} × {}{ratio}", crop.w, crop.h),
                17,
                ACCENT,
                LEFT,
            );
            p.label(
                [x + 14, 144, a - 28, 20],
                &removed(crop, geometry),
                13,
                500,
                TEXT,
                LEFT,
            );
            p.label(
                [x + 14, 163, a - 28, 18],
                if self.crop.applied.is_some() {
                    "Applied to this file"
                } else {
                    "Not applied yet"
                },
                11,
                500,
                MUTED,
                LEFT,
            );
        } else {
            p.label(
                [x + 14, 116, a - 28, 26],
                "Not measured yet",
                15,
                620,
                TEXT,
                LEFT,
            );
            p.label(
                [x + 14, 144, a - 28, 22],
                "Pause on a bright scene, then detect.",
                13,
                450,
                MUTED,
                LEFT,
            );
        }
        if let Some((message, problem)) = self.crop.message {
            p.label(
                [x, 292, a, 22],
                message,
                12,
                if problem { 600 } else { 450 },
                if problem { CORAL } else { MUTED },
                LEFT,
            );
        } else if !self.crop_available() {
            p.label(
                [x, 292, a, 22],
                if self.compare.is_some() {
                    "Comparison always shows the full frame."
                } else if self.loaded && self.crop_rotated() {
                    "Crop is available only for unrotated video."
                } else {
                    "Open a video to crop black bars."
                },
                12,
                450,
                MUTED,
                LEFT,
            );
        }
        for (i, line) in [
            "Only this file, only this session. Never stretches.",
            "Snapshots and scopes use the cropped view.",
        ]
        .into_iter()
        .enumerate()
        {
            p.label([x, 322 + i as i32 * 21, a, 20], line, 12, 400, MUTED, LEFT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_summary_names_each_trimmed_side() {
        let g = Geometry {
            source_w: 1920,
            source_h: 1080,
            display_w: 1920,
            display_h: 1080,
            rotation: 0,
        };
        let crop = Crop {
            x: 0,
            y: 140,
            w: 1920,
            h: 800,
        };
        assert_eq!(removed(crop, g), "Removes 140 px top · 140 px bottom");
        let full = Crop {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(removed(full, g), "Nothing to remove");
    }
}
