//! The game's meshes (`data-pc/<mesh>.compressed_mesh`): positions, texture coordinates, normals,
//! vertex colours (default paint), the LODs' triangle lists, the material names and the skin.

use std::path::Path;

use super::asset::{data_pc_path, read_asset, Cursor};

#[derive(Debug, Clone)]
pub struct TriangleList {
    pub material: usize,
    pub count: usize,
    pub first: usize,
}

#[derive(Debug, Clone)]
pub struct Lod {
    pub lists: Vec<TriangleList>,
    pub indices: Vec<u32>,
}

/// A node of a skinned mesh's skeleton.
#[derive(Debug, Clone)]
pub struct MeshNode {
    pub name: String,
    /// Row-vector convention, translation in the last row, last element 0.01.
    pub inverse_bind: [f32; 16],
}

/// The skin of a mesh: per vertex 4 weights (summing to 255) then 4 node indices, and the nodes.
#[derive(Debug, Clone)]
pub struct Skin {
    pub data: Vec<u8>,
    pub nodes: Vec<MeshNode>,
}

#[derive(Debug)]
pub struct Mesh {
    pub name: String,
    pub checksum: u32,
    pub vertex_count: usize,
    pub skinned: bool,
    /// x, y, z per vertex, in the entity's space.
    pub positions: Vec<f32>,
    pub uvs: Vec<f32>,
    pub normals: Vec<f32>,
    /// RGBA per vertex: the default paint.
    pub colors: Vec<u8>,
    pub lods: Vec<Lod>,
    pub materials: Vec<String>,
    /// Bounding box: min xyz, max xyz.
    pub bounds: [[f32; 3]; 2],
    /// The skin of a skinned mesh, when its skeleton could be read.
    pub skin: Option<Skin>,
}

impl Mesh {
    /// The triangles of a LOD, in a rough budget: the LOD with the most detail whose index count
    /// fits `max_indices`, else the coarsest.
    pub fn lod_for(&self, max_indices: usize) -> &Lod {
        self.lods.iter().find(|lod| lod.indices.len() <= max_indices).unwrap_or_else(|| self.lods.last().expect("a mesh has a LOD"))
    }
}

pub fn read_mesh(game_dir: &Path, name: &str) -> Result<Mesh, String> {
    let asset = read_asset(&data_pc_path(game_dir, name, "compressed_mesh"))?;
    let body = &asset.body;
    let mut c = Cursor::new(body);
    let lod_count = c.u32()? as usize;
    let vertex_count = c.u32()? as usize;
    let checksum = c.u32()?;
    let flags = c.u32()?;
    let skinned = (flags >> 16) & 0xff != 0;
    let mut bounds = [[0f32; 3]; 2];
    for corner in bounds.iter_mut() {
        for axis in corner.iter_mut() {
            *axis = c.f32()?;
        }
    }
    c.skip(2 * 4 + 4)?;
    let list_count = c.u32()? as usize;
    if lod_count == 0 || lod_count > 8 || vertex_count > 50_000_000 {
        return Err(format!("{name}: implausible mesh header"));
    }
    let stride = if skinned { 20 } else { 12 };
    let mut positions = Vec::with_capacity(vertex_count * 3);
    let mut skin_data = Vec::with_capacity(if skinned { vertex_count * 8 } else { 0 });
    for _ in 0..vertex_count {
        positions.push(c.f32()?);
        positions.push(c.f32()?);
        positions.push(c.f32()?);
        if skinned {
            let start = c.pos;
            c.skip(stride - 12)?;
            skin_data.extend_from_slice(&body[start..start + 8]);
        }
    }
    let mut uvs = Vec::with_capacity(vertex_count * 2);
    let mut normals = Vec::with_capacity(vertex_count * 3);
    for _ in 0..vertex_count {
        uvs.push(c.f32()?);
        uvs.push(c.f32()?);
        c.skip(4)?;
        let packed = c.u32()?;
        let x = (packed & 1023) as f32 / 511.5 - 1.0;
        let y = ((packed >> 10) & 1023) as f32 / 511.5 - 1.0;
        let z = ((packed >> 20) & 1023) as f32 / 511.5 - 1.0;
        let length = (x * x + y * y + z * z).sqrt().max(1e-6);
        normals.push(x / length);
        normals.push(y / length);
        normals.push(z / length);
        c.skip(4)?;
    }
    let colors = {
        let start = c.pos;
        c.skip(vertex_count * 4)?;
        body[start..start + vertex_count * 4].to_vec()
    };
    let mut lods = Vec::with_capacity(lod_count);
    for _ in 0..lod_count {
        let mut lists = Vec::with_capacity(list_count);
        for _ in 0..list_count {
            let material = c.u32()? as usize;
            let count = c.u32()? as usize;
            let first = c.u32()? as usize;
            lists.push(TriangleList { material, count, first });
        }
        let index_count = c.u32()? as usize;
        let byte_size = c.u32()? as usize;
        let format = c.u16()?;
        let start = c.pos;
        c.skip(byte_size)?;
        let bytes = &body[start..start + byte_size];
        let indices: Vec<u32> = if format == 0 {
            bytes[..index_count.min(byte_size / 2) * 2].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u32).collect()
        } else {
            bytes.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect()
        };
        lods.push(Lod { lists, indices });
    }
    let mut materials = Vec::with_capacity(list_count);
    for _ in 0..list_count {
        materials.push(c.str16()?);
    }
    for lod in &lods {
        for list in &lod.lists {
            if list.first + list.count > lod.indices.len() {
                return Err(format!("{name}: a triangle list runs past its index buffer"));
            }
        }
        if lod.indices.iter().any(|&i| i as usize >= vertex_count) {
            return Err(format!("{name}: an index names no vertex"));
        }
    }
    // a skinned mesh ends with its skeleton; one that cannot be read leaves the mesh unposed
    let skin = if skinned { read_nodes(&mut c).ok().map(|nodes| Skin { data: skin_data, nodes }) } else { None };
    Ok(Mesh { name: name.to_string(), checksum, vertex_count, skinned, positions, uvs, normals, colors, lods, materials, bounds, skin })
}

fn read_nodes(c: &mut Cursor) -> Result<Vec<MeshNode>, String> {
    let count = c.u32()? as usize;
    if count > 1024 {
        return Err("implausible node count".to_string());
    }
    let mut nodes = Vec::with_capacity(count);
    for _ in 0..count {
        let name = c.str16()?;
        let mut inverse_bind = [0f32; 16];
        for value in inverse_bind.iter_mut() {
            *value = c.f32()?;
        }
        nodes.push(MeshNode { name, inverse_bind });
    }
    Ok(nodes)
}
