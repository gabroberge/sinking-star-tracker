//! The first frame of one of the game's sampled animations (`data/animation.package`,
//! `data-common/<clip>.anim`) and linear blend skinning with it, so a sleeping monster's icon shows
//! its idle pose instead of the bind pose.

use std::path::Path;

use super::mesh::Mesh;
use crate::gamedata::archive::Archive;

const PARENTS_AT: usize = 74;
const RECORD_SIZE: usize = 44;
const NO_PARENT: u16 = 0xffff;
const CENTIMETRE: f64 = 0.01;
const POSITION_CONSTANT: u32 = 1;
const ROTATION_CONSTANT: u32 = 2;
const ROTATION_IDENTITY: u32 = 16;

/// A 4×4 matrix in column-major order.
pub type Matrix = [f64; 16];

pub struct Bone {
    pub parent: Option<usize>,
    pub translation: [f64; 3],
    pub rotation: [f64; 4],
}

fn identity() -> Matrix {
    let mut m = [0.0; 16];
    m[0] = 1.0;
    m[5] = 1.0;
    m[10] = 1.0;
    m[15] = 1.0;
    m
}

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut result = [0.0; 16];
    for column in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[column * 4 + k];
            }
            result[column * 4 + row] = sum;
        }
    }
    result
}

/// Rotation by the bone's quaternion, then the translation.
fn local_matrix(bone: &Bone) -> Matrix {
    let [x, y, z, w] = bone.rotation;
    let length = (x * x + y * y + z * z + w * w).sqrt();
    let length = if length == 0.0 { 1.0 } else { length };
    let (qx, qy, qz, qw) = (x / length, y / length, z / length, w / length);
    let rotation = [
        [1.0 - 2.0 * (qy * qy + qz * qz), 2.0 * (qx * qy - qz * qw), 2.0 * (qx * qz + qy * qw)],
        [2.0 * (qx * qy + qz * qw), 1.0 - 2.0 * (qx * qx + qz * qz), 2.0 * (qy * qz - qx * qw)],
        [2.0 * (qx * qz - qy * qw), 2.0 * (qy * qz + qx * qw), 1.0 - 2.0 * (qx * qx + qy * qy)],
    ];
    let mut m = identity();
    for row in 0..3 {
        for column in 0..3 {
            m[column * 4 + row] = rotation[row][column];
        }
        m[12 + row] = bone.translation[row];
    }
    m
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn f32_at(bytes: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The skeleton of a clip with every bone's local transform at frame 0, translations in centimetres.
pub fn read_first_frame(game_dir: &Path, clip: &str) -> Result<Vec<Bone>, String> {
    let archive = Archive::open(&game_dir.join("data").join("animation.package")).map_err(|e| e.to_string())?;
    let file = archive.read(&format!("data-common/{clip}.anim")).map_err(|e| e.to_string())?;
    let bad = || format!("{clip}: not a readable animation");
    if file.get(0..4) != Some(b"Anim") {
        return Err(bad());
    }
    let bone_count = u32_at(&file, 10).ok_or_else(bad)? as usize;
    if bone_count > 4096 {
        return Err(bad());
    }
    // the records, like the curves after the names, start on a 4-byte boundary
    let records_at = (PARENTS_AT + 2 * bone_count + 3) & !3;
    let mut names_at = records_at + RECORD_SIZE * bone_count;
    for _ in 0..bone_count {
        let length = *file.get(names_at).ok_or_else(bad)? as usize;
        names_at += length + 2;
    }
    let curves_at = (names_at + 3) & !3;
    let mut bones = Vec::with_capacity(bone_count);
    for index in 0..bone_count {
        let at = records_at + RECORD_SIZE * index;
        let flags = u32_at(&file, at).ok_or_else(bad)?;
        let mut cursor = curves_at + u32_at(&file, at + 4).ok_or_else(bad)? as usize;
        let float = |offset: usize| f32_at(&file, at + offset).map(f64::from).ok_or_else(bad);
        let parent = u16_at(&file, PARENTS_AT + 2 * index).ok_or_else(bad)?;
        let mut translation = [float(24)?, float(28)?, float(32)?];
        if flags & POSITION_CONSTANT == 0 {
            for (axis, value) in translation.iter_mut().enumerate() {
                let t = u16_at(&file, cursor).ok_or_else(bad)? as f64 / 65535.0;
                cursor += 2;
                *value = t * float(12 + 4 * axis)? + (1.0 - t) * float(24 + 4 * axis)?;
            }
        }
        let mut rotation = [0.0, 0.0, 0.0, 1.0];
        let has_rotation = flags & (ROTATION_CONSTANT | ROTATION_IDENTITY) != (ROTATION_CONSTANT | ROTATION_IDENTITY);
        if has_rotation {
            for (k, value) in rotation.iter_mut().enumerate() {
                *value = u16_at(&file, cursor + 2 * k).ok_or_else(bad)? as i16 as f64 / 32767.0;
            }
        }
        bones.push(Bone { parent: (parent != NO_PARENT).then_some(parent as usize), translation, rotation });
    }
    Ok(bones)
}

/// The world matrix of every bone; parents precede their children.
pub fn world_matrices(bones: &[Bone]) -> Vec<Matrix> {
    let mut worlds: Vec<Matrix> = Vec::with_capacity(bones.len());
    for bone in bones {
        let local = local_matrix(bone);
        let world = match bone.parent {
            Some(parent) if parent < worlds.len() => multiply(&worlds[parent], &local),
            _ => local,
        };
        worlds.push(world);
    }
    worlds
}

/// Linear blend skinning: the mesh positions in metres and its normals moved from the bind pose to
/// the pose; None for a mesh without skin data or a pose that does not fit it.
pub fn skin_mesh(mesh: &Mesh, pose: &[Matrix]) -> Option<(Vec<f32>, Vec<f32>)> {
    let skin = mesh.skin.as_ref()?;
    if skin.nodes.len() > pose.len() || skin.data.len() < mesh.vertex_count * 8 {
        return None;
    }
    let skinning: Vec<Matrix> = skin
        .nodes
        .iter()
        .enumerate()
        .map(|(bone, node)| {
            let scale = node.inverse_bind[15] as f64;
            let scale = if scale == 0.0 { 1.0 } else { scale };
            let mut inverse = [0.0; 16];
            for k in 0..16 {
                inverse[k] = node.inverse_bind[k] as f64 / scale;
            }
            multiply(&pose[bone], &inverse)
        })
        .collect();
    let mut positions = vec![0f32; mesh.vertex_count * 3];
    let mut normals = vec![0f32; mesh.vertex_count * 3];
    for vertex in 0..mesh.vertex_count {
        let at = vertex * 3;
        let (x, y, z) = (mesh.positions[at] as f64, mesh.positions[at + 1] as f64, mesh.positions[at + 2] as f64);
        let (nx, ny, nz) = (mesh.normals[at] as f64, mesh.normals[at + 1] as f64, mesh.normals[at + 2] as f64);
        let mut position = [0.0; 3];
        let mut normal = [0.0; 3];
        for slot in 0..4 {
            let weight = skin.data[vertex * 8 + slot] as f64 / 255.0;
            if weight == 0.0 {
                continue;
            }
            let Some(m) = skinning.get(skin.data[vertex * 8 + 4 + slot] as usize) else { continue };
            for axis in 0..3 {
                position[axis] += weight * (m[axis] * x + m[4 + axis] * y + m[8 + axis] * z + m[12 + axis]);
                normal[axis] += weight * (m[axis] * nx + m[4 + axis] * ny + m[8 + axis] * nz);
            }
        }
        let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
        let length = if length == 0.0 { 1.0 } else { length };
        for axis in 0..3 {
            positions[at + axis] = (position[axis] * CENTIMETRE) as f32;
            normals[at + axis] = (normal[axis] / length) as f32;
        }
    }
    Some((positions, normals))
}
