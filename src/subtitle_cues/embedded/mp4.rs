//! Non-fragmented MP4/MOV timed text. Only follow sample offsets inside the
//! movie's own mdat. Never resolve external data references.
use super::{MAX_CUES, Reader, Span};

const MAX_SAMPLES: u64 = (2 * MAX_CUES + 1) as u64; // includes blank clear events

struct Boxes(Vec<([u8; 4], Span)>);

impl Boxes {
    fn get(&self, kind: &[u8; 4]) -> Option<Span> {
        self.0.iter().find(|(name, _)| name == kind).map(|p| p.1)
    }
}

impl Reader<'_> {
    fn boxes(&mut self, mut parent: Span) -> Option<Boxes> {
        let mut boxes = Vec::new();
        while parent.len() > 0 {
            self.step()?;
            if boxes.len() >= 4096 {
                return None;
            }
            let size = self.uint(&mut parent, 4)?;
            let mut name = [0; 4];
            self.bytes(&mut parent, &mut name)?;
            let len = match size {
                0 => parent.len(),
                1 => self.uint(&mut parent, 8)?.checked_sub(16)?,
                _ => size.checked_sub(8)?,
            };
            boxes.push((name, parent.take(len)?));
        }
        Some(Boxes(boxes))
    }

    /// tkhd track ID or mdhd media timescale, after creation/modification.
    fn header_value(&mut self, mut body: Span) -> Option<u64> {
        let version = self.uint(&mut body, 1)?;
        body.take(match version {
            0 => 11,
            1 => 19,
            _ => return None,
        })?;
        self.uint(&mut body, 4)
    }

    fn count(&mut self, body: &mut Span) -> Option<u64> {
        let n = self.uint(body, 4)?;
        (n <= MAX_SAMPLES).then_some(n)
    }

    fn table(&mut self, mut body: Span, width: u64) -> Option<Span> {
        body.take(4)?;
        let n = self.count(&mut body)?;
        body.take(n * width)
    }

    fn durations(&mut self, times: Span) -> Option<Vec<u64>> {
        let mut rows = self.table(times, 8)?;
        let mut ticks = Vec::new();
        while rows.len() > 0 {
            let count = self.count(&mut rows)? as usize;
            let delta = self.uint(&mut rows, 4)?;
            if ticks.len() + count > MAX_SAMPLES as usize {
                return None;
            }
            ticks.resize(ticks.len() + count, delta);
        }
        Some(ticks)
    }

    fn samples(&mut self, boxes: Boxes, media: Span, scale: f64) -> Option<()> {
        let mut desc = boxes.get(b"stsd")?;
        desc.take(4)?;
        if self.count(&mut desc)? != 1 {
            return None;
        }
        // MOV names the same length-prefixed text `text`, MP4 `tx3g`.
        let entry = self.boxes(desc)?;
        if (entry.get(b"tx3g").is_none() && entry.get(b"text").is_none())
            || boxes.get(b"ctts").is_some()
        {
            return None;
        }

        let ticks = self.durations(boxes.get(b"stts")?)?;
        let mut sizes = boxes.get(b"stsz")?;
        sizes.take(4)?;
        let fixed = self.uint(&mut sizes, 4)?;
        if self.count(&mut sizes)? != ticks.len() as u64 {
            return None;
        }
        // stsc defines runs of chunks with the same number of samples.
        let (offsets, width) = match boxes.get(b"co64") {
            Some(v) => (v, 8),
            None => (boxes.get(b"stco")?, 4),
        };
        let mut offsets = self.table(offsets, width)?;
        let mut mapping = self.table(boxes.get(b"stsc")?, 12)?;
        let mut change_at = self.count(&mut mapping)?;
        let (mut per_chunk, mut sample, mut at) = (0, 0, 0u64);
        for chunk in 1..=offsets.len() / width {
            if chunk == change_at {
                per_chunk = self.count(&mut mapping)?;
                if self.uint(&mut mapping, 4)? != 1 {
                    return None;
                }
                change_at = if mapping.len() > 0 {
                    self.count(&mut mapping)?
                } else {
                    u64::MAX
                };
            }
            let start = self.uint(&mut offsets, width)?;
            if per_chunk == 0 || change_at <= chunk || !(media.start..media.end).contains(&start) {
                return None;
            }
            let mut data = Span {
                start,
                end: media.end,
            };
            for _ in 0..per_chunk {
                self.step()?;
                let duration = *ticks.get(sample)?;
                let size = if fixed == 0 {
                    self.uint(&mut sizes, 4)?
                } else {
                    fixed
                };
                let mut packet = data.take(size)?;
                let length = self.uint(&mut packet, 2)?;
                if length > 0 {
                    self.sample(
                        packet.take(length)?,
                        at as f64 / scale,
                        duration as f64 / scale,
                    )?;
                }
                at = at.checked_add(duration)?;
                sample += 1;
            }
        }
        (sample == ticks.len()).then_some(())
    }
}

pub(super) fn read(reader: &mut Reader<'_>, file: Span) -> Option<()> {
    let top = reader.boxes(file)?;
    let media = top.get(b"mdat")?;
    let movie = reader.boxes(top.get(b"moov")?)?;
    if movie.get(b"mvex").is_some() {
        return None;
    }
    for (_, body) in movie.0.iter().filter(|(k, _)| k == b"trak") {
        let track = reader.boxes(*body)?;
        if reader.header_value(track.get(b"tkhd")?)? != reader.track.number {
            continue;
        }
        // Only an unedited timeline or one normal-speed edit at time zero.
        if let Some(edits) = track.get(b"edts") {
            let mut edit = reader.boxes(edits)?.get(b"elst")?;
            let width = match reader.uint(&mut edit, 1)? {
                0 => 4,
                1 => 8,
                _ => return None,
            };
            edit.take(3)?;
            if reader.count(&mut edit)? != 1 {
                return None;
            }
            edit.take(width)?;
            if reader.uint(&mut edit, width)? != 0 || reader.uint(&mut edit, 4)? != 0x10000 {
                return None;
            }
        }
        let mdia = reader.boxes(track.get(b"mdia")?)?;
        let scale = reader.header_value(mdia.get(b"mdhd")?)?;
        if scale == 0 {
            return None;
        }
        let minf = reader.boxes(mdia.get(b"minf")?)?;
        let sample_table = reader.boxes(minf.get(b"stbl")?)?;
        return reader.samples(sample_table, media, scale as f64);
    }
    None
}
