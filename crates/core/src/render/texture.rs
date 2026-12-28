//! The game's textures (`data-pc/<name>.texture`): one small mip of each, decoded to RGBA8, for the
//! map's shading, read from the mip chain.

use std::path::Path;

use super::asset::{data_pc_path, read_asset};

const FORMAT_BC1: u8 = 0;
const FORMAT_BC3: u8 = 1;
const FORMAT_BC4: u8 = 2;
const FORMAT_RGBA8: u8 = 5;
const ROW_PITCH_ALIGNMENT: usize = 256;
const MIP_ALIGNMENT: usize = 512;
/// The largest side a texture keeps: the map never needs more texels per metre than this.
pub const MAX_TEXELS: usize = 256;

#[derive(Debug, Clone)]
pub struct Texture {
    pub width: usize,
    pub height: usize,
    /// RGBA8 rows, row 0 the top of the image (v = 1).
    pub pixels: Vec<u8>,
}

impl Texture {
    /// The texel at (u, v), wrapping; v = 0 is the last row.
    pub fn texel(&self, u: f32, v: f32) -> [u8; 4] {
        let fu = u - u.floor();
        let fv = v - v.floor();
        let x = ((fu * self.width as f32) as usize).min(self.width - 1);
        let y = (((1.0 - fv) * self.height as f32) as usize).min(self.height - 1);
        let at = (y * self.width + x) * 4;
        [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2], self.pixels[at + 3]]
    }

    /// The texture at (u, v) with bilinear filtering, wrapping; v = 0 is the bottom edge.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let fx = (u - u.floor()) * self.width as f32 - 0.5;
        let fy = ((1.0 - v) - (1.0 - v).floor()) * self.height as f32 - 0.5;
        let x0 = fx.floor();
        let y0 = fy.floor();
        let (tx, ty) = (fx - x0, fy - y0);
        let wrap = |k: f32, n: usize| -> usize { (k as i64).rem_euclid(n as i64) as usize };
        let (xa, xb) = (wrap(x0, self.width), wrap(x0 + 1.0, self.width));
        let (ya, yb) = (wrap(y0, self.height), wrap(y0 + 1.0, self.height));
        let at = |x: usize, y: usize| -> [f32; 4] {
            let i = (y * self.width + x) * 4;
            [self.pixels[i] as f32, self.pixels[i + 1] as f32, self.pixels[i + 2] as f32, self.pixels[i + 3] as f32]
        };
        let (p00, p10, p01, p11) = (at(xa, ya), at(xb, ya), at(xa, yb), at(xb, yb));
        let mut out = [0f32; 4];
        for (k, slot) in out.iter_mut().enumerate() {
            let top = p00[k] + (p10[k] - p00[k]) * tx;
            let bottom = p01[k] + (p11[k] - p01[k]) * tx;
            *slot = top + (bottom - top) * ty;
        }
        out
    }

    fn halve(&self) -> Texture {
        let width = (self.width / 2).max(1);
        let height = (self.height / 2).max(1);
        let mut pixels = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let x0 = (x * 2).min(self.width - 1);
                let x1 = (x * 2 + 1).min(self.width - 1);
                let y0 = (y * 2).min(self.height - 1);
                let y1 = (y * 2 + 1).min(self.height - 1);
                for channel in 0..4 {
                    let sum = self.pixels[(y0 * self.width + x0) * 4 + channel] as u32
                        + self.pixels[(y0 * self.width + x1) * 4 + channel] as u32
                        + self.pixels[(y1 * self.width + x0) * 4 + channel] as u32
                        + self.pixels[(y1 * self.width + x1) * 4 + channel] as u32;
                    pixels[(y * width + x) * 4 + channel] = (sum / 4) as u8;
                }
            }
        }
        Texture { width, height, pixels }
    }
}

fn unpack565(value: u16) -> [f32; 3] {
    let red = ((value >> 11) & 31) as f32;
    let green = ((value >> 5) & 63) as f32;
    let blue = (value & 31) as f32;
    [red * 255.0 / 31.0, green * 255.0 / 63.0, blue * 255.0 / 31.0]
}

/// Decodes a colour block. BC1 alone has the three-colour mode (c0 <= c1: the fourth index is
/// black and transparent); BC3's colour block always interpolates four colours, whatever the order
/// of its endpoints, so a block of one colour keeps that colour under every index.
fn write_color_block(bytes: &[u8], pixels: &mut [u8], width: usize, bx: usize, by: usize, four_colors: bool) {
    let value0 = u16::from_le_bytes([bytes[0], bytes[1]]);
    let value1 = u16::from_le_bytes([bytes[2], bytes[3]]);
    let c0 = unpack565(value0);
    let c1 = unpack565(value1);
    let mut palette = [c0, c1, [0.0; 3], [0.0; 3]];
    if four_colors || value0 > value1 {
        for k in 0..3 {
            palette[2][k] = (2.0 * c0[k] + c1[k]) / 3.0;
            palette[3][k] = (c0[k] + 2.0 * c1[k]) / 3.0;
        }
    } else {
        for k in 0..3 {
            palette[2][k] = (c0[k] + c1[k]) / 2.0;
        }
    }
    for row in 0..4 {
        let bits = bytes[4 + row];
        for column in 0..4 {
            let selected = palette[((bits >> (column * 2)) & 3) as usize];
            let target = ((by * 4 + row) * width + bx * 4 + column) * 4;
            pixels[target] = selected[0].round() as u8;
            pixels[target + 1] = selected[1].round() as u8;
            pixels[target + 2] = selected[2].round() as u8;
            pixels[target + 3] = 255;
        }
    }
}

fn write_alpha_block(bytes: &[u8], pixels: &mut [u8], width: usize, bx: usize, by: usize, channel: usize) {
    let end0 = bytes[0] as f32;
    let end1 = bytes[1] as f32;
    let mut palette = [0f32; 8];
    palette[0] = end0;
    palette[1] = end1;
    if end0 > end1 {
        for step in 1..=6 {
            palette[1 + step] = ((7 - step) as f32 * end0 + step as f32 * end1) / 7.0;
        }
    } else {
        for step in 1..=4 {
            palette[1 + step] = ((5 - step) as f32 * end0 + step as f32 * end1) / 5.0;
        }
        palette[6] = 0.0;
        palette[7] = 255.0;
    }
    let mut bits: u64 = 0;
    for k in 0..6 {
        bits |= (bytes[2 + k] as u64) << (8 * k);
    }
    for texel in 0..16 {
        let index = ((bits >> (3 * texel)) & 7) as usize;
        let x = bx * 4 + texel % 4;
        let y = by * 4 + texel / 4;
        pixels[(y * width + x) * 4 + channel] = palette[index].round() as u8;
    }
}

fn block_size(format: u8) -> usize {
    if format == FORMAT_BC1 || format == FORMAT_BC4 {
        8
    } else {
        16
    }
}

/// The byte size of one mip in the file and its row pitch.
fn mip_layout(format: u8, width: usize, height: usize) -> (usize, usize) {
    if format == FORMAT_RGBA8 {
        let pitch = (width * 4).div_ceil(ROW_PITCH_ALIGNMENT) * ROW_PITCH_ALIGNMENT;
        (pitch, pitch * height)
    } else {
        let blocks_wide = width.div_ceil(4);
        let blocks_high = height.div_ceil(4);
        let pitch = (blocks_wide * block_size(format)).div_ceil(ROW_PITCH_ALIGNMENT) * ROW_PITCH_ALIGNMENT;
        (pitch, pitch * blocks_high)
    }
}

fn decode_mip(body: &[u8], format: u8, width: usize, height: usize) -> Option<Texture> {
    let (pitch, size) = mip_layout(format, width, height);
    if body.len() < size {
        return None;
    }
    if format == FORMAT_RGBA8 {
        let mut pixels = vec![0u8; width * height * 4];
        for y in 0..height {
            pixels[y * width * 4..(y + 1) * width * 4].copy_from_slice(&body[y * pitch..y * pitch + width * 4]);
        }
        return Some(Texture { width, height, pixels });
    }
    let padded_width = width.div_ceil(4) * 4;
    let padded_height = height.div_ceil(4) * 4;
    let mut pixels = vec![0u8; padded_width * padded_height * 4];
    let size = block_size(format);
    for by in 0..padded_height / 4 {
        for bx in 0..padded_width / 4 {
            let offset = by * pitch + bx * size;
            let block = &body[offset..offset + size];
            match format {
                FORMAT_BC1 => write_color_block(block, &mut pixels, padded_width, bx, by, false),
                FORMAT_BC3 => {
                    write_color_block(&block[8..], &mut pixels, padded_width, bx, by, true);
                    write_alpha_block(block, &mut pixels, padded_width, bx, by, 3);
                }
                _ => write_alpha_block(block, &mut pixels, padded_width, bx, by, 0),
            }
        }
    }
    if format == FORMAT_BC4 {
        for at in (0..pixels.len()).step_by(4) {
            pixels[at + 1] = pixels[at];
            pixels[at + 2] = pixels[at];
            pixels[at + 3] = 255;
        }
    }
    Some(Texture { width: padded_width, height: padded_height, pixels })
}

/// The texture at `max_texels` or less on its longer side: the first mip of the chain that fits,
/// or the largest halved down. None for a missing file or a format that is not decoded.
pub fn read_texture(game_dir: &Path, name: &str, max_texels: usize) -> Option<Texture> {
    let path = data_pc_path(game_dir, name, "texture");
    if !path.is_file() {
        return None;
    }
    let asset = read_asset(&path).ok()?;
    let header = &asset.header;
    if header.len() < 21 {
        return None;
    }
    let width = u16::from_le_bytes([header[12], header[13]]) as usize;
    let height = u16::from_le_bytes([header[14], header[15]]) as usize;
    let mips = u16::from_le_bytes([header[18], header[19]]) as usize;
    let format = header[20];
    if width == 0 || height == 0 || !matches!(format, FORMAT_BC1 | FORMAT_BC3 | FORMAT_BC4 | FORMAT_RGBA8) {
        return None;
    }
    // walk the chain to the first mip that is small enough
    let mut offset = 0;
    let mut level = 0;
    let (mut w, mut h) = (width, height);
    let mut chosen: Option<Texture> = None;
    while level < mips.max(1) {
        if w.max(h) <= max_texels || level + 1 == mips.max(1) {
            if offset <= asset.body.len() {
                chosen = decode_mip(&asset.body[offset..], format, w, h);
            }
            break;
        }
        let (_, size) = mip_layout(format, w, h);
        offset = (offset + size).div_ceil(MIP_ALIGNMENT) * MIP_ALIGNMENT;
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        level += 1;
    }
    let mut texture = match chosen {
        Some(texture) => texture,
        None => decode_mip(&asset.body, format, width, height)?,
    };
    while texture.width.max(texture.height) > max_texels {
        texture = texture.halve();
    }
    Some(texture)
}
