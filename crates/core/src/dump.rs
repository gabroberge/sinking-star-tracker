//! The regression dump: everything the progress view reads for one campaign, as canonical JSON, so that the model
//! can be checked against expected dumps.
//! Maps are `{map: [[key, value]]}`, sets `{set: [...]}`, functions "fn"; a missing value is null.

use std::collections::HashSet;
use std::sync::Arc;

use serde::Serialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::data::FOG_LAYER_KEYS;
use crate::model::achievements::achievement_names;
use crate::model::goal_roles::role_for;
use crate::model::goals::{GoalKind, LadderGoal};
use crate::model::goals_view::GoalView;
use crate::model::plans::Plans;
use crate::model::progress::CampaignProgress;
use crate::model::progress_model::{CampaignSaves, LevelReach, ProgressModel};
use crate::model::requirements::{PlanStep, StepKind};
use crate::model::Game;

fn plain<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("serializable")
}

fn set<I: IntoIterator<Item = Value>>(items: I) -> Value {
    json!({ "set": items.into_iter().collect::<Vec<_>>() })
}

fn map<I: IntoIterator<Item = (Value, Value)>>(items: I) -> Value {
    json!({ "map": items.into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>() })
}

fn opt<T: Serialize>(value: &Option<T>) -> Value {
    match value {
        Some(v) => plain(v),
        None => Value::Null,
    }
}

/// A save file the dump read: its name, size and hash.
pub fn save_entry(name: &str, bytes: &[u8]) -> Value {
    let hash = Sha256::digest(bytes);
    json!({ "name": name, "size": bytes.len(), "sha256": format!("{hash:x}") })
}

fn step_value(step: &PlanStep) -> Value {
    let mut out = Map::new();
    out.insert("t".into(), json!(step.t()));
    match &step.kind {
        StepKind::Level(i) | StepKind::Gate(i) | StepKind::Tower(i) | StepKind::Room(i) => {
            out.insert("id".into(), json!(i));
        }
        StepKind::Access(s) | StepKind::Marker(s) => {
            out.insert("id".into(), json!(s));
        }
        StepKind::Sign { sign, pid, rule } => {
            out.insert("id".into(), opt(sign));
            let mut g = Map::new();
            g.insert("pid".into(), json!(pid));
            if let Some(rank) = rule.rank {
                g.insert("rank".into(), json!(rank));
            }
            if let Some(tower) = rule.tower {
                g.insert("tower".into(), json!(tower));
            }
            if let Some(gold) = rule.gold {
                g.insert("gold".into(), json!(gold));
            }
            out.insert("g".into(), Value::Object(g));
        }
        StepKind::Way { area, tower } => {
            out.insert("id".into(), json!(area));
            out.insert("tower".into(), json!(tower));
        }
    }
    if step.front {
        out.insert("front".into(), json!(true));
    }
    if let Some(alt) = step.alt {
        out.insert("alt".into(), json!(alt));
    }
    Value::Object(out)
}

fn plans_value(plans: &Plans) -> Value {
    let graph = &plans.graph;
    json!({
        "G": {
            "keys": graph.keys,
            "index": map(graph.keys.iter().enumerate().map(|(id, key)| (json!(key), json!(id)))),
            "node": graph.node.iter().map(|node| node.as_ref().map(step_value).unwrap_or(Value::Null)).collect::<Vec<_>>(),
            "kind": plain(&graph.kind),
            "k": graph.k,
            "parts": graph.parts,
            "met": graph.met,
            "fallback": graph.fallback,
        },
        "chosen": plans.chosen,
        "steps": plans.steps.iter().map(|steps| steps.as_ref().map(|s| set(s.iter().map(|v| json!(v)))).unwrap_or(Value::Null)).collect::<Vec<_>>(),
        "settled": plans.settled,
        "parents": plans.parents,
    })
}

fn ladder_goal_value(goal: &LadderGoal) -> Value {
    let mut out = Map::new();
    out.insert("key".into(), json!(goal.key));
    out.insert("kind".into(), json!(goal.kind.key()));
    out.insert("done".into(), json!(goal.done));
    out.insert("targets".into(), json!(goal.targets));
    out.insert("active".into(), json!(goal.active));
    if let Some(ending) = goal.ending {
        out.insert("ending".into(), json!(ending));
    }
    if let Some(name) = &goal.name {
        out.insert("name".into(), json!(name));
    }
    if let Some(tower) = goal.tower {
        out.insert("tower".into(), json!(tower));
    }
    if let Some(room) = goal.room {
        out.insert("room".into(), json!(room));
    }
    if let Some(area) = goal.area {
        out.insert("area".into(), json!(area));
    }
    if let Some(level) = goal.level {
        out.insert("level".into(), json!(level));
    }
    if let Some(route) = goal.route {
        out.insert("route".into(), json!(route));
    }
    if goal.kind == GoalKind::Stage {
        out.insert("seen".into(), json!(goal.seen));
        out.insert("parts".into(), goal.parts.map(|(a, b)| json!([a, b])).unwrap_or(Value::Null));
    }
    if let Some(children) = &goal.children {
        out.insert("children".into(), Value::Array(children.iter().map(ladder_goal_value).collect()));
    }
    if let Some(roles) = &goal.roles {
        out.insert("roles".into(), plain(roles));
    }
    Value::Object(out)
}

fn goal_view_value(goal: &GoalView) -> Value {
    let mut out = Map::new();
    out.insert("key".into(), json!(goal.key));
    out.insert("kind".into(), json!(goal.kind.key()));
    out.insert("label".into(), json!(goal.label));
    out.insert("done".into(), json!(goal.done));
    out.insert("active".into(), json!(goal.active));
    out.insert("progress".into(), goal.progress.map(|(a, b)| json!([a, b])).unwrap_or(Value::Null));
    out.insert("left".into(), opt(&goal.left));
    out.insert("unit".into(), json!(goal.unit));
    out.insert("fogged".into(), json!(goal.fogged));
    out.insert("targets".into(), json!(goal.targets));
    out.insert("roles".into(), opt(&goal.roles));
    out.insert("tower".into(), opt(&goal.tower));
    out.insert("name".into(), opt(&goal.name));
    out.insert("ending".into(), opt(&goal.ending));
    if let Some(level) = goal.level {
        out.insert("level".into(), json!(level));
    }
    if let Some(children) = &goal.children {
        out.insert("children".into(), Value::Array(children.iter().map(goal_view_value).collect()));
    }
    if goal.kind == GoalKind::Antipode {
        out.insert("next".into(), opt(&goal.next));
    }
    if let Some(on_plan) = goal.on_plan {
        out.insert("onPlan".into(), json!(on_plan));
    }
    Value::Object(out)
}

/// `computeProgress`'s P with the fog's `hidden`, `nameHidden` and `towerHidden`.
fn progress_value(game: &Game, m: &ProgressModel) -> Value {
    let p: &CampaignProgress = &m.progress;
    let mut out = Map::new();
    out.insert("state".into(), plain(&p.state));
    out.insert("unlocks".into(), Value::Array(game.unlocks.iter().map(|levels| json!({ "levels": levels })).collect()));
    out.insert("towers".into(), plain(&p.towers));
    out.insert("gateOpen".into(), json!(p.gate_open));
    out.insert("tst".into(), plain(&p.tst));
    out.insert("goldFound".into(), json!(p.gold_found));
    out.insert("signOk".into(), json!("fn"));
    out.insert("signRead".into(), json!("fn"));
    out.insert("signFaced".into(), json!(p.sign_faced));
    out.insert("signAccess".into(), json!(p.sign_access));
    out.insert("signWayIn".into(), json!(p.sign_way_in));
    out.insert("reachKnown".into(), json!(p.reach_known));
    out.insert("doorReached".into(), json!(p.door_reached));
    out.insert("layersReached".into(), set(p.layers_reached.iter().map(|l| json!(l))));
    out.insert("behind".into(), json!(p.behind));
    out.insert("leads".into(), json!(p.leads));
    out.insert("wayIn".into(), json!(p.way_in));
    let mut way_in_all: Vec<(&usize, &Vec<usize>)> = p.way_in_all.iter().collect();
    way_in_all.sort_by_key(|(level, _)| **level);
    out.insert("wayInAll".into(), map(way_in_all.into_iter().map(|(k, v)| (json!(k), json!(v)))));
    out.insert("access".into(), json!(p.access));
    out.insert("ice".into(), json!(p.ice));
    out.insert("solved".into(), json!(p.solved));
    out.insert("plans".into(), plans_value(&p.plans));
    out.insert(
        "needed".into(),
        Value::Array(
            p.needed
                .iter()
                .map(|step| match step {
                    None => Value::Null,
                    Some(step) => {
                        let mut s = Map::new();
                        s.insert("towers".into(), json!(step.towers.iter().map(|(t, l)| json!([t, l])).collect::<Vec<_>>()));
                        s.insert("down".into(), set(step.down.iter().map(|k| json!(k))));
                        if let Some(ending) = step.ending {
                            s.insert("ending".into(), json!(ending));
                        }
                        Value::Object(s)
                    }
                })
                .collect(),
        ),
    );
    out.insert("goals".into(), Value::Array(p.goals.iter().map(ladder_goal_value).collect()));
    out.insert("hidden".into(), json!(m.hidden));
    out.insert("nameHidden".into(), json!(m.name_hidden));
    out.insert("towerHidden".into(), json!(m.tower_hidden));
    Value::Object(out)
}

fn marks_value(marks: &[(Option<String>, bool)]) -> Value {
    Value::Array(marks.iter().map(|(layer, found)| json!([layer, found])).collect())
}

fn model_value(game: &Game, m: &ProgressModel) -> Value {
    let t = &m.totals;
    let stats = &t.stats;
    let pair = |(a, b): (usize, usize)| json!([a, b]);
    let mut by = Map::new();
    for kind in crate::model::totals::TOTAL_KINDS {
        by.insert(kind.into(), json!(stats.by[kind]));
    }
    json!({
        "hiddenLevelCount": m.hidden_level_count(),
        "shownLevelCount": m.shown_level_count(),
        "hide": m.hide,
        "noFog": m.no_fog,
        "levelArea": m.level_area,
        "levelReach": m.level_reach.iter().map(|r| match r { LevelReach::Entered => json!("entered"), LevelReach::Reachable => json!("reachable"), LevelReach::None => Value::Null }).collect::<Vec<_>>(),
        "gates": t.gates,
        "signs": m.signs,
        "signSet": set(m.signs.iter().map(|s| json!(s))),
        "logs": t.logs,
        "maps": t.maps,
        "pins": t.pins.iter().map(|(pid, x, y, z)| json!([pid, x, y, z])).collect::<Vec<_>>(),
        "heroArea": m.hero_area,
        "endings": m.endings.iter().map(|e| json!({ "name": e.name, "earned": e.earned, "shown": e.shown })).collect::<Vec<_>>(),
        "goals": m.goals.goals.iter().map(goal_view_value).collect::<Vec<_>>(),
        "onOverworld": m.on_overworld,
        "pads": t.pads,
        "minorPads": t.minor_pads,
        "rooms": plain(&t.rooms),
        "treasures": { "plinths": plain(&t.treasures.plinths), "total": t.treasures.total, "got": t.treasures.got },
        "stats": {
            "treasures": pair(stats.treasures), "pods": pair(stats.pods), "doorways": pair(stats.doorways), "signs": pair(stats.signs),
            "signsReady": stats.signs_ready, "tps": pair(stats.tps), "towerPads": pair(stats.tower_pads), "minorPads": pair(stats.minor_pads),
            "maps": pair(stats.maps), "pins": pair(stats.pins), "by": Value::Object(by), "logs": pair(stats.logs),
        },
        "marks": {
            "treasures": marks_value(&t.marks.treasures), "pods": marks_value(&t.marks.pods), "doorways": marks_value(&t.marks.doorways),
            "signs": marks_value(&t.marks.signs), "tps": marks_value(&t.marks.tps), "towerPads": marks_value(&t.marks.tower_pads),
            "minorPads": marks_value(&t.marks.minor_pads), "logs": marks_value(&t.marks.logs), "maps": marks_value(&t.marks.maps), "pins": marks_value(&t.marks.pins),
        },
        "credits": {
            "logs": m.credits.logs.iter().map(|l| json!({ "label": l.label, "heard": l.heard })).collect::<Vec<_>>(),
            "chains": m.credits.chains.iter().map(|c| json!({ "steps": c.steps.iter().map(|s| json!({ "label": s.label, "status": s.status.key() })).collect::<Vec<_>>(), "done": c.done })).collect::<Vec<_>>(),
            "done": m.credits.done, "total": m.credits.total,
        },
        "readySignLayers": t.ready_sign_layers,
        "known": m.known,
        "hero": m.hero.map(|h| json!({ "x": h[0], "y": h[1], "z": h[2] })),
        "inLevel": m.in_level,
        "demo": m.demo(),
        "_levelLayers": game.level_layers.len(),
    })
}

fn model_dump(game: &Game, m: &ProgressModel, spoilers_hidden: bool) -> Value {
    let goals = m.goals.flat();
    let ids: Vec<usize> = (0..game.prog.levels.len()).filter(|&i| m.progress.state[i] != crate::model::unlocking::LevelState::Solved && !m.hidden[i]).collect();
    let mut orders = vec![json!({ "key": Value::Null, "order": m.order_levels(&ids, None) })];
    for goal in &goals {
        orders.push(json!({ "key": goal.key, "order": m.order_levels(&ids, Some(goal)) }));
    }
    let status = m.status();
    json!({
        "spoilersHidden": spoilers_hidden,
        "sameAsData": { "L": true, "T": true },
        "P": progress_value(game, m),
        "model": model_value(game, m),
        "goalFor": m.goal_for("").map(|g| g.key.clone()),
        "goalLevels": goals.iter().map(|goal| json!({ "key": goal.key, "levels": m.goal_levels(goal).iter().map(|l| json!({ "i": l.i, "group": l.group.key(), "role": l.role.map(|r| r.key()), "leadsTo": l.leads_to, "onPlan": l.on_plan })).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "goalLevelsFogged": goals.iter().map(|goal| json!({ "key": goal.key, "fogged": m.goal_levels_fogged(goal) })).collect::<Vec<_>>(),
        "goalSolved": goals.iter().map(|goal| json!({ "key": goal.key, "levels": m.goal_solved(goal) })).collect::<Vec<_>>(),
        "roles": goals.iter().map(|goal| json!({
            "key": goal.key,
            "l": (0..game.prog.levels.len()).map(|i| role_for(goal.roles.as_ref(), 'l', i).map(|r| r.key())).collect::<Vec<_>>(),
            "g": (0..game.prog.freezers.len()).map(|i| role_for(goal.roles.as_ref(), 'g', i).map(|r| r.key())).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "orderNextSteps": orders,
        "stepShown": {
            "nodes": m.progress.plans.graph.node.iter().map(|node| node.as_ref().map(|n| json!(m.step_shown(n))).unwrap_or(Value::Null)).collect::<Vec<_>>(),
            "layers": game.prog.map.layers.iter().map(|layer| json!([layer.key, m.layer_shown(&layer.key)])).collect::<Vec<_>>(),
        },
        "fog": {
            "knownLayers": m.fog.known_layers(),
            "levelHidden": game.prog.levels.iter().map(|level| m.fog.level_hidden(&level.n, Some(&level.p))).collect::<Vec<_>>(),
            "rects": FOG_LAYER_KEYS.iter().map(|key| json!([key, m.fog.rects(key)])).collect::<Vec<_>>(),
            "open": FOG_LAYER_KEYS.iter().map(|key| json!([key, m.fog.open(key)])).collect::<Vec<_>>(),
            "mapLayers": game.prog.map.layers.iter().map(|layer| layer.key.clone()).collect::<Vec<_>>(),
        },
        "tests": {
            "areaShown": (0..game.prog.areas.len()).map(|a| m.area_shown(a)).collect::<Vec<_>>(),
            "padDisc": m.totals.pad_disc,
            "heard": m.totals.heard,
            "taken": m.totals.taken,
            "achievementHidden": achievement_names().iter().map(|name| json!([name, m.achievement_hidden(name)])).collect::<Vec<_>>(),
            "gateArea": (0..game.prog.freezers.len()).map(|f| m.gate_area(f)).collect::<Vec<_>>(),
            "heroDist": (0..game.prog.levels.len()).map(|l| m.hero_dist(l)).collect::<Vec<_>>(),
        },
        "status": { "version": status.version, "rank": status.rank, "treasureFlags": status.treasure_flags },
    })
}

/// The dump of one campaign: the plans and the goals ladder, then the model with spoilers hidden and shown.
pub fn dump_campaign(game: &Arc<Game>, camp: &str, saves: Vec<Value>, campaign: &CampaignSaves) -> Value {
    let progress = Arc::new(crate::model::compute_progress(game, &campaign.status, campaign.history.as_deref(), campaign.latest.clone()));
    let revealed = HashSet::new();
    let hidden = ProgressModel::new(game.clone(), campaign.clone(), progress.clone(), true, &revealed);
    let shown = ProgressModel::new(game.clone(), campaign.clone(), progress.clone(), false, &revealed);
    json!({
        "camp": camp,
        "saves": saves,
        "plans": { "planAll": plans_value(&progress.plans), "goalLadder": Value::Array(progress.goals.iter().map(ladder_goal_value).collect()) },
        "spoilersHidden": model_dump(game, &hidden, true),
        "spoilersShown": model_dump(game, &shown, false),
    })
}

/// One difference between an expected dump and ours.
#[derive(Debug, Clone)]
pub struct Difference {
    pub path: String,
    pub expected: String,
    pub ours: String,
}

fn is_undefined(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(map) => map.len() == 1 && map.get("undefined") == Some(&Value::Bool(true)),
        _ => false,
    }
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    if text.len() > 160 {
        format!("{}…", &text[..160])
    } else {
        text
    }
}

/// Compares our dump with the expected one: a key of the expected dump that ours lacks is skipped (a part not modelled);
/// `{undefined: true}` and null are equal; numbers compare with a tolerance; everything else exactly. Keys starting
/// with `_` are ours alone and skipped.
pub fn diff_values(expected: &Value, ours: &Value, path: &str, out: &mut Vec<Difference>, skipped: &mut usize) {
    if is_undefined(expected) && is_undefined(ours) {
        return;
    }
    match (expected, ours) {
        (Value::Object(r), Value::Object(o)) if !(r.len() == 1 && (r.contains_key("undefined") || r.contains_key("bigint"))) => {
            for (key, ours_value) in o {
                if key.starts_with('_') {
                    continue;
                }
                match r.get(key) {
                    Some(ref_value) => diff_values(ref_value, ours_value, &format!("{path}.{key}"), out, skipped),
                    None => out.push(Difference { path: format!("{path}.{key}"), expected: "<missing>".into(), ours: short(ours_value) }),
                }
            }
            for key in r.keys() {
                if !o.contains_key(key) && !is_undefined(&r[key]) {
                    *skipped += 1;
                }
            }
        }
        (Value::Array(r), Value::Array(o)) => {
            if r.len() != o.len() {
                out.push(Difference { path: format!("{path}.length"), expected: r.len().to_string(), ours: o.len().to_string() });
            }
            for (i, (rv, ov)) in r.iter().zip(o.iter()).enumerate() {
                diff_values(rv, ov, &format!("{path}[{i}]"), out, skipped);
            }
        }
        (Value::Number(r), Value::Number(o)) => {
            let (r, o) = (r.as_f64().unwrap_or(f64::NAN), o.as_f64().unwrap_or(f64::NAN));
            if (r - o).abs() > 1e-6 * r.abs().max(1.0) {
                out.push(Difference { path: path.to_string(), expected: r.to_string(), ours: o.to_string() });
            }
        }
        _ => {
            if expected != ours {
                out.push(Difference { path: path.to_string(), expected: short(expected), ours: short(ours) });
            }
        }
    }
}
