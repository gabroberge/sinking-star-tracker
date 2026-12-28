//! Roles relative to a goal, from the requirement graph of the plans.

use serde::Serialize;

use super::game::Game;
use super::plans::Plans;
use super::requirements::{Graph, RequirementKind};

/// Per OR and k of n requirement not met: its routes and the parts every route needs.
#[derive(Debug, Clone)]
pub struct RouteGraph {
    pub routes: Vec<Option<Vec<usize>>>,
    pub shared: Vec<Option<Vec<usize>>>,
}

/// The roles relative to a goal: see `goal_roles`.
#[derive(Debug, Clone, Serialize)]
pub struct GoalRoles {
    pub need: Vec<u8>,
    pub from: Vec<i32>,
    #[serde(rename = "weakAt")]
    pub weak_at: Vec<i32>,
    pub l: Vec<u8>,
    pub g: Vec<u8>,
}

/// A goal's role for a level or Freezer: on every route to it, on some routes, else optional.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Req,
    One,
    Optional,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Role::Req => "req",
            Role::One => "one",
            Role::Optional => "optional",
        }
    }
}

// The requirements a requirement's plan runs through when it asks for one of its parts: itself when it is a step,
// else the steps that have it as a part.
fn askers(graph: &Graph, parents: &[Vec<usize>], id: usize, out: &mut Vec<usize>) {
    if graph.node[id].is_some() {
        out.push(id);
        return;
    }
    for &parent in &parents[id] {
        if graph.node[parent].is_some() {
            out.push(parent);
        } else {
            askers(graph, parents, parent, out);
        }
    }
}

/// The routes of a requirement: its parts, but for those whose plan runs back through it. A part with no plan is
/// still a route.
pub fn goal_routes(plans: &Plans, id: usize) -> Vec<usize> {
    let graph = &plans.graph;
    let mut through = Vec::new();
    askers(graph, &plans.parents, id, &mut through);
    graph.parts[id]
        .iter()
        .copied()
        .filter(|&part| {
            if plans.settled[part] < 0 {
                return true;
            }
            let steps = plans.steps[part].as_ref().unwrap();
            !through.iter().any(|asker| steps.contains(asker))
        })
        .collect()
}

fn shared_parts(graph: &Graph, routes: &[usize]) -> Vec<usize> {
    if routes.iter().any(|&route| graph.kind[route] != RequirementKind::And) {
        return Vec::new();
    }
    let mut shared: Vec<usize> = graph.parts[routes[0]].clone();
    for &route in &routes[1..] {
        if shared.is_empty() {
            break;
        }
        let parts = &graph.parts[route];
        shared.retain(|part| parts.contains(part));
    }
    shared
}

/// Per OR and k of n requirement not met: its routes and the parts every route needs.
pub fn route_graph(plans: &Plans) -> RouteGraph {
    let graph = &plans.graph;
    let count = graph.keys.len();
    let mut routes = vec![None; count];
    let mut shared = vec![None; count];
    for id in 0..count {
        if graph.kind[id] == RequirementKind::And || graph.met[id] {
            continue;
        }
        if graph.parts[id].iter().any(|&part| graph.met[part]) {
            continue;
        }
        let id_routes = goal_routes(plans, id);
        shared[id] = Some(if id_routes.len() > 1 { shared_parts(graph, &id_routes) } else { Vec::new() });
        routes[id] = Some(id_routes);
    }
    RouteGraph { routes, shared }
}

/// Roles relative to a goal: the requirement graph walked back from the goal's targets. need per requirement: 2
/// Required (on every route to a target), 1 Required as one of several (on some routes), 0 not needed.
pub fn goal_roles(game: &Game, plans: &Plans, route_map: &RouteGraph, targets: &[usize]) -> GoalRoles {
    let graph = &plans.graph;
    let count = graph.keys.len();
    let mut need = vec![0u8; count];
    let mut from = vec![-1i32; count];
    let mut weak_at = vec![-1i32; count];
    let mut queue: Vec<usize> = Vec::new();

    let mark = |id: usize, strong: bool, by: i32, junction: i32, need: &mut Vec<u8>, from: &mut Vec<i32>, weak_at: &mut Vec<i32>, queue: &mut Vec<usize>| {
        if graph.met[id] {
            return;
        }
        let value = if strong { 2 } else { 1 };
        if need[id] >= value {
            return;
        }
        need[id] = value;
        from[id] = by;
        weak_at[id] = if strong { -1 } else { junction };
        queue.push(id);
    };

    for &id in targets {
        mark(id, true, -1, -1, &mut need, &mut from, &mut weak_at, &mut queue);
    }

    let mut head = 0;
    while head < queue.len() {
        let id = queue[head];
        head += 1;
        let strong = need[id] == 2;
        let inherited = weak_at[id];
        if graph.kind[id] == RequirementKind::And {
            for &part in &graph.parts[id] {
                mark(part, strong, id as i32, inherited, &mut need, &mut from, &mut weak_at, &mut queue);
            }
            continue;
        }
        let Some(routes) = &route_map.routes[id] else { continue };
        let needs_all = match graph.kind[id] {
            RequirementKind::Or => routes.len() == 1,
            _ => routes.len() <= graph.k[id],
        };
        if needs_all {
            for &part in routes {
                mark(part, strong, id as i32, inherited, &mut need, &mut from, &mut weak_at, &mut queue);
            }
            continue;
        }
        for &part in route_map.shared[id].as_ref().unwrap() {
            mark(part, strong, id as i32, inherited, &mut need, &mut from, &mut weak_at, &mut queue);
        }
        for &part in routes {
            mark(part, false, id as i32, id as i32, &mut need, &mut from, &mut weak_at, &mut queue);
        }
    }

    let level_base = graph.id("l0").unwrap_or(0);
    let gate_base = graph.id("g0").unwrap_or(0);
    let l = need[level_base..level_base + game.prog.levels.len()].to_vec();
    let g = need[gate_base..gate_base + game.prog.freezers.len()].to_vec();
    GoalRoles { need, from, weak_at, l, g }
}

/// A goal's role for a level (`'l'`) or Freezer (`'g'`); None before the goal has roles.
pub fn role_for(roles: Option<&GoalRoles>, kind: char, id: usize) -> Option<Role> {
    let need = match kind {
        'l' => &roles?.l,
        _ => &roles?.g,
    };
    Some(match need[id] {
        2 => Role::Req,
        1 => Role::One,
        _ => Role::Optional,
    })
}
