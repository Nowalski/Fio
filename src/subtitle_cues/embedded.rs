//! Read the selected local text stream on demand. No demuxer subprocess,
//! temporary subtitles, external references or changes to playback.
use super::{Cue, MAX_BYTES, MAX_CUES, ass_text, clean, in_order};
use crate::mpv::{Node, Player};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

mod matroska;
mod mp4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Codec {
    Utf8,
    Ass,
    MovText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Embedded {
    /// mpv's displayed subtitle number is independent of the container ID.
    pub(super) id: i64,
    number: u64,
    codec: Codec,
    origin_us: i64,
}

impl Embedded {
    pub fn selected(row: &Node, player: &Player) -> Option<Self> {
        if row.item("type")?.as_str()? != "sub"
            || !row.item("selected")?.flag()
            || row.item("external")?.flag()
            || row.item("main-selection").and_then(Node::integer) == Some(1)
        {
            return None;
        }
        let codec = match row.item("codec")?.as_str()? {
            "subrip" | "srt" => Codec::Utf8,
            "ass" | "ssa" => Codec::Ass,
            "mov_text" => Codec::MovText,
            _ => return None,
        };
        let number = row.item("src-id")?.integer()?;
        if number <= 0 {
            return None;
        }
        // Fio leaves mpv's timestamp rebasing enabled.
        let origin = player.number("demuxer-start-time").unwrap_or_default();
        Some(Self {
            id: row.item("id")?.integer()?,
            number: number as u64,
            codec,
            origin_us: (origin * 1e6).round() as i64,
        })
    }
}

/// Half-open file extent. A child cannot run beyond its enclosing element.
#[derive(Clone, Copy)]
struct Span {
    start: u64,
    end: u64,
}

impl Span {
    fn len(self) -> u64 {
        self.end - self.start
    }

    fn take(&mut self, n: u64) -> Option<Self> {
        if n > self.len() {
            return None;
        }
        let start = self.start;
        self.start += n;
        Some(Self {
            start,
            end: self.start,
        })
    }
}

struct Reader<'a> {
    file: BufReader<File>,
    pos: u64,
    cancel: &'a AtomicBool,
    elements: usize,
    remaining: u64,
    track: Embedded,
    cues: Vec<Cue>,
}

impl Reader<'_> {
    fn step(&mut self) -> Option<()> {
        self.elements = self.elements.checked_sub(1)?;
        (!self.cancel.load(Ordering::Acquire)).then_some(())
    }

    fn bytes(&mut self, span: &mut Span, out: &mut [u8]) -> Option<()> {
        let range = span.take(out.len() as u64)?;
        if self.pos != range.start {
            self.file
                .seek_relative(range.start as i64 - self.pos as i64)
                .ok()?;
        }
        self.file.read_exact(out).ok()?;
        self.pos = range.end;
        Some(())
    }

    fn uint(&mut self, span: &mut Span, width: u64) -> Option<u64> {
        if !(1..=8).contains(&width) {
            return None;
        }
        let mut b = [0; 8];
        self.bytes(span, &mut b[8 - width as usize..])?;
        Some(u64::from_be_bytes(b))
    }

    fn sample(&mut self, mut span: Span, time: f64, duration: f64) -> Option<()> {
        self.step()?;
        if span.len() > 256 * 1024 || self.cues.len() >= MAX_CUES {
            return None;
        }
        self.remaining = self.remaining.checked_sub(span.len())?;
        let mut data = vec![0; span.len() as usize];
        self.bytes(&mut span, &mut data)?;
        let text = match self.track.codec {
            // One damaged byte must not lose the rest of the track.
            Codec::Utf8 => clean(&String::from_utf8_lossy(&data)),
            Codec::MovText => clean(&super::decode(&data, crate::languages::Lang::default())),
            Codec::Ass => {
                // Matroska replaces the start/end fields with packet timing.
                let line = String::from_utf8_lossy(&data);
                line.splitn(9, ',').nth(8).map(ass_text).unwrap_or_default()
            }
        };
        let start = time - self.track.origin_us as f64 / 1e6;
        let end = start + duration;
        if !text.is_empty() && end >= 0. {
            self.cues.push(Cue::new(start.max(0.), end, text));
        }
        Some(())
    }
}

pub(super) fn read(
    path: &Path,
    track: Embedded,
    cancel: &AtomicBool,
) -> Result<Vec<Cue>, &'static str> {
    const FAILED: &str = "Can't read this embedded track. Load an SRT, WebVTT or ASS file.";
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.");
    }
    let file = File::open(path).map_err(|_| FAILED)?;
    let meta = file.metadata().map_err(|_| FAILED)?;
    if !meta.is_file() || meta.len() > i64::MAX as u64 {
        return Err(FAILED);
    }
    let mut input = Reader {
        file: BufReader::with_capacity(1024, file),
        pos: 0,
        cancel,
        // Bound even a file made entirely of tiny or empty elements. Long
        // films need more: TrueHD alone stores 1,200 blocks a second.
        elements: usize::try_from(meta.len() / 32)
            .unwrap_or(usize::MAX)
            .max(3_000_000),
        remaining: MAX_BYTES,
        track,
        cues: Vec::new(),
    };
    let full = Span {
        start: 0,
        end: meta.len(),
    };
    let done = match track.codec {
        Codec::MovText => mp4::read(&mut input, full),
        _ => matroska::read(&mut input, full),
    };
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled.");
    }
    // As many lines as a subtitle file may hold are kept, not refused.
    if done.is_none() && input.cues.len() < MAX_CUES {
        return Err(FAILED);
    }
    if input.cues.is_empty() {
        return Err("No text lines found in this embedded track.");
    }
    Ok(in_order(input.cues))
}

#[cfg(test)]
mod tests;
