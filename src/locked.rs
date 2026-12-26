use shrouded::{Expose, ExposeMut, ShroudedBytes, ShroudedString};
use std::io;
use std::ops::Deref;

/// In bytes. A `shrouded` buffer cannot grow, so a longer password is an
/// error, never cut short.
const CAPACITY: usize = 1024;

/// A password under construction, in locked memory that is wiped on drop.
pub struct LockedString {
    buf: ShroudedBytes,
    len: usize,
    too_long: bool,
}

impl LockedString {
    pub fn new() -> io::Result<Self> {
        let buf = ShroudedBytes::new_with(CAPACITY, |b| b.fill(0)).map_err(io::Error::other)?;
        Ok(LockedString {
            buf,
            len: 0,
            too_long: false,
        })
    }

    pub fn push(&mut self, c: char) {
        match self
            .buf
            .expose_mut()
            .get_mut(self.len..self.len + c.len_utf8())
        {
            Some(slot) => self.len += c.encode_utf8(slot).len(),
            None => self.too_long = true,
        }
    }

    /// `len` must be on a character boundary.
    pub fn truncate(&mut self, len: usize) {
        self.buf.expose_mut()[len..].fill(0);
        self.len = len;
        self.too_long &= len > 0;
    }

    pub fn finish(mut self) -> io::Result<ShroudedString> {
        if self.too_long {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("password too long (max {CAPACITY} bytes)"),
            ));
        }
        let typed = std::str::from_utf8_mut(&mut self.buf.expose_mut()[..self.len])
            .map_err(io::Error::other)?;
        ShroudedString::from_str_mut(typed).map_err(io::Error::other)
    }
}

impl Deref for LockedString {
    type Target = str;

    fn deref(&self) -> &str {
        std::str::from_utf8(&self.buf.expose()[..self.len])
            .expect("only whole characters are pushed")
    }
}
