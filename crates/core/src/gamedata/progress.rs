//! Builds the progress data (overworld levels, unlock gates, towers, areas, map) from the level
//! entities, the areas, the fog, the map and the world model. The rules are described in
//! `docs/ANALYSIS.md`.

use std::collections::{HashMap, HashSet};

use super::areas::LevelAreas;
use super::fog::FogFile;
use super::levels::{entities_of, LevelEntities, LevelsData, PlacedEntity};
use super::mathutil::{imodulo, js_round, modulo, round_to, round_vector};
use super::package::{flags_of, get_f64, get_str, position_of, ref_of, truthy, vector_of, Fields, Package, PackageError, Value};
use super::tables::{LevelTable, NeedSource, WalkRoles};
use super::world::{WorldModel, MOVABLES};
use crate::data::*;

pub const FLAG_BITS: [(&str, u32); 6] =
    [("HEROES", 1), ("MIRRORS", 2), ("SKIPPING", 4), ("PROMESST", 8), ("UPSTAIRS", 16), ("DOWNSTAIRS", 32)];
const UNLOCK_KEYS: [&str; 4] = ["unlocked_by_id", "unlocked_by_id2", "unlocked_by_id3", "unlocked_by_id4"];
/// The Freezer model B mesh, a doorway; model A is a pod.
const DOORWAY_MESH: &str = "GAME_OVER_Freezer_B";
const POSITION_PLACES: usize = 2;
const DISTANCE_PLACES: usize = 1;
const HIGH_OR_LOW: u32 = 48;
const LOW: u32 = 32;
/// The Sign that opens the gold rooms counts as this many solved levels' worth of rank.
const GOLD_RANK: u32 = 4;
const TOWER_PAD_STYLE: &str = "SIXTEEN_POINTS";
const LAYER_RANK: [&str; 3] = ["ground", "sky", "underworld"];
const LOW_ENDING: &str = "ENDGAME3";

fn flag_bits(name: &str) -> Option<u32> {
    FLAG_BITS.iter().find(|(n, _)| *n == name).map(|(_, bits)| *bits)
}

fn flags_value(names: &[String]) -> u32 {
    names.iter().map(|name| flag_bits(name).unwrap_or(0)).sum()
}

fn flag(condition: bool) -> Option<u8> {
    if condition {
        Some(1)
    } else {
        None
    }
}

fn rounded_position(fields: &Fields) -> Position {
    round_vector(position_of(fields), POSITION_PLACES)
}

/// The pids a gate's id fields name (the ones that are set).
fn gate_ids(fields: &Fields, keys: &[&str]) -> Vec<u32> {
    keys.iter().map(|key| ref_of(fields.get(*key))).filter(|pid| *pid != 0).collect()
}

fn indices_of(pids: &[u32], index: &HashMap<u32, usize>) -> Vec<usize> {
    pids.iter().filter_map(|pid| index.get(pid).copied()).collect()
}

fn hub_of(layer: &str) -> &'static str {
    match layer {
        "ground" => "area_g_crossroads",
        "sky" => "area_s_upper_crossroads",
        "underworld" => "area_u_crossroads_low",
        _ => "",
    }
}

fn hue_of(red: f64, green: f64, blue: f64) -> f64 {
    let largest = red.max(green).max(blue);
    let smallest = red.min(green).min(blue);
    let spread = largest - smallest;
    let sector = if largest == red {
        ((green - blue) / spread) % 6.0
    } else if largest == green {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    modulo(sector * 60.0, 360.0)
}

fn glow_group_of(fields: &Fields) -> GlowGroup {
    let hue = hue_of(get_f64(fields, "color_active.x", 0.0), get_f64(fields, "color_active.y", 0.0), get_f64(fields, "color_active.z", 0.0));
    const GROUPS: [(GlowGroup, f64); 5] =
        [(GlowGroup::Orange, 40.0), (GlowGroup::Yellow, 70.0), (GlowGroup::Green, 160.0), (GlowGroup::Blue, 250.0), (GlowGroup::Purple, 340.0)];
    for (group, below) in GROUPS {
        if hue < below {
            return group;
        }
    }
    GlowGroup::Orange
}

fn build_levels(overworld: &LevelEntities) -> (Vec<ProgressLevel>, HashMap<u32, usize>) {
    let entries: Vec<&PlacedEntity> = entities_of(overworld, "Level_Entry")
        .iter()
        .filter(|entry| !truthy(&entry.fields, "currently_broken") && !truthy(&entry.fields, "currently_disfavored"))
        .collect();
    let index: HashMap<u32, usize> = entries.iter().enumerate().map(|(i, entry)| (entry.pid, i)).collect();
    let levels = entries
        .iter()
        .map(|entry| {
            let fields = &entry.fields;
            let required = gate_ids(fields, &UNLOCK_KEYS[..3]);
            let req = indices_of(&required, &index);
            let enabled = flag(!req.is_empty() && fields.get("enabled_t_target") == Some(&Value::Num(1.0)));
            let tower_flags = if truthy(fields, "tower_flags") { Some(flags_value(&flags_of(fields, "tower_flags"))) } else { None };
            let achievement = get_str(fields, "achievement", "");
            ProgressLevel {
                n: get_str(fields, "level_name", ""),
                p: rounded_position(fields),
                req,
                or: flag(truthy(fields, "unlock_is_or_gate") && required.len() > 1),
                en: enabled,
                t: tower_flags,
                glow: glow_group_of(fields),
                tower: flag(get_str(fields, "style", "") == TOWER_PAD_STYLE),
                d: flag(truthy(fields, "dropdown")),
                a: if achievement.is_empty() { None } else { Some(achievement) },
                ..Default::default()
            }
        })
        .collect();
    (levels, index)
}

/// The achievement that gates a find of the `intro` level; None for one open from the start.
fn credits_ending(name: &str) -> Result<Option<String>, PackageError> {
    Ok(match name {
        "intro_1" | "intro_before_teleporter" | "paradise_lost_invocation_2" => None,
        "audiolog_sky_10000_things" | "audiolog_sky_laws_of_form" | "jenga_dispenser" | "wizards_true_nature" => Some("ENDGAME2".to_string()),
        _ => Some(LOW_ENDING.to_string()),
    })
}
const ENDING_EXCEPTIONS: [&str; 7] = [
    "intro_1",
    "intro_before_teleporter",
    "paradise_lost_invocation_2",
    "audiolog_sky_10000_things",
    "audiolog_sky_laws_of_form",
    "jenga_dispenser",
    "wizards_true_nature",
];

fn build_credits(levels: &LevelsData) -> Result<Credits, PackageError> {
    let intro = &levels.intro;
    let overworld_names: HashSet<String> =
        entities_of(&levels.overworld, "Level_Entry").iter().map(|entry| get_str(&entry.fields, "level_name", "")).collect();
    let entries = entities_of(intro, "Level_Entry");
    let mut opened_by: HashMap<u32, Vec<&PlacedEntity>> = HashMap::new();
    let mut roots = Vec::new();
    for entry in entries {
        let opener = ref_of(entry.fields.get("unlocked_by_id"));
        if opener == 0 {
            roots.push(entry);
            continue;
        }
        opened_by.entry(opener).or_default().push(entry);
    }
    let mut chains = Vec::new();
    let mut find_names = HashSet::new();
    for root in roots {
        let mut chain = Vec::new();
        let mut counted = false;
        let mut entry = Some(root);
        while let Some(current) = entry {
            let name = get_str(&current.fields, "level_name", "");
            if overworld_names.contains(&name) {
                chain.push(CreditsLevel { n: name.clone(), e: None, o: Some(1) });
            } else {
                chain.push(CreditsLevel { n: name.clone(), e: credits_ending(&name)?, o: None });
                find_names.insert(name.clone());
                counted = true;
            }
            let opened = opened_by.get(&current.pid).map(Vec::as_slice).unwrap_or(&[]);
            if opened.len() > 1 {
                return Err(PackageError::Other(format!("intro level {name} opens more than one level")));
            }
            entry = opened.first().copied();
        }
        if counted {
            chains.push(chain);
        }
    }
    let mut logs = Vec::new();
    for log in entities_of(intro, "Voice_Log") {
        let name = get_str(&log.fields, "name", "");
        find_names.insert(name.clone());
        logs.push(CreditsLog { pid: log.pid, e: credits_ending(&name)?, name });
    }
    for name in ENDING_EXCEPTIONS {
        if !find_names.contains(name) {
            return Err(PackageError::Other(format!("credits gates name a find that intro does not have: {name}")));
        }
    }
    Ok(Credits { logs, chains })
}

/// The first decoded old value of a field in the overworld's entities of one type: the type's default.
fn type_default(pkg: &Package, type_name: &str, field: &str) -> Result<Option<Value>, PackageError> {
    let raw = pkg.raw_entities("overworld")?;
    for record in &raw.records {
        let (name, version) = &raw.header.types[record.type_index];
        if name != type_name {
            continue;
        }
        let pairs = pkg.decode_pairs(&record.blob, name, *version, raw.header.base)?;
        if let Some((_, old, _)) = pairs.into_iter().find(|(key, _, _)| key == field) {
            return Ok(Some(old));
        }
    }
    Ok(None)
}

/// Every entity of one type in the overworld package, without type defaults or rounding.
fn package_entities(pkg: &Package, type_name: &str) -> Result<Vec<(u32, Fields)>, PackageError> {
    let raw = pkg.raw_entities("overworld")?;
    let mut entities = Vec::new();
    for record in &raw.records {
        let (name, version) = &raw.header.types[record.type_index];
        if name != type_name {
            continue;
        }
        entities.push((record.pid, pkg.decode(&record.blob, name, *version, raw.header.base)?));
    }
    Ok(entities)
}

fn tower_order(first: &Tower, second: &Tower) -> std::cmp::Ordering {
    let first_high_or_low = (first.t & HIGH_OR_LOW != 0) as u32;
    let second_high_or_low = (second.t & HIGH_OR_LOW != 0) as u32;
    first_high_or_low
        .cmp(&second_high_or_low)
        .then((first.t & LOW).cmp(&(second.t & LOW)))
        .then(first.t.cmp(&second.t))
}

fn build_towers(pkg: &Package, overworld: &LevelEntities) -> Result<Vec<Tower>, PackageError> {
    let required_default = match type_default(pkg, "Tower", "levels_required")? {
        Some(Value::Num(n)) => n,
        _ => return Err(PackageError::Other("Tower.levels_required has no type default in the overworld package".into())),
    };
    let mut towers: Vec<Tower> = entities_of(overworld, "Tower")
        .iter()
        .map(|tower| Tower {
            pid: tower.pid,
            t: flags_value(&flags_of(&tower.fields, "tower_flags")),
            req: get_f64(&tower.fields, "levels_required", required_default) as usize,
            p: rounded_position(&tower.fields),
            pad: None,
            hub: None,
        })
        .collect();
    towers.sort_by(tower_order);
    Ok(towers)
}

fn add_tower_pads(overworld: &LevelEntities, towers: &mut [Tower], teleporters: &[Teleporter]) {
    for entity in entities_of(overworld, "Tower") {
        let pad_pid = ref_of(entity.fields.get("teleporter_id"));
        let Some(pad_index) = teleporters.iter().position(|pad| pad.pid == pad_pid) else { continue };
        let Some(tower) = towers.iter_mut().find(|candidate| candidate.pid == entity.pid) else { continue };
        if teleporters[pad_index].is_major() {
            tower.hub = Some(pad_index);
        } else {
            tower.pad = Some(pad_index);
        }
    }
}

/// The position of the overworld entity with this pid among the progression entities, whatever its type.
fn entity_position(overworld: &LevelEntities, pid: u32) -> Option<Position> {
    for entities in overworld.values() {
        if let Some(found) = entities.iter().find(|entity| entity.pid == pid) {
            return Some(rounded_position(&found.fields));
        }
    }
    None
}

fn tower_index_of(towers: &[Tower], pid: u32) -> Result<usize, PackageError> {
    towers.iter().position(|tower| tower.pid == pid).ok_or_else(|| PackageError::Other(format!("Sign names an unknown Tower {pid}")))
}

fn freezer_signs(ids: &[u32], index: &HashMap<u32, usize>, signs: &HashMap<u32, &Fields>, towers: &[Tower]) -> Result<Vec<FreezerSign>, PackageError> {
    let mut listed = Vec::new();
    for &pid in ids {
        if index.contains_key(&pid) {
            continue;
        }
        let Some(sign) = signs.get(&pid) else {
            listed.push(FreezerSign { pid, rank: None, tower: None, gold: None });
            continue;
        };
        let rank = get_f64(sign, "unlock_freezers_with_rank", 0.0) as u32;
        if rank != 0 {
            listed.push(FreezerSign { pid, rank: Some(rank), tower: None, gold: None });
        } else if truthy(sign, "tower_id") {
            listed.push(FreezerSign { pid, rank: None, tower: Some(tower_index_of(towers, ref_of(sign.get("tower_id")))?), gold: None });
        } else if truthy(sign, "gold_room_connection_unlocker") {
            listed.push(FreezerSign { pid, rank: None, tower: None, gold: Some(GOLD_RANK) });
        } else {
            listed.push(FreezerSign { pid, rank: None, tower: None, gold: None });
        }
    }
    Ok(listed)
}

fn build_freezers<'a>(
    overworld: &'a LevelEntities,
    index: &HashMap<u32, usize>,
    towers: &[Tower],
    layer_of: &dyn Fn(f64) -> u32,
) -> Result<(Vec<Freezer>, Vec<(u32, &'a Fields)>), PackageError> {
    let sign_rows: Vec<(u32, &Fields)> = entities_of(overworld, "Sign").iter().map(|sign| (sign.pid, &sign.fields)).collect();
    let signs: HashMap<u32, &Fields> = sign_rows.iter().copied().collect();
    let mut freezers = Vec::new();
    for freezer in entities_of(overworld, "Freezer") {
        let fields = &freezer.fields;
        let ids = gate_ids(fields, &UNLOCK_KEYS);
        let p = rounded_position(fields);
        let req = indices_of(&ids, index);
        let has_partial = match fields.get("partial_solve_count") {
            None => false,
            Some(Value::Num(n)) => *n != -1.0,
            Some(_) => true,
        };
        let listed_signs = if req.len() != ids.len() { Some(freezer_signs(&ids, index, &signs, towers)?) } else { None };
        freezers.push(Freezer {
            pid: freezer.pid,
            p,
            req,
            l: layer_of(p[2]),
            or: flag(truthy(fields, "unlock_is_or_gate") && ids.len() > 1),
            signs: listed_signs,
            partial: flag(has_partial),
            judge: flag(truthy(fields, "judge_unlock_level")),
            doorway: flag(get_str(fields, "base.mesh", "") == DOORWAY_MESH),
            holds: None,
        });
    }
    Ok((freezers, sign_rows))
}

fn build_sign_rows(signs: &[(u32, &Fields)], freezers: &[Freezer], towers: &[Tower], layer_of: &dyn Fn(f64) -> u32) -> Result<Vec<Sign>, PackageError> {
    let mut rows = Vec::new();
    for (pid, sign) in signs {
        let rank = get_f64(sign, "unlock_freezers_with_rank", 0.0) as u32;
        let gates: Vec<usize> = freezers
            .iter()
            .enumerate()
            .filter(|(_, freezer)| freezer.signs.as_ref().map(|list| list.iter().any(|entry| entry.pid == *pid)).unwrap_or(false))
            .map(|(i, _)| i)
            .collect();
        let p = rounded_position(sign);
        let mut row = Sign { pid: *pid, p, l: layer_of(p[2]), rank: None, tower: None, gold: None, status: None, gates: Vec::new() };
        if rank != 0 {
            row.rank = Some(rank);
        } else if !gates.is_empty() && truthy(sign, "tower_id") {
            row.tower = Some(tower_index_of(towers, ref_of(sign.get("tower_id")))?);
        } else if !gates.is_empty() && truthy(sign, "gold_room_connection_unlocker") {
            row.gold = Some(GOLD_RANK);
        } else if get_str(sign, "display_hook", "") == "TOWER_STATUS" && truthy(sign, "tower_id") {
            row.tower = Some(tower_index_of(towers, ref_of(sign.get("tower_id")))?);
            row.status = Some(1);
        } else {
            continue;
        }
        row.gates = gates;
        rows.push(row);
    }
    Ok(rows)
}

/// Each level's first set that is not a drafts set, with its place in the set (levels that exist only).
fn assign_sets(level_data: &LevelsData, levels: &mut [ProgressLevel]) -> Vec<LevelSet> {
    let known: HashSet<&str> = level_data.level_names.iter().map(String::as_str).collect();
    let mut in_set: HashMap<&str, (&str, usize, usize)> = HashMap::new();
    for (name, all_members) in &level_data.level_sets {
        let members: Vec<&str> = all_members.iter().map(String::as_str).filter(|member| known.contains(member)).collect();
        for (position, member) in members.iter().enumerate() {
            let replace = match in_set.get(member) {
                None => true,
                Some((current, _, _)) => current.starts_with("drafts") && !name.starts_with("drafts"),
            };
            if replace {
                in_set.insert(member, (name.as_str(), position + 1, members.len()));
            }
        }
    }
    let mut table: Vec<LevelSet> = Vec::new();
    for level in levels.iter_mut() {
        let Some(&(set_name, place, size)) = in_set.get(level.n.as_str()) else { continue };
        let table_index = match table.iter().position(|entry| entry.name == set_name) {
            Some(index) => index,
            None => {
                table.push(LevelSet { name: set_name.to_string(), n: size });
                table.len() - 1
            }
        };
        level.set = Some([table_index, place]);
    }
    table
}

/// The ways into the endgame areas, which the walk does not find: rows [level, gates, replace].
fn build_endgame_way_ins(levels: &[ProgressLevel], sets: &[LevelSet], freezers: &[Freezer], sign_rows: &[Sign], towers: &[Tower]) -> Vec<EndgameWayIn> {
    let mut rows: Vec<EndgameWayIn> = Vec::new();
    let members_of = |name: &str| -> Vec<usize> {
        let set_index = sets.iter().position(|set| set.name == name);
        let mut members: Vec<usize> = (0..levels.len()).filter(|&i| levels[i].set.map(|s| Some(s[0]) == set_index).unwrap_or(false)).collect();
        members.sort_by_key(|&i| levels[i].set.unwrap()[1]);
        members
    };
    let set_gates = |members: &[usize]| -> Vec<usize> {
        (0..freezers.len())
            .filter(|&fi| {
                let freezer = &freezers[fi];
                freezer.signs.as_ref().map(Vec::is_empty).unwrap_or(true) && !freezer.req.is_empty() && freezer.req.iter().all(|j| members.contains(j))
            })
            .collect()
    };
    let gold = sign_rows.iter().find(|row| row.gold.is_some());
    for (i, level) in levels.iter().enumerate() {
        if level.a.as_deref() == Some("ENDGAME1") {
            if let Some(gold) = gold {
                rows.push((i, gold.gates.clone(), 1));
            }
        }
    }

    let room = members_of("endgame2");
    let high = room.iter().copied().find(|&i| levels[i].a.as_deref() == Some("ENDGAME2"));
    let floor: Vec<usize> = room.iter().copied().filter(|&i| Some(i) != high).collect();
    if !floor.is_empty() {
        let span = |axis: usize| -> (f64, f64) {
            let values = floor.iter().map(|&i| levels[i].p[axis]);
            (values.clone().fold(f64::INFINITY, f64::min), values.fold(f64::NEG_INFINITY, f64::max))
        };
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        let room_z = floor.iter().map(|&i| levels[i].p[2]).fold(f64::INFINITY, f64::min);
        let within = |p: &Position| p[0] >= x0 && p[0] <= x1 && p[1] >= y0 && p[1] <= y1;
        let mut lift: Vec<usize> = Vec::new();
        for row in sign_rows {
            let Some(tower) = row.tower else { continue };
            if towers[tower].t & 16 == 0 || !within(&row.p) || row.p[2] >= room_z {
                continue;
            }
            lift.extend(row.gates.iter().copied());
        }
        let mut lift_sorted = lift.clone();
        lift_sorted.sort_unstable();
        for &i in &floor {
            rows.push((i, lift_sorted.clone(), 0));
        }
        if let Some(high) = high {
            let below: Vec<usize> = set_gates(&room).into_iter().filter(|&fi| !freezers[fi].req.contains(&high)).collect();
            rows.push((high, below, 0));
        }
    }

    let chain = members_of("endgame3");
    let place: HashMap<usize, usize> = chain.iter().enumerate().map(|(n, &i)| (i, n)).collect();
    let place_of = |level: usize| place[&level];
    let needing = |i: usize| -> HashSet<usize> {
        let mut out: HashSet<usize> = HashSet::from([i]);
        let mut grew = true;
        while grew {
            grew = false;
            for &j in &chain {
                if !out.contains(&j) && levels[j].req.iter().any(|r| out.contains(r)) {
                    out.insert(j);
                    grew = true;
                }
            }
        }
        out
    };
    let chain_gates = set_gates(&chain);
    for &i in &chain {
        let needs = needing(i);
        let before: Vec<usize> = chain_gates
            .iter()
            .copied()
            .filter(|&fi| {
                let opener = &freezers[fi].req;
                opener.iter().all(|&j| place_of(j) < place_of(i)) && !opener.iter().any(|j| needs.contains(j))
            })
            .collect();
        let latest_of = |fi: usize| freezers[fi].req.iter().map(|&j| place_of(j) as i64).max().unwrap_or(i64::MIN);
        let latest = before.iter().map(|&fi| latest_of(fi)).fold(-1i64, i64::max);
        let gates: Vec<usize> = before.into_iter().filter(|&fi| latest_of(fi) == latest).collect();
        rows.push((i, gates, 1));
    }
    rows.sort_by_key(|row| row.0);
    rows
}

fn wrap_distance(delta: f64, size: Option<f64>) -> f64 {
    match size {
        None => delta.abs(),
        Some(size) if size == 0.0 => delta.abs(),
        Some(size) => modulo(delta, size).min(modulo(-delta, size)),
    }
}

fn build_named_areas(area_data: &LevelAreas, levels: &mut [ProgressLevel], world_map: &ProgressMap) -> Vec<NamedArea> {
    let names: Vec<&str> = area_data.areas.iter().map(|(name, _)| name.as_str()).collect();
    let index_of = |name: &str| names.iter().position(|n| *n == name);
    let mut areas: Vec<NamedArea> = area_data
        .areas
        .iter()
        .map(|(name, area)| {
            let prefix = name.split('_').nth(1).and_then(|part| part.chars().next());
            let layer = match prefix {
                Some('g') => "ground",
                Some('s') => "sky",
                Some('u') => "underworld",
                _ => "ground",
            };
            NamedArea {
                local_area_name: name.clone(),
                area: Area {
                    display: area.display_name.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| name.clone()),
                    image: area.local_area_image.clone(),
                    p: area.map_label_position.unwrap_or(area.position),
                    pin: area.pin,
                    boxes: area.local_area_boxes.clone(),
                    layer: layer.to_string(),
                    order: 0,
                },
            }
        })
        .collect();
    for level in levels.iter_mut() {
        let Some(info) = area_data.levels.get(&level.n) else { continue };
        if let Some(area) = info.local_area_name.as_deref().filter(|n| !n.is_empty()).and_then(index_of) {
            level.area = Some(area);
            if let Some(overlap) = &info.overlap {
                level.overlap = Some(overlap.iter().map(|(name, priority)| (index_of(name).map(|i| i as i64).unwrap_or(-1) as usize, *priority)).collect());
            }
        } else if let Some(area) = info.nearest_local_area_name.as_deref().filter(|n| !n.is_empty()).and_then(index_of) {
            level.area = Some(area);
            level.area_near = Some(1);
        }
    }
    let width = Some(world_map.size[0] as f64);
    let height = Some(world_map.size[1] as f64);
    let positions: HashMap<&str, Position> = areas.iter().map(|a| (a.local_area_name.as_str(), a.area.p)).collect();
    let hub_distance: Vec<f64> = areas
        .iter()
        .map(|area| {
            let hub = positions.get(hub_of(&area.area.layer)).copied().unwrap_or(area.area.p);
            let dx = wrap_distance(area.area.p[0] - hub[0], width);
            let dy = wrap_distance(area.area.p[1] - hub[1], height);
            round_to((dx * dx + dy * dy).sqrt(), DISTANCE_PLACES)
        })
        .collect();
    let mut order: Vec<usize> = (0..areas.len()).collect();
    order.sort_by(|&first, &second| {
        let rank = |i: usize| LAYER_RANK.iter().position(|l| *l == areas[i].area.layer).map(|r| r as i64).unwrap_or(-1);
        rank(first).cmp(&rank(second)).then(hub_distance[first].partial_cmp(&hub_distance[second]).unwrap_or(std::cmp::Ordering::Equal))
    });
    for (rank, &area_index) in order.iter().enumerate() {
        areas[area_index].area.order = rank;
    }
    areas
}

fn build_fog_summary(fog: &FogFile) -> ProgressFog {
    ProgressFog {
        grid: fog.grid.clone(),
        primary: fog.primary.iter().map(|entry| FogPrimary { pid: entry.pid, layer: entry.layer }).collect(),
        boxes: fog
            .boxes
            .iter()
            .filter(|b| !b.only_overhang)
            .map(|b| FogBox { pid: b.pid, layer: b.layer, min: b.min, max: b.max })
            .collect(),
        levels: fog.level_entries.iter().map(|(name, layer, region)| (name.clone(), (*layer, *region))).collect(),
        start: fog.start.clone(),
    }
}

/// Per map layer, the box of its MAIN_MAP Camera_Marker: centre, extents.
fn add_main_boxes(pkg: &Package, world_map: &mut ProgressMap) -> Result<(), PackageError> {
    for (_, fields) in package_entities(pkg, "Camera_Marker")? {
        if get_str(&fields, "overhead_map_type", "") != "MAIN_MAP" {
            continue;
        }
        let centre = rounded_position(&fields);
        let extents = round_vector(vector_of(&fields, "props.box_extents", [0.0; 3]), POSITION_PLACES);
        let z = centre[2];
        let Some(layer) = world_map.layers.iter().find(|candidate| candidate.z[0] <= z && z < candidate.z[1]) else { continue };
        world_map.main_box.get_or_insert_with(HashMap::new).insert(layer.key.clone(), MapBox { c: centre, e: extents });
    }
    Ok(())
}

// ---- cage contents -------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct HeldObject {
    name: String,
    pid: u32,
    type_name: String,
    p: Position,
}

const SIDE_NAMES: [&str; 4] = ["east", "north", "west", "south"];
const MOVABLE_NAMES: [&str; 5] = ["gem", "light", "mirror", "rover", "friendly-dragon"];

fn light_name(color: &str, side: i64, up: i64, down: i64) -> Option<String> {
    if up != 0 {
        return Some(format!("held-light-{color}-up"));
    }
    if down != 0 {
        return Some(format!("held-light-{color}-down"));
    }
    if side < 0 {
        return None;
    }
    Some(format!("held-light-{color}-{}", SIDE_NAMES[side as usize]))
}

/// The key "i,j,z" of the grid cell a world position lies in, wrapped onto the grid.
fn cell_key(p: &Position, grid: &WorldGrid) -> (i64, i64, i64) {
    let corner_x = grid.corner[0] as i64;
    let corner_y = grid.corner[1] as i64;
    let i = imodulo(js_round(p[0]) as i64 - corner_x, grid.size[0] as i64);
    let j = imodulo(js_round(p[1]) as i64 - corner_y, grid.size[1] as i64);
    (i, j, js_round(p[2]) as i64)
}

/// The held objects by cell, in first-seen order of cell and of kind: every existing Rock, movable,
/// Monster, Wardrobe, Tree and Lily.
fn objects_by_cell(world: &WorldModel, pkg: &Package) -> Vec<((i64, i64, i64), Vec<HeldObject>)> {
    let color_names: HashMap<i64, String> = pkg
        .schema
        .enums
        .get("Promesst_Power")
        .map(|e| e.values.iter().map(|(name, value)| (*value, name.to_lowercase())).collect())
        .unwrap_or_default();
    let facings: HashMap<u32, (i64, i64)> = world.mirror_facings.iter().map(|(pid, turns, shape)| (*pid, (*turns, *shape))).collect();
    let lights: HashMap<u32, &super::world::Row> = world.lights.iter().map(|row| (row.pid, row)).collect();
    let skippable: HashSet<u32> = world.skippable.iter().copied().collect();
    let mirrorable: HashSet<u32> = world.mirrorable.iter().copied().collect();
    let corner_x = world.grid.corner[0];
    let corner_y = world.grid.corner[1];
    let mut cells: Vec<((i64, i64, i64), Vec<HeldObject>)> = Vec::new();
    let mut cell_index: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut add = |i: i64, j: i64, z: i64, exists: Option<u8>, name: Option<String>, pid: u32, type_name: &str| {
        if exists == Some(0) {
            return;
        }
        let Some(name) = name else { return };
        let key = (i, j, z);
        let index = *cell_index.entry(key).or_insert_with(|| {
            cells.push((key, Vec::new()));
            cells.len() - 1
        });
        let objects = &mut cells[index].1;
        if !objects.iter().any(|o| o.name == name) {
            objects.push(HeldObject { name, pid, type_name: type_name.to_string(), p: [corner_x + i as f64, corner_y + j as f64, z as f64] });
        }
    };
    for rock in &world.rocks {
        let [i, j, z] = rock.cell;
        let name = if skippable.contains(&rock.pid) {
            "held-skipping-stone"
        } else if mirrorable.contains(&rock.pid) {
            "held-crystal"
        } else {
            "held-rock"
        };
        add(i, j, z, rock.exists, Some(name.to_string()), rock.pid, "Rock");
    }
    for movable in &world.movables {
        let kind = movable.kind as usize;
        let type_name = MOVABLES.get(kind);
        let mut name = None;
        if kind == 1 {
            if let Some(light) = lights.get(&movable.pid) {
                if let Some(color) = color_names.get(&light.extra[4]) {
                    name = light_name(color, light.extra[0], light.extra[1], light.extra[2]);
                }
            }
        } else if kind == 2 {
            if let Some((turns, shape)) = facings.get(&movable.pid) {
                let mut text = format!("held-mirror-{turns}-{shape}");
                if world.magic_mirrors.contains(&movable.pid) {
                    text.push_str("-magic");
                }
                name = Some(text);
            }
        } else if type_name.is_some() {
            name = Some(format!("held-{}", MOVABLE_NAMES[kind]));
        }
        if let Some(type_name) = type_name {
            add(movable.i as i64, movable.j as i64, movable.z as i64, movable.exists, name, movable.pid, type_name);
        }
    }
    for monster in &world.monsters {
        let [i, j, z] = monster.cell;
        let kind = monster.extra[0];
        if kind == -1 {
            add(i, j, z, monster.exists, Some("held-goblin".to_string()), monster.pid, "Monster");
        } else if kind >= 0 {
            add(i, j, z, monster.exists, Some("held-dragon".to_string()), monster.pid, "Monster");
        }
    }
    for wardrobe in &world.wardrobes {
        let [i, j, z] = wardrobe.cell;
        add(i, j, z, wardrobe.exists, Some("held-wardrobe".to_string()), wardrobe.pid, "Wardrobe");
    }
    for tree in &world.trees {
        let [i, j, z] = tree.cell;
        add(i, j, z, tree.exists, Some("held-tree".to_string()), tree.pid, "Tree");
    }
    for lily in &world.lilies {
        let [i, j, z] = lily.cell;
        add(i, j, z, lily.exists, Some("held-lily".to_string()), lily.pid, "Lily");
    }
    cells
}

/// One placed entity per kind of held object, for the kind's icon: the first of the kind, except
/// that a kind drawn in several meshes (the Rocks) takes the most common one.
pub fn held_kinds(world: &WorldModel, pkg: &Package) -> Result<Vec<HeldKind>, PackageError> {
    let types: HashSet<&str> = ["Rock", "Gem", "Promesst_Light", "Mirror", "Rover", "Friendly_Dragon", "Monster", "Wardrobe", "Tree", "Lily"].into_iter().collect();
    let mesh_of: HashMap<u32, String> = pkg.level("overworld", Some(&types))?.into_iter().map(|entity| (entity.pid, get_str(&entity.fields, "base.mesh", ""))).collect();
    let cells = objects_by_cell(world, pkg);
    let objects: Vec<&HeldObject> = cells.iter().flat_map(|(_, objects)| objects.iter()).collect();
    let mesh = |object: &HeldObject| mesh_of.get(&object.pid).cloned().unwrap_or_default();
    let mut counts: HashMap<(String, String), usize> = HashMap::new();
    for object in &objects {
        *counts.entry((object.name.clone(), mesh(object))).or_default() += 1;
    }
    let mut kinds: Vec<HeldKind> = Vec::new();
    for object in objects {
        let mesh_name = mesh(object);
        let count = counts[&(object.name.clone(), mesh_name.clone())];
        let kind = HeldKind { name: object.name.clone(), pid: object.pid, type_name: object.type_name.clone(), mesh: mesh_name };
        match kinds.iter_mut().find(|k| k.name == object.name) {
            Some(best) => {
                if count > counts[&(best.name.clone(), best.mesh.clone())] {
                    *best = kind;
                }
            }
            None => kinds.push(kind),
        }
    }
    kinds.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(kinds)
}

/// Sets `holds` on each Freezer whose cell holds exactly one kind of existing object, and lists the
/// objects the map draws: every object with an icon that does not share a cell with a Freezer.
fn add_freezer_contents_and_objects(freezers: &mut Vec<Freezer>, world: &WorldModel, pkg: &Package) -> MapObjects {
    let cells = objects_by_cell(world, pkg);
    let by_cell: HashMap<(i64, i64, i64), &Vec<HeldObject>> = cells.iter().map(|(key, objects)| (*key, objects)).collect();
    let freezer_cells: HashSet<(i64, i64, i64)> = freezers.iter().map(|freezer| cell_key(&freezer.p, &world.grid)).collect();
    for freezer in freezers.iter_mut() {
        if let Some(objects) = by_cell.get(&cell_key(&freezer.p, &world.grid)) {
            if objects.len() == 1 {
                freezer.holds = Some(objects[0].name.clone());
            }
        }
    }
    let mut icons: Vec<String> = Vec::new();
    let mut rows: Vec<ObjectRow> = Vec::new();
    for (_, objects) in &cells {
        for object in objects {
            if freezer_cells.contains(&cell_key(&object.p, &world.grid)) {
                continue;
            }
            let icon = match icons.iter().position(|name| *name == object.name) {
                Some(index) => index,
                None => {
                    icons.push(object.name.clone());
                    icons.len() - 1
                }
            };
            rows.push((object.p[0], object.p[1], object.p[2], icon));
        }
    }
    MapObjects { icons, rows }
}

// ---- level table and ending stages ---------------------------------------------------------------

fn level_by_name(levels: &[ProgressLevel], name: &str, prefix: &str) -> Result<usize, PackageError> {
    levels.iter().position(|level| level.n == name).ok_or_else(|| PackageError::Other(format!("{prefix}: no level {name}")))
}

fn area_by_name(areas: &[NamedArea], name: &str, prefix: &str) -> Result<usize, PackageError> {
    areas.iter().position(|area| area.local_area_name == name).ok_or_else(|| PackageError::Other(format!("{prefix}: no area {name}")))
}

fn sign_by_pid(signs: &[Sign], pid: u32, prefix: &str) -> Result<usize, PackageError> {
    signs.iter().position(|sign| sign.pid == pid).ok_or_else(|| PackageError::Other(format!("{prefix}: no Sign {pid}")))
}

fn freezer_by_pid(freezers: &[Freezer], pid: u32, prefix: &str) -> Result<usize, PackageError> {
    freezers.iter().position(|f| f.pid == pid).ok_or_else(|| PackageError::Other(format!("{prefix}: no Freezer {pid}")))
}

fn pad_by_pid(pads: &[Teleporter], pid: u32, prefix: &str) -> Result<usize, PackageError> {
    pads.iter().position(|pad| pad.pid == pid).ok_or_else(|| PackageError::Other(format!("{prefix}: no pad {pid}")))
}

fn resolve_needs(sources: &[Vec<NeedSource>], levels: &[ProgressLevel], signs: &[Sign]) -> Result<Vec<Vec<RouteNeed>>, PackageError> {
    let mut out = Vec::new();
    for group in sources {
        let mut resolved = Vec::new();
        for need in group {
            resolved.push(match need {
                NeedSource::Level { level } => RouteNeed::Level { level: level_by_name(levels, level, "level_table")? },
                NeedSource::Sign { sign } => RouteNeed::Sign { sign: sign_by_pid(signs, *sign, "level_table")? },
            });
        }
        out.push(resolved);
    }
    Ok(out)
}

/// Sets `needs` and `drop` on the levels the hand-written table lists and returns the pad routes.
fn resolve_level_table(
    table: &LevelTable,
    levels: &mut [ProgressLevel],
    signs: &[Sign],
    areas: &[NamedArea],
    teleporters: &[Teleporter],
    towers: &[Tower],
    overworld: &LevelEntities,
) -> Result<Vec<PadRoute>, PackageError> {
    let prefix = "level_table";
    for (name, row) in &table.levels {
        let index = level_by_name(levels, name, prefix)?;
        if let Some(needs) = &row.needs {
            levels[index].needs = Some(resolve_needs(needs, levels, signs)?);
        }
        if let Some(drop) = row.drop {
            levels[index].drop = Some(drop);
        }
    }
    let missing: Vec<&str> = levels.iter().filter(|level| !table.levels.contains_key(&level.n)).map(|level| level.n.as_str()).collect();
    if !missing.is_empty() {
        return Err(PackageError::Other(format!("{prefix}: no entry for {}", missing.join(", "))));
    }
    let mut routes = Vec::new();
    for source in &table.pad_routes {
        let to = match teleporters.iter().position(|pad| pad.pid == source.to) {
            Some(pad) => RouteTarget::Pad { pad },
            None => RouteTarget::At {
                at: entity_position(overworld, source.to).ok_or_else(|| PackageError::Other(format!("{prefix}: no overworld entity {}", source.to)))?,
            },
        };
        let mut route = PadRoute { id: source.id.clone(), to, needs: resolve_needs(&source.needs, levels, signs)?, area: None, tower: None };
        if let Some(area) = &source.area {
            route.area = Some(area_by_name(areas, area, prefix)?);
        }
        if let Some(flag_name) = &source.tower {
            let bits = flag_bits(flag_name).ok_or_else(|| PackageError::Other(format!("{prefix}: no tower flag {flag_name}")))? + 16;
            route.tower = Some(towers.iter().position(|t| t.t == bits).ok_or_else(|| PackageError::Other(format!("{prefix}: no sky tower {flag_name}")))?);
        }
        routes.push(route);
    }
    Ok(routes)
}

enum NameSource {
    Area(&'static str),
    Tower(&'static [&'static str]),
    Route(&'static str),
}

enum DoneSource {
    Achievement(&'static str),
    Tower(&'static [&'static str]),
    Freezers(&'static [u32]),
    Solved(&'static str),
    Pads(&'static [u32]),
    All(&'static [DoneSource]),
}

struct StageSource {
    name: NameSource,
    done: DoneSource,
    seen: &'static [u32],
}

const HIGH_HEROES_FREEZER: u32 = 95568981;
const HIGH_MIRRORS_FREEZER: u32 = 95568982;
const HIGH_SKIPPING_FREEZER: u32 = 95568983;
const HIGH_BEAM_FREEZER: u32 = 95568984;
const HIGH_HUB_PADS: [u32; 4] = [106958293, 106958295, 106958297, 106958291];
const LOW_HUB_MAJOR_PAD: u32 = 63004652;

const EXIT_LOW_ALL: [DoneSource; 8] = [
    DoneSource::Freezers(&[115521060]),
    DoneSource::Freezers(&[115520681]),
    DoneSource::Freezers(&[115412927]),
    DoneSource::Freezers(&[115520798]),
    DoneSource::Freezers(&[115520818]),
    DoneSource::Freezers(&[115520928]),
    DoneSource::Solved("environment_art_objects"),
    DoneSource::All(&PIPELINE_ALL),
];
const PIPELINE_ALL: [DoneSource; 2] =
    [DoneSource::Freezers(&[115589257, 115589258, 115589259, 115589260, 115589263]), DoneSource::Solved("end3_pipeline_aesthetics")];

fn ending_sources() -> Vec<(&'static str, Vec<StageSource>)> {
    vec![
        (
            "ENDGAME2",
            vec![
                StageSource { name: NameSource::Area("area_s_upper_crossroads"), done: DoneSource::Achievement("ASCEND"), seen: &[] },
                StageSource { name: NameSource::Tower(&["HEROES", "UPSTAIRS"]), done: DoneSource::Tower(&["HEROES", "UPSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["MIRRORS", "UPSTAIRS"]), done: DoneSource::Tower(&["MIRRORS", "UPSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["SKIPPING", "UPSTAIRS"]), done: DoneSource::Tower(&["SKIPPING", "UPSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["PROMESST", "UPSTAIRS"]), done: DoneSource::Tower(&["PROMESST", "UPSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Route("heroes_way"), done: DoneSource::Freezers(&[HIGH_HEROES_FREEZER]), seen: &[] },
                StageSource { name: NameSource::Route("mirror_way"), done: DoneSource::Freezers(&[HIGH_MIRRORS_FREEZER]), seen: &[] },
                StageSource { name: NameSource::Route("skipping_way"), done: DoneSource::Freezers(&[HIGH_SKIPPING_FREEZER]), seen: &[] },
                StageSource { name: NameSource::Route("beam_way"), done: DoneSource::Freezers(&[HIGH_BEAM_FREEZER]), seen: &[] },
                StageSource { name: NameSource::Area("area_s_antipode_high"), done: DoneSource::Solved("all_together_now"), seen: &HIGH_HUB_PADS },
            ],
        ),
        (
            "ENDGAME3",
            vec![
                StageSource { name: NameSource::Area("area_u_crossroads_low"), done: DoneSource::Achievement("DESCEND"), seen: &[] },
                StageSource { name: NameSource::Tower(&["HEROES", "MIRRORS", "DOWNSTAIRS"]), done: DoneSource::Tower(&["HEROES", "MIRRORS", "DOWNSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["HEROES", "SKIPPING", "DOWNSTAIRS"]), done: DoneSource::Tower(&["HEROES", "SKIPPING", "DOWNSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["HEROES", "PROMESST", "DOWNSTAIRS"]), done: DoneSource::Tower(&["HEROES", "PROMESST", "DOWNSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["MIRRORS", "SKIPPING", "DOWNSTAIRS"]), done: DoneSource::Tower(&["MIRRORS", "SKIPPING", "DOWNSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["MIRRORS", "PROMESST", "DOWNSTAIRS"]), done: DoneSource::Tower(&["MIRRORS", "PROMESST", "DOWNSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Tower(&["SKIPPING", "PROMESST", "DOWNSTAIRS"]), done: DoneSource::Tower(&["SKIPPING", "PROMESST", "DOWNSTAIRS"]), seen: &[] },
                StageSource { name: NameSource::Area("area_u_antipode_low"), done: DoneSource::Pads(&[LOW_HUB_MAJOR_PAD]), seen: &[LOW_HUB_MAJOR_PAD] },
                StageSource { name: NameSource::Area("area_u_exit_low"), done: DoneSource::All(&EXIT_LOW_ALL), seen: &[] },
            ],
        ),
    ]
}

struct StageData<'a> {
    levels: &'a [ProgressLevel],
    towers: &'a [Tower],
    areas: &'a [NamedArea],
    freezers: &'a [Freezer],
    teleporters: &'a [Teleporter],
    routes: &'a [PadRoute],
    pkg: &'a Package,
}

impl StageData<'_> {
    fn tower_index(&self, flag_names: &[&str]) -> Result<usize, PackageError> {
        let mut flags = 0;
        for name in flag_names {
            flags += flag_bits(name).ok_or_else(|| PackageError::Other(format!("ending_stages: no tower flag {name}")))?;
        }
        self.towers.iter().position(|tower| tower.t == flags).ok_or_else(|| PackageError::Other(format!("ending_stages: no tower {}", flag_names.join("+"))))
    }

    fn route_index(&self, id: &str) -> Result<usize, PackageError> {
        let found = self.routes.iter().position(|route| route.id == id).ok_or_else(|| PackageError::Other(format!("ending_stages: no pad route {id}")))?;
        let route = &self.routes[found];
        if route.area.is_none() || route.tower.is_none() {
            return Err(PackageError::Other(format!("ending_stages: pad route {id} is no sky Way")));
        }
        Ok(found)
    }

    fn achievement_name(&self, name: &str) -> Result<String, PackageError> {
        let found = self.pkg.schema.enums.get("Achievement").map(|e| e.values.iter().any(|(n, _)| n == name)).unwrap_or(false);
        if !found {
            return Err(PackageError::Other(format!("ending_stages: no achievement {name}")));
        }
        Ok(name.to_string())
    }

    fn resolve_name(&self, source: &NameSource) -> Result<EndingStageName, PackageError> {
        Ok(match source {
            NameSource::Area(name) => EndingStageName::Area { area: area_by_name(self.areas, name, "ending_stages")? },
            NameSource::Tower(flags) => EndingStageName::Tower { tower: self.tower_index(flags)? },
            NameSource::Route(id) => EndingStageName::Route { route: self.route_index(id)? },
        })
    }

    fn resolve_done(&self, source: &DoneSource) -> Result<EndingStageDone, PackageError> {
        Ok(match source {
            DoneSource::Achievement(name) => EndingStageDone::Achievement { name: self.achievement_name(name)? },
            DoneSource::Tower(flags) => EndingStageDone::Tower { tower: self.tower_index(flags)? },
            DoneSource::Freezers(pids) => EndingStageDone::Freezers {
                freezers: pids.iter().map(|pid| freezer_by_pid(self.freezers, *pid, "ending_stages")).collect::<Result<_, _>>()?,
            },
            DoneSource::Solved(level) => EndingStageDone::Solved { level: level_by_name(self.levels, level, "ending_stages")? },
            DoneSource::Pads(pids) => EndingStageDone::Pads {
                pads: pids.iter().map(|pid| pad_by_pid(self.teleporters, *pid, "ending_stages")).collect::<Result<_, _>>()?,
            },
            DoneSource::All(parts) => EndingStageDone::All { all: parts.iter().map(|part| self.resolve_done(part)).collect::<Result<_, _>>()? },
        })
    }
}

fn build_ending_stages(data: &StageData) -> Result<Vec<EndingStages>, PackageError> {
    let mut out = Vec::new();
    for (ending, stages) in ending_sources() {
        let mut resolved = Vec::new();
        for stage in &stages {
            resolved.push(EndingStage {
                name: data.resolve_name(&stage.name)?,
                done: data.resolve_done(&stage.done)?,
                seen: stage.seen.iter().map(|pid| pad_by_pid(data.teleporters, *pid, "ending_stages")).collect::<Result<_, _>>()?,
            });
        }
        out.push(EndingStages { ending: data.achievement_name(ending)?, stages: resolved });
    }
    Ok(out)
}

/// Builds the progress data. `world_map` is consumed so the MAIN_MAP boxes can be added to it.
pub fn build_progress(
    pkg: &Package,
    level_data: &LevelsData,
    area_data: &LevelAreas,
    fog: &FogFile,
    mut world_map: ProgressMap,
    world: &WorldModel,
) -> Result<Progress, PackageError> {
    let overworld = &level_data.overworld;
    let (mut levels, index) = build_levels(overworld);
    let mut towers = build_towers(pkg, overworld)?;
    let fog_layers = &fog.layers;
    let layer_of = |z: f64| -> u32 {
        for layer in fog_layers {
            if layer.zmin.map(|min| min <= z).unwrap_or(true) && layer.zmax.map(|max| z <= max).unwrap_or(true) {
                return layer.index;
            }
        }
        0
    };
    let (mut freezers, sign_fields) = build_freezers(overworld, &index, &towers, &layer_of)?;
    let sign_rows = build_sign_rows(&sign_fields, &freezers, &towers, &layer_of)?;
    let sets = assign_sets(level_data, &mut levels);
    let endgame_way_ins = build_endgame_way_ins(&levels, &sets, &freezers, &sign_rows, &towers);
    let treasures = entities_of(overworld, "Treasure_Display").len();
    let voice_logs = entities_of(overworld, "Voice_Log")
        .iter()
        .map(|log| {
            let p = rounded_position(&log.fields);
            VoiceLog { pid: log.pid, p, name: get_str(&log.fields, "name", ""), l: layer_of(p[2]), d: flag(truthy(&log.fields, "played")) }
        })
        .collect();
    let credits = build_credits(level_data)?;
    let view_givers = package_entities(pkg, "View_Giver")?
        .into_iter()
        .map(|(pid, fields)| {
            let p = rounded_position(&fields);
            ViewGiver { pid, p, l: layer_of(p[2]) }
        })
        .collect();
    let named_areas = build_named_areas(area_data, &mut levels, &world_map);
    let fog_summary = build_fog_summary(fog);
    add_main_boxes(pkg, &mut world_map)?;

    let gold_rooms: Vec<GoldRoom> = world
        .gold_rooms
        .iter()
        .map(|room| GoldRoom { tower: towers.iter().position(|tower| tower.pid == room.tower_pid).map(|i| i as i64).unwrap_or(-1) as usize, pad: room.pad, endpoint: room.endpoint })
        .collect();
    let teleporters: Vec<Teleporter> = world.teleporters.iter().map(|pad| pad.pad.clone()).collect();
    add_tower_pads(overworld, &mut towers, &teleporters);
    let objects = add_freezer_contents_and_objects(&mut freezers, world, pkg);
    let pad_routes = resolve_level_table(LevelTable::embedded(), &mut levels, &sign_rows, &named_areas, &teleporters, &towers, overworld)?;
    let ending_stages = build_ending_stages(&StageData {
        levels: &levels,
        towers: &towers,
        areas: &named_areas,
        freezers: &freezers,
        teleporters: &teleporters,
        routes: &pad_routes,
        pkg,
    })?;
    let _ = WalkRoles::embedded();
    Ok(Progress {
        levels,
        towers,
        freezers,
        signs: sign_rows,
        endgame_way_ins,
        treasures,
        voice_logs,
        credits,
        view_givers,
        pad_routes,
        areas: named_areas.into_iter().map(|named| named.area).collect(),
        fog: fog_summary,
        map: world_map,
        world: ProgressWorld { grid: world.grid.clone(), area_pins: world.area_pins.clone(), movables: world.movables.clone() },
        teleporters,
        treasure_displays: world.treasure_displays.clone(),
        gold_rooms,
        objects,
        ending_stages,
    })
}
