//! Little-endian binary reader over a byte slice, shared by the save parsers and the game data
//! pipeline.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ReadError {
    #[error("read of {count} bytes at {at} past end {end}")]
    PastEnd { count: usize, at: usize, end: usize },
    #[error("count {value} too large at {at}")]
    CountTooLarge { value: i64, at: usize },
    #[error("invalid UTF-8 string at {at}")]
    Utf8 { at: usize },
}

pub type ReadResult<T> = Result<T, ReadError>;

/// Reads numbers, strings and byte runs in order from a slice.
#[derive(Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    pub position: usize,
    pub end: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, position: 0, end: data.len() }
    }

    pub fn with_range(data: &'a [u8], offset: usize, end: usize) -> Self {
        Reader { data, position: offset, end: end.min(data.len()) }
    }

    /// Fails unless `count` more bytes can be read.
    pub fn need(&self, count: usize) -> ReadResult<()> {
        if self.position + count > self.end {
            return Err(ReadError::PastEnd { count, at: self.position, end: self.end });
        }
        Ok(())
    }

    pub fn left(&self) -> usize {
        self.end.saturating_sub(self.position)
    }

    pub fn u8(&mut self) -> ReadResult<u8> {
        self.need(1)?;
        let value = self.data[self.position];
        self.position += 1;
        Ok(value)
    }

    pub fn s8(&mut self) -> ReadResult<i8> {
        Ok(self.u8()? as i8)
    }

    pub fn u16(&mut self) -> ReadResult<u16> {
        self.need(2)?;
        let value = u16::from_le_bytes([self.data[self.position], self.data[self.position + 1]]);
        self.position += 2;
        Ok(value)
    }

    pub fn u32(&mut self) -> ReadResult<u32> {
        self.need(4)?;
        let p = self.position;
        let value = u32::from_le_bytes([self.data[p], self.data[p + 1], self.data[p + 2], self.data[p + 3]]);
        self.position += 4;
        Ok(value)
    }

    pub fn s32(&mut self) -> ReadResult<i32> {
        Ok(self.u32()? as i32)
    }

    pub fn f32(&mut self) -> ReadResult<f32> {
        Ok(f32::from_bits(self.u32()?))
    }

    pub fn u64(&mut self) -> ReadResult<u64> {
        self.need(8)?;
        let p = self.position;
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&self.data[p..p + 8]);
        self.position += 8;
        Ok(u64::from_le_bytes(bytes))
    }

    pub fn s64(&mut self) -> ReadResult<i64> {
        Ok(self.u64()? as i64)
    }

    /// A signed 64-bit count or length; fails for one beyond 2^53.
    pub fn n64(&mut self) -> ReadResult<usize> {
        let value = self.s64()?;
        const MAX_SAFE: i64 = (1i64 << 53) - 1;
        if value > MAX_SAFE || value < -MAX_SAFE || value < 0 {
            return Err(ReadError::CountTooLarge { value, at: self.position - 8 });
        }
        Ok(value as usize)
    }

    pub fn skip(&mut self, count: usize) -> ReadResult<()> {
        self.need(count)?;
        self.position += count;
        Ok(())
    }

    pub fn bytes(&mut self, count: usize) -> ReadResult<&'a [u8]> {
        self.need(count)?;
        let value = &self.data[self.position..self.position + count];
        self.position += count;
        Ok(value)
    }

    /// A string of `length` bytes.
    pub fn str(&mut self, length: usize) -> ReadResult<String> {
        let bytes = self.bytes(length)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    /// A string with a 16-bit length prefix.
    pub fn str16(&mut self) -> ReadResult<String> {
        let length = self.u16()? as usize;
        self.str(length)
    }

    /// A string with a 64-bit length prefix.
    pub fn str64(&mut self) -> ReadResult<String> {
        let length = self.n64()?;
        self.str(length)
    }
}
