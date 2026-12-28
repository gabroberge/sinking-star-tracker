//! Reader of the game's render assets (`data-pc/*.compressed_mesh`, `*.texture`): the asset header
//! and the LZ4 block that follows it.

use std::path::{Path, PathBuf};

/// Decompresses one LZ4 block into a buffer of known size.
pub fn lz4_block(input: &[u8], output_size: usize) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(output_size);
    let mut i = 0;
    let more = |i: &mut usize| -> Result<usize, String> {
        let mut extra = 0;
        loop {
            let byte = *input.get(*i).ok_or("lz4: truncated length")?;
            *i += 1;
            extra += byte as usize;
            if byte != 255 {
                return Ok(extra);
            }
        }
    };
    while i < input.len() {
        let token = input[i];
        i += 1;
        let mut literals = (token >> 4) as usize;
        if literals == 15 {
            literals += more(&mut i)?;
        }
        if i + literals > input.len() {
            return Err("lz4: literals past the end".into());
        }
        out.extend_from_slice(&input[i..i + literals]);
        i += literals;
        if i >= input.len() {
            break;
        }
        if i + 2 > input.len() {
            return Err("lz4: truncated offset".into());
        }
        let offset = input[i] as usize | ((input[i + 1] as usize) << 8);
        i += 2;
        let mut length = (token & 15) as usize + 4;
        if token & 15 == 15 {
            length += more(&mut i)?;
        }
        if offset == 0 || offset > out.len() {
            return Err("lz4: bad match offset".into());
        }
        let start = out.len() - offset;
        for k in 0..length {
            let byte = out[start + k];
            out.push(byte);
        }
    }
    if out.len() != output_size {
        return Err(format!("lz4: got {} of {} bytes", out.len(), output_size));
    }
    Ok(out)
}

pub struct Asset {
    pub header: Vec<u8>,
    pub body: Vec<u8>,
}

/// The header and the decompressed body of a data-pc asset.
pub fn read_asset(path: &Path) -> Result<Asset, String> {
    let file = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if file.len() < 12 {
        return Err(format!("{}: asset too short", path.display()));
    }
    let header_len = u16::from_le_bytes([file[6], file[7]]) as usize;
    let total = u32::from_le_bytes(file[8..12].try_into().unwrap()) as usize;
    if header_len > file.len() || header_len > total {
        return Err(format!("{}: bad asset header", path.display()));
    }
    let header = file[..header_len].to_vec();
    let body = if file.len() == total { file[header_len..].to_vec() } else { lz4_block(&file[header_len..], total - header_len)? };
    Ok(Asset { header, body })
}

pub fn data_pc_path(game_dir: &Path, name: &str, extension: &str) -> PathBuf {
    game_dir.join("data-pc").join(format!("{name}.{extension}"))
}

/// A little-endian cursor over a byte slice.
pub struct Cursor<'a> {
    pub bytes: &'a [u8],
    pub pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8]) -> Cursor<'a> {
        Cursor { bytes, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.pos + n;
        if end > self.bytes.len() {
            return Err("asset: read past the end".into());
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    pub fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn skip(&mut self, n: usize) -> Result<(), String> {
        self.take(n).map(|_| ())
    }

    pub fn str16(&mut self) -> Result<String, String> {
        let length = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.take(length)?).into_owned())
    }
}
