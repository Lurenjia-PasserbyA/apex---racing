//! AI：保守/激进/技能三性格；样条前瞻点 + 曲率提前刹车；会氮气/手刹漂移/用卡。
//! 与玩家共用同一套物理（ControlInput 驱动），无轨道车作弊路径。
use bevy::prelude::*;

use crate::cards::{CardDefs, CardStack, Cooldowns, DrawOffer, Energy, MicroDecision, VehicleMods, next_f32, splitmix};
use crate::track::TrackRes;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Personality {
    Conservative,
    Aggressive,
    Skillful,
}

#[derive(Component)]
pub struct AiBrain {
    pub personality: Personality,
    pub rng: crate::cards::Rng,
    pub next_skill_check: f32,
}

pub struct AiPlugin;

impl Plugin for AiPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, ai_control_system.run_if(crate::game::in_race_active));
        app.add_systems(Update, ai_card_system.run_if(crate::game::in_race_active));
    }
}

/// 每性格参数：速度上限系数 / 刹车提前系数 / 技能频率 / 攻击性
fn params(p: Personality) -> (f32, f32, f32, f32) {
    match p {
        Personality::Conservative => (0.86, 1.35, 0.25, 0.1),
        Personality::Aggressive => (1.02, 0.9, 0.45, 0.9),
        Personality::Skillful => (0.94, 1.1, 0.95, 0.35),
    }
}

fn ai_control_system(
    track: Res<TrackRes>,
    weather: Res<crate::weather::WeatherRes>,
    mut q: Query<(
        &mut crate::vehicle::ControlInput,
        &AiBrain,
        &crate::vehicle::VehicleStats,
        &crate::track::TrackProgress,
        &VehicleMods,
        &crate::vehicle::VehicleConfig,
        &mut crate::vehicle::Nitro,
    ), With<crate::vehicle::VehicleKind>>,
) {
    let (trk, grid) = (&track.0, &track.1);
    for (mut ctrl, brain, stats, prog, mods, cfg, mut nitro) in q.iter_mut() {
        let (speed_cap, brake_margin, _skill_freq, _aggro) = params(brain.personality);
        // 前瞻距离随速度增加（I02 类卡可加大）
        let base_look = 12.0 + stats.speed * 0.9;
        let look = base_look * if mods.info_flags & crate::cards::INFO_LOOKAHEAD != 0 { 1.3 } else { 1.0 };
        let ahead = trk.sample_s(prog.s + look);
        // 目标点：内线偏置（M13 放宽贴弯心）
        let mut target = ahead.pos;
        let curv_ahead = ahead.curvature;
        if curv_ahead.abs() > 0.002 {
            let apex_bias = trk.width * 0.28 * curv_ahead.signum() * mods.apex_hold_mult;
            target += ahead.left * apex_bias;
        }
        // 转向：目标方向与车头夹角（desired 在右 → cross.y<0 → steer 应为正）
        let desired = (target - stats.pos).normalize_or_zero();
        let fwd = Vec3::new(stats.fwd.x, 0.0, stats.fwd.z).normalize_or_zero();
        let cross = fwd.cross(desired).y;
        let dot = fwd.dot(desired).clamp(-1.0, 1.0);
        let ang = dot.acos() * cross.signum();
        ctrl.steer = (-ang * 2.2).clamp(-1.0, 1.0);

        // 目标速度：v = √(μgR)（M01 提升安全阈值），取前方 3 个采样最小值
        let mu_eff = (weather.mu_mult * (trk.sample_s(prog.s).mu + mods.surface_mu_add)).clamp(0.15, 1.1);
        let mut v_target = cfg.top_speed * speed_cap * mods.top_speed_mult;
        let horizon = (stats.speed * stats.speed / (2.0 * mu_eff * 9.81) * brake_margin).max(30.0);
        let mut d = 10.0;
        while d < horizon + look {
            let sm = trk.sample_s(prog.s + d);
            if sm.curvature.abs() > 0.0015 {
                let r = 1.0 / sm.curvature.abs();
                let v_corner = (mu_eff * 9.81 * r).sqrt() * speed_cap * mods.entry_speed_mult;
                v_target = v_target.min(v_corner);
            }
            d += 15.0;
        }
        // 坡度助力（G09 近似：上坡减速补偿）
        let grade = trk.sample_s(prog.s + 10.0).tangent.y;
        v_target *= 1.0 - grade * 0.4 * (1.0 - mods.grade_assist);

        if stats.speed > v_target * 1.02 {
            ctrl.throttle = 0.0;
            ctrl.brake = ((stats.speed - v_target) / 12.0).clamp(0.15, 1.0);
        } else {
            ctrl.brake = 0.0;
            ctrl.throttle = 1.0;
        }
        // 发卡弯手刹漂移（激进/技能型更常用）
        let hairpin = curv_ahead.abs() > 0.055 && stats.speed > 14.0;
        let use_hb = hairpin && matches!(brain.personality, Personality::Aggressive | Personality::Skillful);
        ctrl.handbrake = use_hb && ang.abs() > 0.5;
        // 氮气：直道且余量充足
        let straight = curv_ahead.abs() < 0.004 && stats.speed > cfg.top_speed * 0.5;
        ctrl.nitro = straight && nitro.amount > 30.0;
        if ctrl.nitro {
            nitro.active = true;
        }
    }
}

/// AI 用卡：选卡与释放/压栈决策按性格
fn ai_card_system(
    time: Res<Time>,
    defs: Res<CardDefs>,
    mut q: Query<(
        Entity,
        &mut DrawOffer,
        &mut CardStack,
        &mut Cooldowns,
        &mut Energy,
        &mut crate::cards::ActiveEffects,
        &mut MicroDecision,
        &mut AiBrain,
        &VehicleMods,
    ), With<AiBrain>>,
    mut rel: MessageWriter<crate::cards::CardReleased>,
    mut stk: MessageWriter<crate::cards::CardStacked>,
) {
    let now = time.elapsed_secs();
    for (e, mut offer, mut stack, mut cd, mut energy, mut fx, mut micro, mut brain, mods) in q.iter_mut() {
        if now < brain.next_skill_check {
            continue;
        }
        let (_sc, _bm, skill_freq, _agg) = params(brain.personality);
        brain.next_skill_check = now + 1.5 + next_f32(&mut brain.rng) * 2.0;
        // 选卡：技能型偏信息/数学，激进偏物理，保守偏地理/生物
        if !offer.candidates.is_empty() {
            let mut best = 0usize;
            let mut best_score = f32::MIN;
            for (i, id) in offer.candidates.iter().enumerate() {
                let Some(def) = defs.get(id) else { continue };
                let pref = match brain.personality {
                    Personality::Skillful => matches!(def.subject.as_str(), "信息" | "数学"),
                    Personality::Aggressive => matches!(def.subject.as_str(), "物理"),
                    Personality::Conservative => matches!(def.subject.as_str(), "地理" | "生物"),
                };
                let score = next_f32(&mut brain.rng) + if pref { 1.0 } else { 0.2 } + def.mods.len() as f32 * 0.1;
                if score > best_score {
                    best_score = score;
                    best = i;
                }
            }
            let id = offer.candidates.swap_remove(best);
            offer.candidates.clear();
            stack.cards.push(crate::cards::StackedCard { def_id: id.clone(), stashed_segment: 0 });
            stk.write(crate::cards::CardStacked { vehicle: e, card: id });
        }
        // 释放决策
        if micro.active.is_none() && !stack.cards.is_empty() && next_f32(&mut brain.rng) < skill_freq {
            let top = stack.cards.last().unwrap().def_id.clone();
            let Some(def) = defs.get(&top).cloned() else { continue };
            if cd.map.get(&def.id).copied().unwrap_or(0.0) > 0.0 || fx.list.len() >= 5 {
                continue;
            }
            let cost = def.energy_cost * mods.energy_cost_mult;
            let (bal, pay) = match def.energy_type {
                crate::cards::EnergyType::Drive => (energy.drive, true),
                crate::cards::EnergyType::Compute => (energy.compute, false),
            };
            if bal < cost {
                let _ = pay;
                continue;
            }
            match def.energy_type {
                crate::cards::EnergyType::Drive => energy.drive -= cost,
                crate::cards::EnergyType::Compute => energy.compute -= cost,
            }
            cd.map.insert(def.id.clone(), def.cooldown);
            stack.cards.pop();
            if def.micro.is_some() {
                // 技能型 AI：微决策按正确率处理（保守 60%，激进 45%，技能 85%）
                let acc = match brain.personality {
                    Personality::Skillful => 0.85,
                    Personality::Conservative => 0.6,
                    Personality::Aggressive => 0.45,
                };
                let ok = next_f32(&mut brain.rng) < acc;
                let mut eff = crate::cards::Effect {
                    def_id: def.id.clone(),
                    mods: def.mods.clone(),
                    remaining: def.duration,
                    penalty: !ok,
                };
                if !ok {
                    eff.remaining *= 0.5;
                }
                fx.list.push(eff);
            } else {
                fx.list.push(crate::cards::Effect {
                    def_id: def.id.clone(),
                    mods: def.mods.clone(),
                    remaining: def.duration,
                    penalty: false,
                });
            }
            rel.write(crate::cards::CardReleased { vehicle: e, card: def.id });
        }
    }
}
