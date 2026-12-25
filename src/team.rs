//! 团战：碰撞分层（CollisionGroups 三模式）与轮发状态机。
//! 规则：禁止运行时禁用碰撞体或瞬移跳过碰撞，全部通过 layer-mask 实现。
use avian3d::prelude::*;
use bevy::prelude::*;

/// 物理碰撞层位定义
pub struct Layer;
impl Layer {
    pub const WALL: u32 = 1 << 15;
    pub const VEHICLES: u32 = 0xFFFF; // 所有队伍位
    pub fn team_bit(team: usize) -> u32 {
        1 << (team.min(14) as u32)
    }
}

/// 团战出发规则
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamRaceRule {
    /// 轮发：队友按棒次依次出发
    Relay,
    /// 同时发（无碰撞）：队友之间完全无交互，可与对手碰撞
    SimultaneousNoCollision,
    /// 同时发（无友方碰撞）：队友之间无物理响应但保留对手接触报告
    SimultaneousNoFriendlyCollision,
}

/// 全局比赛模式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaceModeKind {
    /// 人机
    VsAi,
    /// 本地双人同屏
    LocalVs,
    /// 团战
    TeamBattle,
}

#[derive(Resource)]
pub struct RaceSetup {
    pub mode: RaceModeKind,
    pub team_rule: TeamRaceRule,
    pub track_index: usize,
    pub car_p1: usize,
    pub car_p2: usize,
    pub tier: crate::render_tier::RenderTier,
}

impl Default for RaceSetup {
    fn default() -> Self {
        Self {
            mode: RaceModeKind::VsAi,
            team_rule: TeamRaceRule::SimultaneousNoFriendlyCollision,
            track_index: 0,
            car_p1: 0,
            car_p2: 1,
            tier: crate::render_tier::RenderTier(crate::render_tier::Tier::Medium),
        }
    }
}

/// 车辆所属队伍
#[derive(Component)]
pub struct Team(pub usize);

/// 轮发状态机
#[derive(Resource)]
pub struct RelayState {
    /// 每队当前在场棒次（None = 该队未启用轮发）
    pub active_runner: Vec<Option<Entity>>,
    pub race_started: bool,
}

impl Default for RelayState {
    fn default() -> Self {
        Self { active_runner: vec![None, None], race_started: false }
    }
}

/// 计算某队伍车辆在给定规则下的碰撞分层
pub fn vehicle_collision_layers(team: usize, rule: TeamRaceRule, mode: RaceModeKind) -> CollisionLayers {
    let own = Layer::team_bit(team);
    let others = Layer::VEHICLES & !own;
    match (mode, rule) {
        // 人机/单人：与所有车辆、墙碰撞
        (RaceModeKind::VsAi, _) | (RaceModeKind::LocalVs, _) => {
            CollisionLayers::from_bits(own, Layer::VEHICLES | Layer::WALL)
        }
        // 轮发：队友不同时在场，保留全部碰撞层（真实接触）
        (RaceModeKind::TeamBattle, TeamRaceRule::Relay) => {
            CollisionLayers::from_bits(own, Layer::VEHICLES | Layer::WALL)
        }
        // 同时发（无碰撞）：同队位互不包含，完全无交互
        (RaceModeKind::TeamBattle, TeamRaceRule::SimultaneousNoCollision) => {
            CollisionLayers::from_bits(own, others | Layer::WALL)
        }
        // 同时发（无友方碰撞）：同上过滤友方，但保留对手接触报告（事件位见 spawn）
        (RaceModeKind::TeamBattle, TeamRaceRule::SimultaneousNoFriendlyCollision) => {
            CollisionLayers::from_bits(own, others | Layer::WALL)
        }
    }
}

pub struct TeamPlugin;

impl Plugin for TeamPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<RelayState>();
        app.init_resource::<RaceSetup>();
    }
}

/// 轮发门控：非当前棒次的车辆冻结在出发点（不销毁碰撞体，仅零输入）
pub fn relay_gate_system(
    mut relay: ResMut<RelayState>,
    setup: Res<RaceSetup>,
    mut q: Query<(
        Entity,
        &Team,
        &mut crate::vehicle::ControlInput,
        &mut crate::vehicle::Nitro,
        &mut avian3d::prelude::LinearVelocity,
        &crate::track::TrackProgress,
    )>,
) {
    if setup.mode != RaceModeKind::TeamBattle || setup.team_rule != TeamRaceRule::Relay {
        return;
    }
    // 交接：当前跑者完赛 → 释放该队棒次
    for (e, team, _c, _n, _v, prog) in q.iter() {
        let t = team.0.min(relay.active_runner.len() - 1);
        if relay.active_runner[t] == Some(e) && prog.finished {
            relay.active_runner[t] = None;
        }
    }
    for (e, team, mut ctrl, mut nitro, mut vel, _prog) in q.iter_mut() {
        let t = team.0.min(relay.active_runner.len() - 1);
        match relay.active_runner[t] {
            Some(runner) if runner == e => {
                // 当前跑者放行
            }
            Some(_) => {
                // 等待出发：冻结（零输入 + 零速度），不删碰撞体
                *ctrl = crate::vehicle::ControlInput::default();
                nitro.active = false;
                vel.0 = Vec3::ZERO;
            }
            None => {
                relay.active_runner[t] = Some(e);
            }
        }
    }
}
