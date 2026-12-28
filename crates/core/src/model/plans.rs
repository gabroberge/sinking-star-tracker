//! Unlock plans: what is still to do before a level, Freezer, tower or sign opens up.

use std::collections::HashSet;

use indexmap::IndexMap;

use super::game::Game;
use super::progress::BaseProgress;
use super::requirements::{requirement_graph, Graph, PlanStep, RequirementKind, StepKind};
use super::unlocking::LevelState;

/// The cheapest plan of every requirement of a campaign's graph; `steps` and `chosen` are None for one with no plan.
#[derive(Debug, Clone)]
pub struct Plans {
    pub graph: Graph,
    /// Per requirement, the parts its plan took.
    pub chosen: Vec<Option<Vec<usize>>>,
    /// Per requirement, the requirements with a step in its plan, in insertion order.
    pub steps: Vec<Option<Vec<usize>>>,
    /// Per requirement, the order it was settled in, -1 when it has no plan.
    pub settled: Vec<i32>,
    /// Per requirement, the requirements that list it as a part.
    pub parents: Vec<Vec<usize>>,
}

// a min-heap on weight; ties in weight are settled in heap order, and the expected dumps depend on that order, so
// the heap below is a plain binary heap rather than std's BinaryHeap.
struct Heap {
    items: Vec<(u64, usize)>,
}

impl Heap {
    fn new() -> Heap {
        Heap { items: Vec::new() }
    }

    fn len(&self) -> usize {
        self.items.len()
    }

    fn push(&mut self, weight: u64, id: usize) {
        self.items.push((weight, id));
        let mut position = self.items.len() - 1;
        while position > 0 {
            let parent = (position - 1) >> 1;
            if self.items[parent].0 <= weight {
                break;
            }
            self.items.swap(parent, position);
            position = parent;
        }
    }

    fn pop(&mut self) -> (u64, usize) {
        let top = self.items[0];
        let last = self.items.pop().unwrap();
        if !self.items.is_empty() {
            self.items[0] = last;
            let mut position = 0;
            loop {
                let left = 2 * position + 1;
                let right = left + 1;
                let mut smallest = position;
                if left < self.items.len() && self.items[left].0 < self.items[smallest].0 {
                    smallest = left;
                }
                if right < self.items.len() && self.items[right].0 < self.items[smallest].0 {
                    smallest = right;
                }
                if smallest == position {
                    break;
                }
                self.items.swap(smallest, position);
                position = smallest;
            }
        }
        top
    }
}

/// Every requirement's cheapest plan, worked out once for all of them (a Knuth-style shortest path over the AND/OR
/// graph): a plan's weight is its number of steps, then the levels in it the walk cannot reach yet.
pub fn plan_all(game: &Game, progress: &BaseProgress) -> Plans {
    let graph = requirement_graph(game, progress);
    let node_count = graph.keys.len();
    let blocked = |id: usize| -> bool {
        matches!(&graph.node[id], Some(PlanStep { kind: StepKind::Level(level), .. }) if progress.state[*level] == LevelState::Blocked)
    };

    let mut parents: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    let mut waiting = vec![0i64; node_count];
    let mut chosen: Vec<Option<Vec<usize>>> = vec![None; node_count];
    let mut steps: Vec<Option<Vec<usize>>> = vec![None; node_count];
    let mut settled = vec![-1i32; node_count];
    let mut order = 0i32;
    let mut heap = Heap::new();

    let offer = |id: usize, parts: Vec<usize>, chosen: &mut Vec<Option<Vec<usize>>>, steps: &mut Vec<Option<Vec<usize>>>, heap: &mut Heap| {
        let mut plan_steps: Vec<usize> = Vec::new();
        let mut seen: HashSet<usize> = HashSet::new();
        let mut blocked_count = 0u64;
        for &part in &parts {
            for &step in steps[part].as_ref().unwrap() {
                if !seen.insert(step) {
                    continue;
                }
                plan_steps.push(step);
                if blocked(step) {
                    blocked_count += 1;
                }
            }
        }
        if graph.node[id].is_some() && !seen.contains(&id) {
            plan_steps.push(id);
            if blocked(id) {
                blocked_count += 1;
            }
        }
        let weight = plan_steps.len() as u64 * 10_000 + blocked_count;
        chosen[id] = Some(parts);
        steps[id] = Some(plan_steps);
        heap.push(weight, id);
    };

    for id in 0..node_count {
        if graph.met[id] {
            settled[id] = order;
            order += 1;
            steps[id] = Some(Vec::new());
            chosen[id] = Some(Vec::new());
            continue;
        }
        let parts = &graph.parts[id];
        for &part in parts {
            parents[part].push(id);
        }
        waiting[id] = match graph.kind[id] {
            RequirementKind::Or => 1,
            RequirementKind::K => graph.k[id].min(parts.len()) as i64,
            RequirementKind::And => parts.len() as i64,
        };
    }

    let mut taken: Vec<Vec<usize>> = vec![Vec::new(); node_count];

    // the requirements whose parts are settled already, parts settled in id order
    macro_rules! part_settled {
        ($part:expr) => {{
            let part = $part;
            for &id in &parents[part] {
                if settled[id] >= 0 || waiting[id] <= 0 {
                    continue;
                }
                taken[id].push(part);
                waiting[id] -= 1;
                if waiting[id] == 0 {
                    let parts = taken[id].clone();
                    offer(id, parts, &mut chosen, &mut steps, &mut heap);
                }
            }
        }};
    }

    for id in 0..node_count {
        if settled[id] < 0 && waiting[id] == 0 {
            offer(id, Vec::new(), &mut chosen, &mut steps, &mut heap);
        }
    }
    for id in 0..node_count {
        if graph.met[id] {
            part_settled!(id);
        }
    }

    macro_rules! settle {
        () => {{
            while heap.len() > 0 {
                let (_, id) = heap.pop();
                if settled[id] >= 0 {
                    continue;
                }
                settled[id] = order;
                order += 1;
                part_settled!(id);
            }
        }};
    }

    settle!();

    loop {
        let late: Vec<usize> = (0..node_count).filter(|&id| settled[id] < 0 && graph.fallback[id] && chosen[id].is_none()).collect();
        if late.is_empty() {
            break;
        }
        for id in late {
            offer(id, Vec::new(), &mut chosen, &mut steps, &mut heap);
        }
        settle!();
    }

    Plans { graph, chosen, steps, settled, parents }
}

/// What a level, Freezer, sign or tower still needs: its steps by key and the edges (a, b) where a comes before b.
#[derive(Debug, Clone)]
pub struct UnlockPlan {
    pub nodes: IndexMap<String, PlanStep>,
    pub edges: Vec<(String, String)>,
    pub root_key: String,
    pub steps: usize,
}

/// The kinds of thing a plan is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanRoot {
    Level,
    Gate,
    Sign,
    Tower,
}

impl PlanRoot {
    pub fn prefix(self) -> &'static str {
        match self {
            PlanRoot::Level => "l",
            PlanRoot::Gate => "g",
            PlanRoot::Sign => "s",
            PlanRoot::Tower => "t",
        }
    }
}

/// The plan of a level, Freezer, sign or tower as nodes and edges: an edge (a, b) means a comes before b. None when
/// it has none.
pub fn unlock_plan(plans: &Plans, root: PlanRoot, index: usize) -> Option<UnlockPlan> {
    let graph = &plans.graph;
    let root_key = format!("{}{}", root.prefix(), index);
    let id = graph.id(&root_key)?;
    if plans.settled[id] < 0 {
        return None;
    }
    if graph.met[id] {
        return Some(UnlockPlan { nodes: IndexMap::new(), edges: Vec::new(), root_key, steps: 0 });
    }
    let mut ids: Vec<usize> = plans.steps[id].clone().unwrap();
    ids.sort_by_key(|&step| plans.settled[step]);
    let nodes: IndexMap<String, PlanStep> = ids.iter().map(|&step| (graph.keys[step].clone(), graph.node[step].clone().unwrap())).collect();

    fn heads(plans: &Plans, part: usize, out: &mut Vec<usize>) {
        if plans.graph.met[part] {
            return;
        }
        if plans.graph.node[part].is_some() {
            out.push(part);
            return;
        }
        for &taken in plans.chosen[part].as_ref().unwrap() {
            heads(plans, taken, out);
        }
    }

    let mut edges = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for &step in &ids {
        for &part in plans.chosen[step].as_ref().unwrap() {
            let mut out = Vec::new();
            heads(plans, part, &mut out);
            for head in out {
                if seen.insert((head, step)) {
                    edges.push((graph.keys[head].clone(), graph.keys[step].clone()));
                }
            }
        }
    }
    let step_count = if nodes.contains_key(&root_key) { nodes.len() - 1 } else { nodes.len() };
    Some(UnlockPlan { nodes, edges, root_key, steps: step_count })
}
