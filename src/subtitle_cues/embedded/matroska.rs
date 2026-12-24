//! Matroska text packets. Skip audio, video and attachments by their lengths.
use super::{Codec, Reader, Span};

const SEGMENT: u64 = 0x1853_8067;

impl Reader<'_> {
    fn vint(&mut self, body: &mut Span, id: bool) -> Option<u64> {
        let first = self.uint(body, 1)? as u8;
        let extra = first.leading_zeros();
        if extra >= if id { 4 } else { 8 } {
            return None;
        }
        let high = if id { first } else { first ^ (0x80 >> extra) };
        let mut n = u64::from(high) << (8 * extra);
        if extra > 0 {
            n |= self.uint(body, extra.into())?;
        }
        if !id && n == (1 << (7 * (extra + 1))) - 1 {
            return Some(u64::MAX);
        }
        Some(n)
    }

    fn element(&mut self, parent: &mut Span) -> Option<(u64, Span)> {
        self.step()?;
        let id = self.vint(parent, true)?;
        let mut size = self.vint(parent, false)?;
        if id == SEGMENT && size == u64::MAX {
            size = parent.len();
        }
        Some((id, parent.take(size)?))
    }

    fn integer(&mut self, mut body: Span) -> Option<u64> {
        let len = body.len();
        self.uint(&mut body, len)
    }

    fn matches_track(&mut self, mut entry: Span) -> Option<bool> {
        let (mut number, mut subtitle, mut codec, mut encoded) = (0, false, false, false);
        while entry.len() > 0 {
            let (id, mut body) = self.element(&mut entry)?;
            match id {
                0xd7 => number = self.integer(body)?,
                0x83 => subtitle = self.integer(body)? == 17,
                0x86 if body.len() <= 16 => {
                    let mut buf = [0; 16];
                    let code = &mut buf[..body.len() as usize];
                    self.bytes(&mut body, code)?;
                    codec = match self.track.codec {
                        Codec::Utf8 => code == b"S_TEXT/UTF8",
                        Codec::Ass => {
                            matches!(&*code, b"S_TEXT/ASS" | b"S_TEXT/SSA" | b"S_ASS" | b"S_SSA")
                        }
                        Codec::MovText => false,
                    };
                }
                // Don't interpret compressed/encrypted data or custom timelines.
                0x6d80 | 0x23314f | 0x537f | 0x56aa => encoded = true,
                _ => {}
            }
        }
        Some(number == self.track.number && subtitle && codec && !encoded)
    }

    fn block(&mut self, mut body: Span, base: Option<u64>, ticks: u64, scale: f64) -> Option<()> {
        if self.vint(&mut body, false)? != self.track.number {
            return Some(());
        }
        let delta = self.uint(&mut body, 2)? as i16;
        if self.uint(&mut body, 1)? & 6 != 0 {
            // A laced block carries multiple frames rather than one line.
            return None;
        }
        let at = (base? as f64 + f64::from(delta)) * scale;
        self.sample(body, at, ticks as f64 * scale)
    }

    fn cluster(&mut self, mut contents: Span, scale: f64) -> Option<()> {
        let mut base = None;
        while contents.len() > 0 {
            let (id, mut body) = self.element(&mut contents)?;
            match id {
                0xe7 => base = Some(self.integer(body)?),
                0xa3 => self.block(body, base, 0, scale)?,
                0xa0 => {
                    // BlockDuration can follow the packet it describes.
                    let (mut packet, mut duration) = (None, 0);
                    while body.len() > 0 {
                        let (id, part) = self.element(&mut body)?;
                        match id {
                            0xa1 => packet = Some(part),
                            0x9b => duration = self.integer(part)?,
                            _ => {}
                        }
                    }
                    self.block(packet?, base, duration, scale)?;
                }
                _ => {}
            }
        }
        Some(())
    }
}

pub(super) fn read(reader: &mut Reader<'_>, mut file: Span) -> Option<()> {
    if reader.element(&mut file)?.0 != 0x1a45_dfa3 {
        return None;
    }
    let mut segment = loop {
        let (id, body) = reader.element(&mut file)?;
        if id == SEGMENT {
            break body;
        }
    };
    let mut scale = 0.001;
    let mut found = false;
    while segment.len() > 0 {
        let (id, mut body) = reader.element(&mut segment)?;
        match id {
            0x1549_a966 => {
                while body.len() > 0 {
                    let (id, part) = reader.element(&mut body)?;
                    if id == 0x002a_d7b1 {
                        scale = reader.integer(part)? as f64 / 1e9;
                    }
                }
            }
            0x1654_ae6b => {
                while body.len() > 0 {
                    let (id, part) = reader.element(&mut body)?;
                    if id == 0xae && reader.matches_track(part)? {
                        found = true;
                    }
                }
            }
            0x1f43_b675 if found && scale > 0. => reader.cluster(body, scale)?,
            0x1f43_b675 => return None,
            _ => {}
        }
    }
    Some(())
}
