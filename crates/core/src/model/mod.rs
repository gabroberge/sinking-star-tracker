//! The progression model: level states, Freezers, reachability, plans, goals, totals and the spoiler model. GUI-free.

pub mod achievements;
pub mod areas;
pub mod credits;
pub mod find_kinds;
pub mod fog;
pub mod game;
pub mod goal_roles;
pub mod goals;
pub mod goals_view;
pub mod layers;
pub mod level_freezers;
pub mod names;
pub mod need_chain;
pub mod next_steps;
pub mod plans;
pub mod progress;
pub mod progress_model;
pub mod requirements;
pub mod route_needs;
pub mod teleporters;
pub mod totals;
pub mod towers;
pub mod unlocking;
pub mod way_in;

pub use game::Game;
pub use progress::{compute_progress, CampaignProgress};
pub use progress_model::{CampaignSaves, ProgressModel};
pub use plans::{unlock_plan, PlanRoot, UnlockPlan};
