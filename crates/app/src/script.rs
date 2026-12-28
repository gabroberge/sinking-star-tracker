//! A scripted drive of the viewer for checks without a mouse: SINKING_STAR_TRACKER_SCRIPT holds steps separated by ";", run
//! one every few seconds (`wait:N` changes the gap before the next step). Steps: home, zoom:+, zoom:-, layer:KEY,
//! open:level:N, open:tower:N, open:gate:N, open:sign:N, goal:KEY, area:N, find:KIND, show:todo|solved|all,
//! search:TEXT, esc, reveal:N, spoilers:on|off, chain:on|off, camp:NAME, overlay:KIND, quit.

use std::time::{Duration, Instant};

/// What a step asks the app for.
pub enum Step {
    Home,
    Zoom(f64),
    Layer(String),
    OpenLevel(usize),
    OpenTower(usize),
    OpenGate(usize),
    OpenSign(usize),
    Goal(String),
    Area(usize),
    Find(String),
    Show(String),
    Search(String),
    Escape,
    Reveal(usize),
    Spoilers(bool),
    Chain(bool),
    Camp(String),
    Overlay(String),
    /// Closes the window.
    Quit,
}

pub struct Script {
    steps: Vec<String>,
    next: usize,
    due: Instant,
}

impl Script {
    pub fn from_env() -> Option<Script> {
        let text = std::env::var("SINKING_STAR_TRACKER_SCRIPT").ok()?;
        let steps: Vec<String> = text.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        if steps.is_empty() {
            return None;
        }
        Some(Script { steps, next: 0, due: Instant::now() + Duration::from_secs(4) })
    }

    /// The step due now, if any.
    pub fn poll(&mut self) -> Option<Step> {
        while self.next < self.steps.len() && Instant::now() >= self.due {
            let text = self.steps[self.next].clone();
            self.next += 1;
            self.due = Instant::now() + Duration::from_secs(4);
            let mut parts = text.splitn(3, ':');
            let head = parts.next().unwrap_or("");
            let a = parts.next().unwrap_or("").to_string();
            let b = parts.next().unwrap_or("").to_string();
            let number = |s: &str| s.parse::<usize>().ok();
            let step = match head {
                "wait" => {
                    self.due = Instant::now() + Duration::from_secs(a.parse().unwrap_or(4));
                    continue;
                }
                "home" => Some(Step::Home),
                "zoom" => Some(Step::Zoom(if a == "-" { 1.0 / crate::map::ZOOM_STEP } else { crate::map::ZOOM_STEP })),
                "layer" => Some(Step::Layer(a)),
                "open" => match (a.as_str(), number(&b)) {
                    ("level", Some(n)) => Some(Step::OpenLevel(n)),
                    ("tower", Some(n)) => Some(Step::OpenTower(n)),
                    ("gate", Some(n)) => Some(Step::OpenGate(n)),
                    ("sign", Some(n)) => Some(Step::OpenSign(n)),
                    _ => None,
                },
                "goal" => Some(Step::Goal(a)),
                "area" => number(&a).map(Step::Area),
                "find" => Some(Step::Find(a)),
                "show" => Some(Step::Show(a)),
                "search" => Some(Step::Search(a)),
                "esc" => Some(Step::Escape),
                "reveal" => number(&a).map(Step::Reveal),
                "spoilers" => Some(Step::Spoilers(a == "on")),
                "chain" => Some(Step::Chain(a == "on")),
                "camp" => Some(Step::Camp(a)),
                "overlay" => Some(Step::Overlay(a)),
                "quit" => Some(Step::Quit),
                _ => None,
            };
            if step.is_some() {
                eprintln!("script: {text}");
                return step;
            }
            eprintln!("script: unknown step {text}");
        }
        None
    }
}
