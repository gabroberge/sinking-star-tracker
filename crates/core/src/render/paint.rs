//! The per-entity vertex paint of a level (`data-common/<level>.all_paint_data`).

use std::collections::HashMap;
use std::path::Path;

use super::mesh::Mesh;

struct PaintArray {
    checksum: u32,
    start: usize,
    count: usize,
}

pub struct PaintData {
    file: Vec<u8>,
    arrays: Vec<PaintArray>,
    array_of_pid: HashMap<u32, usize>,
}

impl PaintData {
    pub fn read(game_dir: &Path, level: &str) -> Result<PaintData, String> {
        let path = game_dir.join("data-common").join(format!("{level}.all_paint_data"));
        let file = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if file.len() < 16 || &file[0..4] != b"allp" {
            return Err(format!("{level}: not a paint file"));
        }
        let u32_at = |at: usize| -> Result<usize, String> {
            file.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or_else(|| format!("{level}: paint file truncated"))
        };
        let entity_count = u32_at(8)?;
        let array_count = u32_at(12)?;
        let mut arrays = Vec::with_capacity(array_count);
        let mut pos = 16;
        for _ in 0..array_count {
            let checksum = u32_at(pos)? as u32;
            let count = u32_at(pos + 4)?;
            if pos + 8 + count * 4 > file.len() {
                return Err(format!("{level}: paint array past the end"));
            }
            arrays.push(PaintArray { checksum, start: pos + 8, count });
            pos += 8 + count * 4;
        }
        let mut array_of_pid = HashMap::with_capacity(entity_count);
        for _ in 0..entity_count {
            let pid = u32_at(pos)? as u32;
            let index = u32_at(pos + 4)?;
            array_of_pid.insert(pid, index);
            pos += 8;
        }
        Ok(PaintData { file, arrays, array_of_pid })
    }

    /// Where an entity's paint for a mesh lies in the file, when it has some that fit the mesh.
    pub fn range_for_mesh(&self, pid: u32, mesh: &Mesh) -> Option<std::ops::Range<usize>> {
        let paint = self.arrays.get(*self.array_of_pid.get(&pid)?)?;
        if paint.checksum != mesh.checksum || paint.count != mesh.vertex_count {
            return None;
        }
        Some(paint.start..paint.start + paint.count * 4)
    }

    /// The RGBA bytes of a range `range_for_mesh` gave.
    pub fn bytes(&self, range: &std::ops::Range<usize>) -> &[u8] {
        &self.file[range.clone()]
    }
}
