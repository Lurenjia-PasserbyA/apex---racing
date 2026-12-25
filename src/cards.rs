//! 卡牌系统：CardDef 资产（assets/cards/cards.ron）、按赛段抽 3 选 1、
//! 释放/压栈（LIFO，上限 3，I09 临时 4）、冷却、双能量、非阻塞微决策、反制查表。
//! 卡效果全部由学科参数（ModKey）驱动，可从 cards.ron 追踪到物理公式。
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::HashMap;

use crate::track::{MicroDecisionGen, TrackRes};

/// 卡效果写入的物理/学科参数槽
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum ModKey {
    TopSpeedMult,
    AccelMult,
    BrakeMult,
    BrakeDistMult,
    CornerGripMult,
    SlipAngleMult,
    SlipFix,
    DriftCapAdd,
    SteerResponseMult,
    DownforceMult,
    DragMult,
    MassMult,
    CoastMult,
    CollisionLoss,
    LandingLossMult,
    NitroForceMult,
    NitroPeak,
    NitroParabola,
    SurfaceMuAdd,
    GravelMuAdd,
    WetMuAdd,
    IceFix,
    AsphaltOverride,
    WindMult,
    AltitudeComp,
    GradeAssistMult,
    DriveRegenMult,
    ComputeRegenMult,
    EnergyConvert,
    CooldownRateMult,
    EnergyCostMult,
    EntrySpeedMult,
    TorqueSplitFront,
    BrakeBiasFront,
    ApexHoldMult,
    SteerErrorComp,
    InputLagMult,
    OutputSmoothMult,
    BurstMult,
    SlipstreamMult,
    InterferenceResist,
    StackCapAdd,
    ParallelRelease,
    MicroFailPenalty,
    MicroOptions,
    TeamShare,
    WeatherLock,
    InfoFlags,
    RandomBuffChance,
    Interference,
    VisibilityMult,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub enum ModOp {
    Mul,
    Add,
    Set,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModSpec {
    pub key: ModKey,
    pub op: ModOp,
    pub value: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum EnergyType {
    Drive,
    Compute,
}

/// 微决策题型：选项由当前赛道/车辆状态动态生成（非固定题库）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum MicroKind {
    SurfaceMu,
    CurveRadius,
    BrakingDist,
    SurfaceType,
    WindDir,
    NextWeather,
    LookaheadPoint,
    TurnProb,
    ApexAngle,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CardDef {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub desc_release: String,
    pub desc_stack: String,
    pub duration: f32,
    pub stack_duration: Option<f32>,
    pub cooldown: f32,
    pub energy_cost: f32,
    pub energy_type: EnergyType,
    pub micro: Option<MicroKind>,
    pub mods: Vec<ModSpec>,
    pub stack_mods: Option<Vec<ModSpec>>,
    pub counters: Vec<String>,
    pub countered_by: Vec<String>,
}

#[derive(Resource, Default)]
pub struct CardDefs {
    pub all: Vec<CardDef>,
    pub by_id: HashMap<String, usize>,
}

impl CardDefs {
    pub fn get(&self, id: &str) -> Option<&CardDef> {
        self.by_id.get(id).map(|&i| &self.all[i])
    }
}

#[derive(Component, Default)]
pub struct ActiveEffects {
    pub list: Vec<Effect>,
}

#[derive(Clone)]
pub struct Effect {
    pub def_id: String,
    pub mods: Vec<ModSpec>,
    pub remaining: f32,
    /// 微决策答错/被反制 → 数值 ×0.7（或时长减半在释放时处理）
    pub penalty: bool,
}

/// 物理系统读取的聚合修正量
#[derive(Component, Clone)]
pub struct VehicleMods {
    pub top_speed_mult: f32,
    pub accel_mult: f32,
    pub brake_mult: f32,
    pub brake_dist_mult: f32,
    pub corner_grip_mult: f32,
    pub slip_angle_mult: f32,
    pub slip_fix: f32,
    pub drift_cap_add: f32,
    pub steer_response_mult: f32,
    pub downforce_mult: f32,
    pub drag_mult: f32,
    pub mass_mult: f32,
    pub coast_mult: f32,
    pub collision_loss: f32,
    pub landing_loss_mult: f32,
    pub nitro_force_mult: f32,
    pub nitro_peak: f32,
    pub nitro_parabola: f32,
    pub surface_mu_add: f32,
    pub gravel_mu_add: f32,
    pub wet_mu_add: f32,
    pub ice_fix: bool,
    pub asphalt_override: bool,
    pub wind_mult: f32,
    pub altitude_comp: f32,
    pub grade_assist: f32,
    pub drive_regen_mult: f32,
    pub compute_regen_mult: f32,
    pub energy_convert: f32,
    pub cooldown_rate_mult: f32,
    pub energy_cost_mult: f32,
    pub entry_speed_mult: f32,
    pub torque_split_front: f32,
    pub brake_bias_front: f32,
    pub apex_hold_mult: f32,
    pub steer_error_comp: f32,
    pub input_lag_mult: f32,
    pub output_smooth_mult: f32,
    pub burst_mult: f32,
    pub slipstream_mult: f32,
    pub interference_resist: bool,
    pub stack_cap_add: u8,
    pub parallel_release: bool,
    pub micro_fail_penalty: f32,
    pub micro_options: u8,
    pub team_share: bool,
    pub weather_lock: bool,
    pub info_flags: u32,
    pub random_buff_chance: f32,
    pub interference: bool,
    pub visibility_mult: f32,
}

impl Default for VehicleMods {
    fn default() -> Self {
        Self {
            top_speed_mult: 1.0,
            accel_mult: 1.0,
            brake_mult: 1.0,
            brake_dist_mult: 1.0,
            corner_grip_mult: 1.0,
            slip_angle_mult: 1.0,
            slip_fix: 0.0,
            drift_cap_add: 0.0,
            steer_response_mult: 1.0,
            downforce_mult: 1.0,
            drag_mult: 1.0,
            mass_mult: 1.0,
            coast_mult: 1.0,
            collision_loss: 1.0,
            landing_loss_mult: 1.0,
            nitro_force_mult: 1.0,
            nitro_peak: 0.0,
            nitro_parabola: 0.0,
            surface_mu_add: 0.0,
            gravel_mu_add: 0.0,
            wet_mu_add: 0.0,
            ice_fix: false,
            asphalt_override: false,
            wind_mult: 0.0,
            altitude_comp: 0.0,
            grade_assist: 0.0,
            drive_regen_mult: 1.0,
            compute_regen_mult: 1.0,
            energy_convert: 0.0,
            cooldown_rate_mult: 1.0,
            energy_cost_mult: 1.0,
            entry_speed_mult: 1.0,
            torque_split_front: 0.4,
            brake_bias_front: 0.6,
            apex_hold_mult: 1.0,
            steer_error_comp: 0.0,
            input_lag_mult: 1.0,
            output_smooth_mult: 1.0,
            burst_mult: 1.0,
            slipstream_mult: 0.0,
            interference_resist: false,
            stack_cap_add: 0,
            parallel_release: false,
            micro_fail_penalty: 0.7,
            micro_options: 3,
            team_share: false,
            weather_lock: false,
            info_flags: 0,
            random_buff_chance: 0.0,
            interference: false,
            visibility_mult: 1.0,
        }
    }
}

// 信息位（HUD）
pub const INFO_CURVATURE: u32 = 1 << 0;
pub const INFO_RACING_LINE: u32 = 1 << 1;
pub const INFO_LOOKAHEAD: u32 = 1 << 2;
pub const INFO_RADAR: u32 = 1 << 3;
pub const INFO_SURFACE_PREVIEW: u32 = 1 << 4;
pub const INFO_WEATHER_FORECAST: u32 = 1 << 5;
pub const INFO_GHOST: u32 = 1 << 6;
pub const INFO_TELEMETRY_SHARE: u32 = 1 << 7;

#[derive(Component, Default)]
pub struct Cooldowns {
    pub map: HashMap<String, f32>,
}

#[derive(Component)]
pub struct Energy {
    pub drive: f32,
    pub drive_max: f32,
    pub compute: f32,
    pub compute_max: f32,
}

impl Default for Energy {
    fn default() -> Self {
        Self { drive: 60.0, drive_max: 100.0, compute: 60.0, compute_max: 100.0 }
    }
}

#[derive(Component, Default)]
pub struct CardStack {
    /// 栈底 → 栈顶（后进先出，只能释放栈顶）
    pub cards: Vec<StackedCard>,
}

#[derive(Clone)]
pub struct StackedCard {
    pub def_id: String,
    /// 压栈时所处赛段；停留 ≥1 赛段后释放触发“压栈强化”
    pub stashed_segment: usize,
}

#[derive(Component, Default)]
pub struct DrawOffer {
    pub candidates: Vec<String>,
    pub deadline: f32,
}

pub struct PendingEffect {
    pub def_id: String,
    pub mods: Vec<ModSpec>,
    pub duration: f32,
}

pub struct MicroState {
    pub def_id: String,
    pub kind: MicroKind,
    pub options: Vec<String>,
    pub correct: usize,
    pub deadline: f32,
    pub pending: PendingEffect,
}

#[derive(Component, Default)]
pub struct MicroDecision {
    pub active: Option<MicroState>,
    pub pending_effect: Option<PendingEffect>,
}

/// 每局同卡最多出现 2 次
#[derive(Component, Default)]
pub struct RaceCardUsage {
    pub counts: HashMap<String, u8>,
}

/// 当前赛段索引（全局，供压栈强化判定）
#[derive(Resource, Default)]
pub struct RaceClock {
    pub segment: usize,
}

// ---- 事件 ----
#[derive(Message, Debug)]
pub struct CardDrawn {
    pub vehicle: Entity,
    pub candidates: Vec<String>,
}
#[derive(Message, Debug)]
pub struct CardSelected {
    pub vehicle: Entity,
    pub card: String,
}
#[derive(Message, Debug)]
pub struct CardReleased {
    pub vehicle: Entity,
    pub card: String,
}
#[derive(Message, Debug)]
pub struct CardStacked {
    pub vehicle: Entity,
    pub card: String,
}
#[derive(Message, Debug)]
pub struct MicroDecisionResolved {
    pub vehicle: Entity,
    pub card: String,
    pub correct: bool,
}
#[derive(Message, Debug)]
pub struct EffectCountered {
    pub card: String,
    pub by_card: String,
}

pub struct CardPlugin;

impl Plugin for CardPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CardDefs>()
            .init_resource::<RaceClock>()
            .add_message::<CardDrawn>()
            .add_message::<CardSelected>()
            .add_message::<CardReleased>()
            .add_message::<CardStacked>()
            .add_message::<MicroDecisionResolved>()
            .add_message::<EffectCountered>()
            .add_systems(Startup, load_cards)
            .add_systems(
                FixedUpdate,
                (cooldown_system, effect_lifetime_system, sync_mods_system).chain(),
            )
            .add_systems(
                Update,
                (
                    track_segment,
                    draw_on_segment,
                    player_card_keys,
                    open_micro_decisions,
                    micro_decision_keys.run_if(in_any_micro),
                    micro_decision_timeout,
                )
                    .chain(),
            );
    }
}

fn in_any_micro(q: Query<&MicroDecision>) -> bool {
    q.iter().any(|m| m.active.is_some())
}

fn load_cards(mut defs: ResMut<CardDefs>) {
    let path = std::path::Path::new("assets/cards/cards.ron");
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            warn!("无法读取 {path:?}: {e}（请在项目根目录运行）");
            return;
        }
    };
    match ron::from_str::<Vec<CardDef>>(&text) {
        Ok(list) => {
            for (i, c) in list.iter().enumerate() {
                defs.by_id.insert(c.id.clone(), i);
            }
            defs.all = list;
            eprintln!("[apex] 卡牌加载完成：{} 张", defs.all.len());
            info!("卡牌加载完成：{} 张", defs.all.len());
        }
        Err(e) => {
            eprintln!("[apex] cards.ron 解析失败: {e}");
            error!("cards.ron 解析失败: {e}")
        }
    }
}

fn track_segment(mut clock: ResMut<RaceClock>, mut ev: MessageReader<crate::track::SegmentCompleted>) {
    for e in ev.read() {
        clock.segment = clock.segment.max(e.segment + e.lap as usize * 100);
    }
}

/// 赛段完成 → 抽 3 张候选
fn draw_on_segment(
    mut events: MessageReader<crate::track::SegmentCompleted>,
    defs: Res<CardDefs>,
    setup: Res<crate::team::RaceSetup>,
    track: Option<Res<TrackRes>>,
    time: Res<Time>,
    mut q: Query<(&mut DrawOffer, &mut RaceCardUsage)>,
    mut w: MessageWriter<CardDrawn>,
) {
    let Some(track) = track else { return };
    let ncp = track.0.checkpoint_s.len().max(1);
    for ev in events.read() {
        let Ok((mut offer, mut usage)) = q.get_mut(ev.vehicle) else { continue };
        if !offer.candidates.is_empty() {
            continue;
        }
        let phase = (ev.segment as f32 / ncp as f32).min(1.0);
        let mut rng = splitmix((ev.vehicle.index().index() as u64) ^ ((time.elapsed_secs() * 1000.0) as u64));
        let mut picked: Vec<String> = Vec::with_capacity(3);
        for _guard in 0..60 {
            if picked.len() >= 3 {
                break;
            }
            let mut total = 0.0f32;
            let mut ws: Vec<f32> = Vec::with_capacity(defs.all.len());
            for c in &defs.all {
                if usage.counts.get(&c.id).copied().unwrap_or(0) >= 2 || picked.contains(&c.id) {
                    ws.push(0.0);
                    continue;
                }
                let subject_w = match c.subject.as_str() {
                    "数学" | "物理" => 1.0 + (1.0 - phase) * 1.5,
                    "信息" | "地理" => 0.6 + (1.0 - (phase - 0.5).abs()) * 1.6,
                    "生物" | "综合" => 0.4 + phase * 1.8,
                    _ => 1.0,
                };
                let team_boost = if setup.mode == crate::team::RaceModeKind::TeamBattle
                    && matches!(c.id.as_str(), "X03" | "B06" | "I11")
                {
                    1.5
                } else {
                    1.0
                };
                let wgt = subject_w * team_boost;
                ws.push(wgt);
                total += wgt;
            }
            if total <= 0.0 {
                break;
            }
            let mut r = next_f32(&mut rng) * total;
            for (c, &wgt) in defs.all.iter().zip(&ws) {
                r -= wgt;
                if r <= 0.0 {
                    picked.push(c.id.clone());
                    break;
                }
            }
        }
        for id in &picked {
            *usage.counts.entry(id.clone()).or_insert(0) += 1;
        }
        offer.candidates = picked.clone();
        offer.deadline = time.elapsed_secs() + 5.0;
        w.write(CardDrawn { vehicle: ev.vehicle, candidates: picked });
    }
}

/// 玩家操作：1/2/3 选卡（选后入栈）；Q 释放栈顶；候选 5s 超时自动入栈
fn player_card_keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    defs: Res<CardDefs>,
    clock: Res<RaceClock>,
    mut q: ParamSet<(
        Query<
            (
                Entity,
                &crate::vehicle::VehicleKind,
                &mut DrawOffer,
                &mut CardStack,
                &mut Cooldowns,
                &mut Energy,
                &VehicleMods,
                &mut MicroDecision,
            ),
            With<crate::vehicle::Vehicle>,
        >,
        Query<(Entity, &'static mut ActiveEffects)>,
    )>,
    mut sel: MessageWriter<CardSelected>,
    mut rel: MessageWriter<CardReleased>,
    mut stk: MessageWriter<CardStacked>,
    mut ctr: MessageWriter<EffectCountered>,
) {
    let now = time.elapsed_secs();
    let mut pushes: Vec<(Entity, Effect)> = Vec::new();
    let mut counter_marks: Vec<(Entity, String)> = Vec::new(); // (对手实体, 被克制卡 id)
    // 快照全场生效卡（避免 ParamSet 借用冲突）
    let active_ids: Vec<String> = q
        .p1()
        .iter()
        .flat_map(|(_e, fx)| fx.list.iter().map(|e| e.def_id.clone()))
        .collect();
    let fx_counts: Vec<(Entity, usize)> = q.p1().iter().map(|(e, fx)| (e, fx.list.len())).collect();
    for (e, kind, mut offer, mut stack, mut cd, mut energy, mods, mut micro) in q.p0().iter_mut() {
        if !matches!(kind, crate::vehicle::VehicleKind::Player(_)) {
            continue;
        }
        // 候选超时 → 自动压栈第一张
        if !offer.candidates.is_empty() && now > offer.deadline {
            let id = offer.candidates.swap_remove(0);
            stack.cards.push(StackedCard { def_id: id.clone(), stashed_segment: clock.segment });
            stk.write(CardStacked { vehicle: e, card: id });
            offer.candidates.clear();
        }
        // 选卡
        if !offer.candidates.is_empty() {
            for (i, kc) in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3].iter().enumerate() {
                if keys.just_pressed(*kc) && i < offer.candidates.len() {
                    let id = offer.candidates.swap_remove(i);
                    offer.candidates.clear();
                    sel.write(CardSelected { vehicle: e, card: id.clone() });
                    stack.cards.push(StackedCard { def_id: id.clone(), stashed_segment: clock.segment });
                    stk.write(CardStacked { vehicle: e, card: id });
                    break;
                }
            }
        }
        // 释放栈顶
        if keys.just_pressed(KeyCode::KeyQ) && micro.active.is_none() {
            let Some(top) = stack.cards.last().cloned() else { continue };
            let Some(def) = defs.get(&top.def_id).cloned() else { continue };
            let cooled = cd.map.get(&def.id).copied().unwrap_or(0.0) <= 0.0;
            let cost = def.energy_cost * mods.energy_cost_mult;
            let has_energy = match def.energy_type {
                EnergyType::Drive => energy.drive >= cost,
                EnergyType::Compute => energy.compute >= cost,
            };
            let max_effects = if mods.parallel_release { 7 } else { 6 };
            let my_fx = fx_counts.iter().find(|(pe, _)| *pe == e).map(|(_, n)| *n).unwrap_or(0);
            if !cooled || !has_energy || my_fx >= max_effects {
                continue;
            }
            // 反制查表：对手生效卡克制本卡 → 本卡数值削弱（查快照）
            let mut penalty = false;
            for aid in &active_ids {
                if let Some(odef) = defs.get(aid) {
                    if odef.counters.iter().any(|t| *t == def.id) {
                        penalty = true;
                        ctr.write(EffectCountered { card: def.id.clone(), by_card: odef.id.clone() });
                    }
                }
            }
            // 本卡克制对手生效卡 → 记录待削弱
            for target in &def.counters {
                counter_marks.push((e, target.clone()));
            }
            // 压栈强化：停留 ≥1 赛段且定义有 stack_mods
            let long_stack = clock.segment > top.stashed_segment;
            let use_mods = if long_stack {
                def.stack_mods.as_ref().unwrap_or(&def.mods).clone()
            } else {
                def.mods.clone()
            };
            let dur = if long_stack {
                def.stack_duration.unwrap_or(def.duration * 1.25)
            } else {
                def.duration
            };
            match def.energy_type {
                EnergyType::Drive => energy.drive -= cost,
                EnergyType::Compute => energy.compute -= cost,
            }
            cd.map.insert(def.id.clone(), def.cooldown);
            stack.cards.pop();
            if def.micro.is_some() {
                micro.pending_effect = Some(PendingEffect { def_id: def.id.clone(), mods: use_mods, duration: dur });
            } else {
                pushes.push((e, Effect { def_id: def.id.clone(), mods: use_mods, remaining: dur, penalty }));
                rel.write(CardReleased { vehicle: e, card: def.id.clone() });
            }
        }
        // 栈上限（I09 临时 4）
        let cap = (3 + mods.stack_cap_add) as usize;
        while stack.cards.len() > cap {
            stack.cards.remove(0);
        }
    }
    // 应用效果与反制削弱
    let mut p1 = q.p1();
    for (e, eff) in pushes {
        if let Ok((_pe, mut fx)) = p1.get_mut(e) {
            fx.list.push(eff);
        }
    }
    for (caster, target_id) in counter_marks {
        // 削弱所有持有该对手生效卡的实体（原型：全局标记）
        for (_pe, mut other) in p1.iter_mut() {
            for oe in other.list.iter_mut() {
                if oe.def_id == target_id {
                    oe.penalty = true;
                }
            }
        }
        let _ = caster;
    }
}

/// 打开挂起的微决策：选项由当前赛道/车辆状态动态生成
fn open_micro_decisions(
    time: Res<Time>,
    defs: Res<CardDefs>,
    track: Option<Res<TrackRes>>,
    weather: Res<crate::weather::WeatherRes>,
    vehicles: Query<(&GlobalTransform, &crate::vehicle::VehicleStats, &crate::track::TrackProgress)>,
    mut q: Query<(&mut MicroDecision, &VehicleMods)>,
) {
    let Some(track) = track else { return };
    let now = time.elapsed_secs();
    for ((mut micro, mods), (gt, stats, prog)) in q.iter_mut().zip(vehicles.iter()) {
        if micro.active.is_some() {
            continue;
        }
        let Some(p) = micro.pending_effect.take() else { continue };
        let Some(def) = defs.get(&p.def_id) else { continue };
        let Some(kind) = def.micro else { continue };
        let sm = track.0.sample_s(prog.s);
        let (options, correct) = MicroDecisionGen::generate(
            kind,
            &track.0,
            sm.s,
            stats.speed,
            sm.mu,
            weather.wind_label(),
            weather.next_label(),
            &mut splitmix(((now * 1000.0) as u64) ^ 0xABCD),
        );
        micro.active = Some(MicroState {
            def_id: def.id.clone(),
            kind,
            options: options.clone(),
            correct,
            deadline: now + 3.0,
            pending: PendingEffect { def_id: p.def_id, mods: p.mods, duration: p.duration },
        });
        let _ = mods;
    }
}

/// 微决策按键（非阻塞；I14 可降为二选一）
fn micro_decision_keys(
    keys: Res<ButtonInput<KeyCode>>,
    defs: Res<CardDefs>,
    mut q: Query<(Entity, &VehicleMods, &mut MicroDecision, &mut ActiveEffects)>,
    mut res: MessageWriter<MicroDecisionResolved>,
) {
    for (e, mods, mut micro, mut fx) in q.iter_mut() {
        if micro.active.is_none() {
            continue;
        }
        let n = (mods.micro_options as usize).min(3);
        let mut pick: Option<usize> = None;
        for i in 0..n {
            if keys.just_pressed([KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3][i]) {
                pick = Some(i);
            }
        }
        if let Some(p) = pick {
            resolve_micro(e, &mut micro, &mut fx, &defs, p, &mut res);
        }
    }
}

/// 超时自动按默认选项（0）结算
fn micro_decision_timeout(
    time: Res<Time>,
    defs: Res<CardDefs>,
    mut q: Query<(Entity, &mut MicroDecision, &mut ActiveEffects)>,
    mut res: MessageWriter<MicroDecisionResolved>,
) {
    let now = time.elapsed_secs();
    for (e, mut micro, mut fx) in q.iter_mut() {
        if let Some(st) = &micro.active {
            if now > st.deadline {
                let default_pick = st.correct; // 默认选项自动结算：不惩罚（PRD：默认选项自动结算）
                resolve_micro(e, &mut micro, &mut fx, &defs, default_pick, &mut res);
            }
        }
    }
}

fn resolve_micro(
    e: Entity,
    micro: &mut MicroDecision,
    fx: &mut ActiveEffects,
    defs: &CardDefs,
    pick: usize,
    out: &mut MessageWriter<MicroDecisionResolved>,
) {
    let Some(st) = micro.active.take() else { return };
    let correct = st.correct == pick;
    let mut eff = Effect {
        def_id: st.pending.def_id.clone(),
        mods: st.pending.mods.clone(),
        remaining: st.pending.duration,
        penalty: false,
    };
    if !correct {
        // 答错：效果 ×0.7（sync_mods 中处理）或时长减半（取时长减半更直观）
        eff.penalty = true;
        eff.remaining *= 0.5;
    }
    let id = std::mem::take(&mut eff.def_id);
    eff.def_id = id.clone();
    fx.list.push(eff);
    out.write(MicroDecisionResolved { vehicle: e, card: id, correct });
    let _ = defs;
}

/// 冷却递减（FixedUpdate，受冷却流速卡影响）
fn cooldown_system(time: Res<Time>, mut q: Query<(&mut Cooldowns, &VehicleMods)>) {
    let dt = time.delta_secs();
    for (mut cd, mods) in q.iter_mut() {
        for (_k, v) in cd.map.iter_mut() {
            *v = (*v - dt * mods.cooldown_rate_mult).max(0.0);
        }
    }
}

/// 效果寿命递减
fn effect_lifetime_system(time: Res<Time>, mut q: Query<&mut ActiveEffects>) {
    let dt = time.delta_secs();
    for mut fx in q.iter_mut() {
        for eff in fx.list.iter_mut() {
            eff.remaining -= dt;
        }
        fx.list.retain(|e| e.remaining > 0.0);
    }
}

/// 聚合 ActiveEffects → VehicleMods（每 FixedUpdate）
pub fn sync_mods_system(mut q: Query<(&ActiveEffects, &mut VehicleMods)>) {
    for (fx, mut mods) in q.iter_mut() {
        *mods = VehicleMods::default();
        for eff in &fx.list {
            for m in &eff.mods {
                let mut val = m.value;
                if eff.penalty {
                    match m.op {
                        ModOp::Mul => val = 1.0 + (val - 1.0) * 0.7,
                        ModOp::Add => val *= 0.7,
                        ModOp::Set => {}
                    }
                }
                apply_mod(&mut mods, m.key, m.op, val);
            }
        }
    }
}

fn apply_mod(mods: &mut VehicleMods, key: ModKey, op: ModOp, v: f32) {
    macro_rules! mul {
        ($f:expr) => {
            $f = match op {
                ModOp::Mul => $f * v,
                ModOp::Add => $f + v,
                ModOp::Set => v,
            }
        };
    }
    match key {
        ModKey::TopSpeedMult => mul!(mods.top_speed_mult),
        ModKey::AccelMult => mul!(mods.accel_mult),
        ModKey::BrakeMult => mul!(mods.brake_mult),
        ModKey::BrakeDistMult => mul!(mods.brake_dist_mult),
        ModKey::CornerGripMult => mul!(mods.corner_grip_mult),
        ModKey::SlipAngleMult => mul!(mods.slip_angle_mult),
        ModKey::SlipFix => mul!(mods.slip_fix),
        ModKey::DriftCapAdd => mul!(mods.drift_cap_add),
        ModKey::SteerResponseMult => mul!(mods.steer_response_mult),
        ModKey::DownforceMult => mul!(mods.downforce_mult),
        ModKey::DragMult => mul!(mods.drag_mult),
        ModKey::MassMult => mul!(mods.mass_mult),
        ModKey::CoastMult => mul!(mods.coast_mult),
        ModKey::CollisionLoss => mul!(mods.collision_loss),
        ModKey::LandingLossMult => mul!(mods.landing_loss_mult),
        ModKey::NitroForceMult => mul!(mods.nitro_force_mult),
        ModKey::NitroPeak => mul!(mods.nitro_peak),
        ModKey::NitroParabola => mul!(mods.nitro_parabola),
        ModKey::SurfaceMuAdd => mul!(mods.surface_mu_add),
        ModKey::GravelMuAdd => mul!(mods.gravel_mu_add),
        ModKey::WetMuAdd => mul!(mods.wet_mu_add),
        ModKey::IceFix => mods.ice_fix = true,
        ModKey::AsphaltOverride => mods.asphalt_override = true,
        ModKey::WindMult => mul!(mods.wind_mult),
        ModKey::AltitudeComp => mul!(mods.altitude_comp),
        ModKey::GradeAssistMult => mul!(mods.grade_assist),
        ModKey::DriveRegenMult => mul!(mods.drive_regen_mult),
        ModKey::ComputeRegenMult => mul!(mods.compute_regen_mult),
        ModKey::EnergyConvert => mul!(mods.energy_convert),
        ModKey::CooldownRateMult => mul!(mods.cooldown_rate_mult),
        ModKey::EnergyCostMult => mul!(mods.energy_cost_mult),
        ModKey::EntrySpeedMult => mul!(mods.entry_speed_mult),
        ModKey::TorqueSplitFront => mods.torque_split_front = v.clamp(0.2, 0.8),
        ModKey::BrakeBiasFront => mods.brake_bias_front = v.clamp(0.3, 0.9),
        ModKey::ApexHoldMult => mul!(mods.apex_hold_mult),
        ModKey::SteerErrorComp => mul!(mods.steer_error_comp),
        ModKey::InputLagMult => mul!(mods.input_lag_mult),
        ModKey::OutputSmoothMult => mul!(mods.output_smooth_mult),
        ModKey::BurstMult => mul!(mods.burst_mult),
        ModKey::SlipstreamMult => mul!(mods.slipstream_mult),
        ModKey::InterferenceResist => mods.interference_resist = true,
        ModKey::StackCapAdd => mods.stack_cap_add = mods.stack_cap_add.max(v as u8),
        ModKey::ParallelRelease => mods.parallel_release = true,
        ModKey::MicroFailPenalty => mods.micro_fail_penalty = v,
        ModKey::MicroOptions => mods.micro_options = mods.micro_options.min(v as u8).max(2),
        ModKey::TeamShare => mods.team_share = true,
        ModKey::WeatherLock => mods.weather_lock = true,
        ModKey::InfoFlags => mods.info_flags |= v as u32,
        ModKey::RandomBuffChance => mul!(mods.random_buff_chance),
        ModKey::Interference => mods.interference = true,
        ModKey::VisibilityMult => mul!(mods.visibility_mult),
    }
}

// ---- 轻量随机（无外部依赖） ----
pub struct Rng(pub u64);
pub fn splitmix(seed: u64) -> Rng {
    Rng(seed)
}
pub fn next_u64(rng: &mut Rng) -> u64 {
    rng.0 = rng.0.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = rng.0;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}
pub fn next_f32(rng: &mut Rng) -> f32 {
    (next_u64(rng) >> 40) as f32 / (1u64 << 24) as f32
}
