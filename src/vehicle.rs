//! 车辆：Avian3D 动态刚体 + 自研轮胎模型（摩擦圆/滑移角）+ 悬挂（解析赛道地面）
//! + 手刹漂移 + 氮气。玩家与 AI 共用同一套物理，禁止轨道车作弊。
//! 所有力在 FixedUpdate（120Hz）施加，禁止用帧时间直接积分。
use avian3d::prelude::*;
use bevy::prelude::*;

use crate::cards::VehicleMods;
use crate::track::{SurfaceType, TrackRes};
use crate::weather::WeatherRes;

#[derive(Component)]
pub struct Vehicle;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum VehicleKind {
    Player(u8),
    Ai,
}

/// 统一控制输入（玩家输入系统 / AI 系统写入，物理系统读取）
#[derive(Component, Default, Clone, Copy)]
pub struct ControlInput {
    pub throttle: f32, // 0..1
    pub brake: f32,    // 0..1
    pub steer: f32,    // -1..1
    pub handbrake: bool,
    pub nitro: bool,
}

#[derive(Component, Clone)]
pub struct VehicleConfig {
    pub name: &'static str,
    pub mass: f32,
    pub engine_force: f32,
    pub brake_force: f32,
    pub top_speed: f32,
    pub steer_max: f32,
    pub wheelbase: f32,
    pub track_half: f32,
    pub wheel_radius: f32,
    pub com_height: f32,
    pub downforce: f32,
    pub drag: f32,
    pub nitro_force: f32,
    pub nitro_capacity: f32,
    pub body_color: Color,
    /// 轮廓风格：0 楔形拉力 1 宽体 GT 2 单座
    pub shape: u8,
}

pub const CARS: [VehicleConfig; 3] = [
    VehicleConfig {
        name: "赤隼 RALLY",
        mass: 1180.0,
        engine_force: 15500.0,
        brake_force: 21000.0,
        top_speed: 62.0,
        steer_max: 0.62,
        wheelbase: 2.70,
        track_half: 0.86,
        wheel_radius: 0.36,
        com_height: 0.62,
        downforce: 1.6,
        drag: 0.55,
        nitro_force: 9500.0,
        nitro_capacity: 100.0,
        body_color: Color::srgb(0.10, 0.11, 0.13),
        shape: 0,
    },
    VehicleConfig {
        name: "夜枭 GT",
        mass: 1320.0,
        engine_force: 14500.0,
        brake_force: 22500.0,
        top_speed: 58.0,
        steer_max: 0.58,
        wheelbase: 2.55,
        track_half: 0.95,
        wheel_radius: 0.34,
        com_height: 0.52,
        downforce: 2.6,
        drag: 0.48,
        nitro_force: 9000.0,
        nitro_capacity: 110.0,
        body_color: Color::srgb(0.07, 0.09, 0.12),
        shape: 1,
    },
    VehicleConfig {
        name: "雷脊 F-3",
        mass: 980.0,
        engine_force: 16800.0,
        brake_force: 20000.0,
        top_speed: 66.0,
        steer_max: 0.68,
        wheelbase: 2.90,
        track_half: 0.80,
        wheel_radius: 0.30,
        com_height: 0.42,
        downforce: 3.4,
        drag: 0.42,
        nitro_force: 10500.0,
        nitro_capacity: 90.0,
        body_color: Color::srgb(0.09, 0.10, 0.10),
        shape: 2,
    },
];

/// 升级等级（0..=5），效果落入物理参数
#[derive(Component, Clone, Copy, Default)]
pub struct Upgrades {
    pub engine: u8,
    pub tires: u8,
    pub suspension: u8,
    pub nitro: u8,
    pub lightweight: u8,
}

impl Upgrades {
    /// 学科点数升级：氮气效率每级 +5% 递减至 +3%
    pub fn apply_upgrade(&mut self, which: UpgradeKind) -> bool {
        let (slot, cap) = match which {
            UpgradeKind::Engine => (&mut self.engine, 5),
            UpgradeKind::Tires => (&mut self.tires, 5),
            UpgradeKind::Suspension => (&mut self.suspension, 5),
            UpgradeKind::Nitro => (&mut self.nitro, 5),
            UpgradeKind::Lightweight => (&mut self.lightweight, 5),
        };
        if *slot < cap {
            *slot += 1;
            true
        } else {
            false
        }
    }
    pub fn nitro_efficiency(&self) -> f32 {
        // 0.05, 0.05, 0.04, 0.04, 0.03, 0.03 递减
        let table = [1.0, 1.05, 1.10, 1.14, 1.18, 1.21];
        table[self.nitro.min(5) as usize]
    }
}

#[derive(Clone, Copy)]
pub enum UpgradeKind {
    Engine,
    Tires,
    Suspension,
    Nitro,
    Lightweight,
}

#[derive(Component, Default)]
pub struct Nitro {
    pub amount: f32,
    pub active: bool,
    pub active_time: f32,
}

#[derive(Component, Default)]
pub struct Shield {
    pub amount: f32,
}

#[derive(Component, Default)]
pub struct DriftState {
    pub drifting: bool,
    pub drift_time: f32,
    pub slip_angle: f32,
}

#[derive(Component, Default)]
pub struct SurfaceContact {
    pub mu: f32,
    pub surface: Option<SurfaceType>,
    pub airborne: bool,
}

#[derive(Component, Default)]
pub struct VehicleStats {
    pub speed: f32,
    pub v_long: f32,
    pub prev_vel: Vec3,
    pub rpm: f32,
    pub stuck_time: f32,
    pub pos: Vec3,
    pub fwd: Vec3,
}

#[derive(Component)]
pub struct WheelVisuals(pub [Entity; 4]);

pub struct VehiclePlugin;

impl Plugin for VehiclePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, player_input_system.run_if(crate::game::in_race_active));
    }
}

/// 键盘输入 → ControlInput（本地双人分键，输入不串键）
/// P1: W/S/A/D + Space 手刹 + LShift 氮气；P2: 方向键 + RShift 手刹 + RCtrl 氮气
/// 单人模式下方向键与 WASD 等效。
pub fn player_input_system(
    keys: Res<ButtonInput<KeyCode>>,
    setup: Res<crate::team::RaceSetup>,
    mut q: Query<(&VehicleKind, &mut ControlInput), With<Vehicle>>,
) {
    for (kind, mut ctrl) in q.iter_mut() {
        let VehicleKind::Player(idx) = kind else { continue };
        let solo = setup.mode != crate::team::RaceModeKind::LocalVs;
        let (up, down, left, right, hb, nitro) = match idx {
            0 if solo => (
                keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp),
                keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown),
                keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft),
                keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight),
                keys.pressed(KeyCode::Space),
                keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
            ),
            0 => (
                keys.pressed(KeyCode::KeyW),
                keys.pressed(KeyCode::KeyS),
                keys.pressed(KeyCode::KeyA),
                keys.pressed(KeyCode::KeyD),
                keys.pressed(KeyCode::Space),
                keys.pressed(KeyCode::ShiftLeft),
            ),
            _ => (
                keys.pressed(KeyCode::ArrowUp),
                keys.pressed(KeyCode::ArrowDown),
                keys.pressed(KeyCode::ArrowLeft),
                keys.pressed(KeyCode::ArrowRight),
                keys.pressed(KeyCode::ShiftRight),
                keys.pressed(KeyCode::ControlRight),
            ),
        };
        ctrl.throttle = if up { 1.0 } else { 0.0 };
        ctrl.brake = if down { 1.0 } else { 0.0 };
        ctrl.steer = (if right {1.0} else {0.0}) - (if left {1.0} else {0.0});
        ctrl.handbrake = hb;
        ctrl.nitro = nitro;
    }
}

/// 有效配置（基础 + 升级）
fn eff(cfg: &VehicleConfig, up: &Upgrades, mods: &VehicleMods) -> (f32, f32, f32, f32, f32) {
    let engine = cfg.engine_force * (1.0 + 0.06 * up.engine as f32) * mods.accel_mult;
    let top = cfg.top_speed * (1.0 + 0.02 * up.engine as f32) * mods.top_speed_mult;
    let grip = (1.0 + 0.04 * up.tires as f32) * mods.corner_grip_mult;
    let brake = cfg.brake_force * (1.0 + 0.05 * up.suspension as f32) * mods.brake_mult;
    let steer = cfg.steer_max * (1.0 + 0.03 * up.lightweight as f32) * mods.steer_response_mult;
    (engine, top, grip, brake, steer)
}

/// 主物理系统（FixedUpdate）
#[allow(clippy::too_many_arguments)]
pub fn vehicle_physics_system(
    time: Res<Time>,
    track: Res<TrackRes>,
    weather: Res<WeatherRes>,
    mut q: Query<(
        &VehicleConfig,
        &Upgrades,
        &VehicleMods,
        &ControlInput,
        &mut Nitro,
        &mut DriftState,
        &mut SurfaceContact,
        &mut VehicleStats,
        &RigidBody,
        &mut Position,
        &mut Rotation,
        &mut LinearVelocity,
        &mut AngularVelocity,
        Option<&mut crate::cards::Energy>,
        &crate::track::TrackProgress,
    ), With<Vehicle>>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    let (trk, grid) = (&track.0, &track.1);

    for (
        cfg,
        up,
        mods,
        ctrl,
        mut nitro,
        mut drift,
        mut contact,
        mut stats,
        _rb,
        mut pos,
        mut rot,
        mut linvel,
        mut angvel,
        energy,
        prog,
    ) in q.iter_mut()
    {
        let (engine_f, top_speed, grip_mult, brake_f, steer_max) = eff(cfg, up, mods);
        let mass = cfg.mass * mods.mass_mult * (1.0 - 0.015 * up.lightweight as f32);
        let q_rot = rot.0;
        let v = linvel.0;
        let w = angvel.0;

        // 姿态
        let fwd = q_rot * Vec3::X;
        let fwd_h = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or_zero();
        let right_h = Vec3::new(-fwd_h.z, 0.0, fwd_h.x); // 车辆右侧
        let up_b = q_rot * Vec3::Y;

        // 高原动力衰减（海拔每 1000m −3%，G04 补偿）
        let altitude = pos.y.max(0.0f32);
        let alt_mult = (1.0 - altitude / 1000.0 * 0.03 * (1.0 - mods.altitude_comp)).max(0.7);

        let mut accel = Vec3::ZERO;
        let mut torque_body = Vec3::ZERO;

        // 转向角（速度越高转向越收敛）
        let speed = v.length();
        let speed_factor = 1.0 - (speed / (top_speed * 1.4)).min(0.55);
        let steer_ang = ctrl.steer.clamp(-1.0, 1.0) * steer_max * speed_factor;

        let wb = cfg.wheelbase;
        let th = cfg.track_half;
        let wr = cfg.wheel_radius;
        let wheel_offsets = [
            (Vec3::new(wb * 0.5, -cfg.com_height + wr, th), true),
            (Vec3::new(wb * 0.5, -cfg.com_height + wr, -th), true),
            (Vec3::new(-wb * 0.5, -cfg.com_height + wr, th), false),
            (Vec3::new(-wb * 0.5, -cfg.com_height + wr, -th), false),
        ];

        let k_sus = 42000.0 * (1.0 + 0.08 * up.suspension as f32);
        let c_sus = 7000.0;
        let corner_k = 9.5; // 侧偏刚度系数（×load）

        let mut ground_contact = false;
        let mut avg_n = Vec3::ZERO;
        let mut avg_mu = 0.0;
        let mut n_wheels = 0;

        for (off, front) in wheel_offsets {
            let attach = pos.0 + q_rot * off;
            let Some((gy, n, mu_s, surf, _s)) = trk.ground_at(grid, attach, Some(prog.s)) else {
                continue;
            };
            let compression = (attach.y - wr) - gy;
            if compression < -0.6 {
                continue; // 腾空
            }
            ground_contact = true;
            let t = compression.clamp(-0.2, 0.4);
            let r_i = attach - Vec3::new(0.0, 0.0, 0.0) - pos.0; // 相对质心
            let v_i = v + w.cross(q_rot * off);
            let rel_vn = v_i.dot(n);
            let mut load = k_sus * (0.06 - t) - c_sus * rel_vn;
            load = load.clamp(0.0f32, 16000.0);
            avg_n += n * load;
            avg_mu += mu_s;
            n_wheels += 1;

            // 有效 μ：路面 × 天气 × 升级 × 卡修正 + 特殊路面卡
            let mut mu_eff = mu_s * weather.mu_mult * grip_mult;
            match surf {
                SurfaceType::Gravel => mu_eff += mods.gravel_mu_add,
                SurfaceType::WetAsphalt | SurfaceType::Asphalt => {
                    mu_eff += if weather.mu_mult < 0.95 { mods.wet_mu_add } else { 0.0 }
                }
                SurfaceType::Ice => {
                    if mods.ice_fix {
                        mu_eff = mu_eff.max(0.30);
                    }
                }
                SurfaceType::Concrete => {}
            }
            mu_eff += mods.surface_mu_add;
            if mods.asphalt_override && mu_eff < 0.85 * weather.mu_mult {
                mu_eff = 0.85 * weather.mu_mult;
            }
            if ctrl.handbrake && !front {
                mu_eff *= 0.35; // 后轮锁死低附着
            }
            let mu_max_force = mu_eff * load;

            // 车轮方向（前轮受转向）
            let delta = if front { steer_ang } else { 0.0 };
            let wheel_fwd = (fwd_h * delta.cos() + right_h * delta.sin()).try_normalize().unwrap_or(fwd_h);
            let wheel_lat = wheel_fwd.cross(Vec3::Y).try_normalize().unwrap_or(right_h); // 指向左
            let v_long = v_i.dot(wheel_fwd);
            let v_lat = v_i.dot(wheel_lat);
            let slip = (v_lat / (v_long.abs() + 2.0)).atan();

            // 纵向力：驱动 / 制动 / 手刹
            let mut fx = 0.0;
            let drive_share = if front { mods.torque_split_front } else { 1.0 - mods.torque_split_front };
            if ctrl.throttle > 0.0 {
                fx += engine_f * ctrl.throttle * alt_mult * drive_share * mods.burst_mult;
            }
            if ctrl.brake > 0.0 {
                let bias = if front { mods.brake_bias_front } else { 1.0 - mods.brake_bias_front };
                fx -= brake_f * ctrl.brake * bias * mods.brake_dist_mult * v_long.signum();
            }
            if ctrl.handbrake && !front {
                fx -= brake_f * 0.55 * v_long.signum();
            }
            // 发动机制动 / 惯性滑行（P07）
            if ctrl.throttle <= 0.0 && ctrl.brake <= 0.0 {
                fx -= v_long.signum() * 800.0 * (2.0 - mods.coast_mult).clamp(0.4, 1.6);
            }
            // 滚动阻力
            fx -= v_long.signum() * load * 0.015;

            // 横向力
            let mut fy = -corner_k * slip.tan().clamp(-0.7, 0.7) * load;
            fy *= 1.0 + mods.slip_fix; // M09 侧滑角修正
            if mods.slip_angle_mult != 1.0 {
                fy *= mods.slip_angle_mult.recip(); // P12 防摆：等效降低侧滑
            }

            // 摩擦圆合成限制
            let f_lat_lim = mu_max_force;
            let fy_lim = (mu_max_force * mu_max_force - fx.min(mu_max_force).max(-mu_max_force).powi(2)).max(0.0).sqrt();
            if fy.abs() > fy_lim {
                fy = fy.signum() * fy_lim;
            }
            let f_long_lim = f_lat_lim;
            fx = fx.clamp(-f_long_lim, f_long_lim);

            // 下压力（悬挂行程/落地 P05 由 spring clamp 近似）
            let down = cfg.downforce * (1.0 + 0.1 * up.suspension as f32) * mods.downforce_mult * v_long * v_long;

            // 合力：弹簧支撑（沿法向）+ 纵横向轮胎力 − 下压
            let f_world = wheel_fwd * fx + wheel_lat * fy + n * (load - down);
            accel += f_world / mass;
            torque_body += (q_rot.inverse() * r_i).cross(q_rot.inverse() * f_world);
        }

        contact.airborne = !ground_contact;
        if n_wheels > 0 {
            contact.mu = avg_mu / n_wheels as f32;
            contact.surface = Some(SurfaceType::Asphalt);
        } else {
            contact.surface = None;
        }

        // 空气阻力（P09）
        let drag_c = cfg.drag * mods.drag_mult * (1.0 - 0.02 * up.lightweight as f32);
        accel += -v * speed * drag_c / mass;

        // 风向利用（G05）
        if mods.wind_mult > 0.0 {
            let wind_along = v.dot(weather.wind_dir) * weather.wind_speed;
            accel += fwd_h * wind_along * mods.wind_mult / mass * 60.0;
        }

        // 尾流（P16）
        accel += fwd_h * mods.slipstream_mult * engine_f * 0.12 / mass;

        // 氮气
        if nitro.active && nitro.amount > 0.0 {
            nitro.active_time += dt;
            // 抛物线推力曲线（M05）：前段强后段弱；否则平坦
            let frac = (nitro.active_time / 3.0).min(1.0);
            let profile = if mods.nitro_parabola > 0.0 {
                (4.0 * frac * (1.0 - frac)).max(0.25f32) * (1.0 + mods.nitro_peak)
            } else {
                1.0 + mods.nitro_peak * 0.5
            };
            let f = cfg.nitro_force * up.nitro_efficiency() * profile * mods.nitro_force_mult;
            accel += fwd_h * f / mass;
            nitro.amount = (nitro.amount - 30.0 * dt / up.nitro_efficiency()).max(0.0);
            if nitro.amount <= 0.0 {
                nitro.active = false;
            }
        } else {
            nitro.active_time = 0.0;
        }

        // 极速限制（软限：接近极速时推力衰减）
        let v_long_now = v.dot(fwd_h);
        if v_long_now > top_speed && ctrl.throttle > 0.0 && !nitro.active {
            accel += fwd_h * -(v_long_now - top_speed) * 12.0;
        }

        // 自平衡：车身 up 对齐地面法向
        let n_avg = if n_wheels > 0 {
            (avg_n / (avg_mu.max(0.01).min(1.0) * 1000.0 + 1.0)).try_normalize().unwrap_or(Vec3::Y)
        } else {
            Vec3::Y
        };
        let n_avg = if ground_contact { avg_n.try_normalize().unwrap_or(Vec3::Y) } else { Vec3::Y };
        let level_t = up_b.cross(n_avg);
        let i_pitch = mass * (wb * wb + 1.0) / 12.0;
        let i_yaw = mass * (wb * wb + (2.0 * th) * (2.0 * th)) / 12.0;
        let k_level = 26000.0 * (1.0 + 0.1 * up.suspension as f32);
        let w_body = q_rot.inverse() * w;
        torque_body += q_rot.inverse() * (level_t * k_level * 0.001) * i_pitch;
        // 角速度阻尼
        let mut w_body = w_body;
        w_body.x *= (1.0 - 3.5 * dt).max(0.0);
        w_body.z *= (1.0 - 3.5 * dt).max(0.0);
        w_body.y *= (1.0 - 1.2 * dt).max(0.0);
        // 侧向速度阻尼（防横向漂移过远，保留漂移手感）
        let lat_v = v.dot(right_h);
        let lat_damp = if ctrl.handbrake { 0.6 } else { 2.2 + grip_mult };
        accel += right_h * -lat_v * lat_damp;

        // 积分（固定步长）
        let new_v = v + accel * dt;
        let new_w_body = w_body
            + Vec3::new(
                torque_body.x / i_pitch,
                torque_body.y / i_yaw,
                torque_body.z / i_pitch,
            ) * dt;
        linvel.0 = new_v;
        angvel.0 = q_rot * new_w_body;
        // 位置由 Avian 物理积分（避免双重积分）

        // 状态记录
        stats.prev_vel = v;
        stats.speed = linvel.0.length();
        stats.v_long = linvel.0.dot(fwd_h);
        stats.pos = pos.0;
        stats.fwd = fwd_h;
        stats.rpm = ((stats.v_long.abs() / top_speed) * 0.8 + ctrl.throttle * 0.2).clamp(0.05, 1.0);

        // 漂移判定
        let slip_a = (v.dot(right_h) / (stats.v_long.abs() + 4.0)).abs();
        drift.slip_angle = slip_a.atan().to_degrees();
        let is_drift = slip_a > 0.22 && stats.speed > 8.0;
        if is_drift {
            drift.drift_time += dt;
        } else {
            drift.drift_time = 0.0;
        }
        drift.drifting = is_drift;

        // 能量回收（M08 积分蓄能 + 基础回复）
        if let Some(mut e) = energy {
            let regen_drive = 2.2 * mods.drive_regen_mult;
            let regen_compute = 1.6 * mods.compute_regen_mult;
            let mut d = regen_drive;
            if ctrl.brake > 0.0 && stats.v_long.abs() > 5.0 {
                d += 6.0 * mods.energy_convert; // 动能→能量转化
            }
            e.drive = (e.drive + d * dt).min(e.drive_max);
            e.compute = (e.compute + regen_compute * dt).min(e.compute_max);
        }
        let _ = level_t;
    }
}

/// 氮气触发（输入边沿 + 卡效果）
pub fn nitro_trigger_system(
    mut q: Query<(&ControlInput, &mut Nitro, &VehicleMods)>,
) {
    for (ctrl, mut nitro, mods) in q.iter_mut() {
        if ctrl.nitro && nitro.amount > 1.0 {
            nitro.active = true;
        }
        let _ = mods;
    }
}

/// 碰撞后速度恢复（X02 / P01）
pub fn speed_recovery_system(
    time: Res<Time>,
    mut q: Query<(&VehicleStats, &VehicleMods, &mut LinearVelocity, &mut DriftState), With<Vehicle>>,
) {
    let dt = time.delta_secs();
    for (stats, mods, mut vel, mut drift) in q.iter_mut() {
        let dv = vel.0 - stats.prev_vel;
        if dv.length_squared() > 25.0 && stats.speed > 5.0 {
            // 大幅减速事件（碰撞）：按损失系数补偿
            vel.0 -= dv * (1.0 - mods.collision_loss).clamp(0.0, 0.8);
            drift.drift_time = 0.0;
        }
        let _ = dt;
    }
}

/// 悬崖/翻车复位（安全点重生，非跳过碰撞）
pub fn respawn_system(
    time: Res<Time>,
    track: Res<TrackRes>,
    mut q: Query<(
        &GlobalTransform,
        &VehicleStats,
        &mut crate::track::TrackProgress,
        &mut Position,
        &mut Rotation,
        &mut LinearVelocity,
        &mut AngularVelocity,
    )>,
) {
    let (trk, grid) = (&track.0, &track.1);
    for (gt, _stats, mut prog, mut pos, mut rot, mut linvel, mut angvel) in q.iter_mut() {
        let p = gt.translation();
        let s = trk.nearest_s(grid, p, Some(prog.s));
        let sm = trk.sample_s(s);
        let fell = p.y < sm.pos.y - 6.0;
        let up = (rot.0 * Vec3::Y).dot(Vec3::Y);
        let stuck = up < 0.3 && linvel.length() < 2.0;
        if fell || stuck {
            let (safe_p, safe_s) = prog.last_safe;
            let sm = trk.sample_s(safe_s);
            let yaw = sm.tangent.z.atan2(sm.tangent.x);
            pos.0 = safe_p + sm.tangent * 2.0;
            rot.0 = Quat::from_rotation_y(-yaw);
            linvel.0 = Vec3::ZERO;
            angvel.0 = Vec3::ZERO;
            prog.s = safe_s;
        }
        let _ = time;
    }
}

/// 生成车辆（物理刚体 + 程序化低模车体，非纯方块）
pub fn spawn_vehicle(
    cmds: &mut Commands,
    mats: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    cfg: &VehicleConfig,
    kind: VehicleKind,
    team: usize,
    setup: &crate::team::RaceSetup,
    start: (Vec3, f32),
) -> Entity {
    let yaw = start.1;
    // 局部 +X 为车头：rotation_y(-yaw) 使 X 轴对齐切线 (cos yaw, 0, sin yaw)
    let rot = Quat::from_rotation_y(-yaw);
    let e = cmds
        .spawn((
            Vehicle,
            kind,
            cfg.clone(),
            Upgrades::default(),
            ControlInput::default(),
            Nitro { amount: cfg.nitro_capacity, active: false, active_time: 0.0 },
            Shield { amount: 0.0 },
            DriftState::default(),
            SurfaceContact::default(),
            VehicleStats::default(),
            VehicleMods::default(),
            crate::cards::Energy::default(),
            crate::cards::CardStack::default(),
            crate::cards::Cooldowns::default(),
            crate::cards::ActiveEffects::default(),
        ))
        .id();
    cmds.entity(e).insert((
        crate::cards::DrawOffer::default(),
        crate::cards::MicroDecision::default(),
        crate::cards::RaceCardUsage::default(),
        crate::team::Team(team),
        crate::track::TrackProgress::new(0.0),
        RigidBody::Dynamic,
        Collider::capsule_endpoints(
            0.28,
            Vec3::new(-cfg.wheelbase * 0.45, -cfg.com_height, -cfg.track_half),
            Vec3::new(cfg.wheelbase * 0.45, cfg.com_height * 0.6, cfg.track_half),
        ),
        crate::team::vehicle_collision_layers(team, setup.team_rule, setup.mode),
        CollisionEventsEnabled,
        Friction::new(0.3),
        Restitution::new(0.15),
        LinearDamping(0.02),
        AngularDamping(0.05),
        Transform::from_translation(start.0).with_rotation(rot),
        Visibility::default(),
    ));

    // ---- 程序化车模 ----
    let body_mat = mats.add(StandardMaterial {
        base_color: cfg.body_color,
        metallic: 0.75,
        perceptual_roughness: 0.35,
        ..default()
    });
    let carbon = mats.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.05, 0.06),
        metallic: 0.4,
        perceptual_roughness: 0.55,
        ..default()
    });
    let glass = mats.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.06, 0.08),
        metallic: 0.9,
        perceptual_roughness: 0.08,
        ..default()
    });
    let amber_glow = mats.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.05, 0.01),
        emissive: LinearRgba::new(1.0, 0.42, 0.0, 8.0),
        ..default()
    });
    let cyan_glow = mats.add(StandardMaterial {
        base_color: Color::srgb(0.01, 0.05, 0.06),
        emissive: LinearRgba::new(0.0, 0.94, 1.0, 6.0),
        ..default()
    });
    let rubber = mats.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.03, 0.035),
        perceptual_roughness: 0.9,
        ..default()
    });

    let (len, wid, hgt, nose) = match cfg.shape {
        0 => (cfg.wheelbase * 1.55, cfg.track_half * 2.1, 0.52, 0.16), // 拉力楔形
        1 => (cfg.wheelbase * 1.5, cfg.track_half * 2.35, 0.46, 0.12), // GT 宽体
        _ => (cfg.wheelbase * 1.65, cfg.track_half * 1.7, 0.38, 0.10), // 单座
    };
    let body_mesh = meshes.add(wedge_mesh(len, wid, hgt, nose));
    let mut ec = cmds.entity(e);
    ec.insert(MeshMaterial3d::<StandardMaterial>(body_mat));
    ec.insert(Mesh3d(body_mesh));

    // 座舱（有色玻璃）
    cmds.spawn((
        MeshMaterial3d::<StandardMaterial>(glass),
        Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cuboid {
            half_size: Vec3::new(len * 0.14, hgt * 0.42, wid * 0.32),
        }))),
        Transform::from_xyz(len * 0.02, hgt * 0.62, 0.0),
        ChildOf(e),
    ));
    // 碳纤维尾翼 + 端板
    cmds.spawn((
        MeshMaterial3d::<StandardMaterial>(carbon.clone()),
        Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cuboid {
            half_size: Vec3::new(len * 0.10, 0.025, wid * 0.52),
        }))),
        Transform::from_xyz(-len * 0.46, hgt * 0.85, 0.0),
        ChildOf(e),
    ));
    for side in [-1.0, 1.0] {
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(carbon.clone()),
            Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cuboid {
                half_size: Vec3::new(len * 0.09, hgt * 0.22, 0.02),
            }))),
            Transform::from_xyz(-len * 0.46, hgt * 0.62, side * wid * 0.5),
            ChildOf(e),
        ));
        // 外露推杆/液压管线（机械细节）
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(carbon.clone()),
            Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cylinder::new(0.02, wid * 0.35)))),
            Transform::from_xyz(-len * 0.30, hgt * 0.15, side * wid * 0.35)
                .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            ChildOf(e),
        ));
    }
    // 氮气瓶（尾部双瓶，青色冷光）
    for side in [-1.0, 1.0] {
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(cyan_glow.clone()),
            Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cylinder::new(0.06, len * 0.18)))),
            Transform::from_xyz(-len * 0.38, hgt * 0.45, side * wid * 0.22)
                .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
            ChildOf(e),
        ));
    }
    // 车灯条（琥珀前灯 / 尾灯）
    cmds.spawn((
        MeshMaterial3d::<StandardMaterial>(amber_glow.clone()),
        Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cuboid {
            half_size: Vec3::new(0.02, 0.035, wid * 0.34),
        }))),
        Transform::from_xyz(len * 0.49, hgt * 0.28, 0.0),
        ChildOf(e),
    ));
    cmds.spawn((
        MeshMaterial3d::<StandardMaterial>(amber_glow.clone()),
        Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cuboid {
            half_size: Vec3::new(0.02, 0.04, wid * 0.40),
        }))),
        Transform::from_xyz(-len * 0.50, hgt * 0.32, 0.0),
        ChildOf(e),
    ));
    // 侧裙青色遥测线
    for side in [-1.0, 1.0] {
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(cyan_glow.clone()),
            Mesh3d(meshes.add(Mesh::from(bevy::prelude::Cuboid {
                half_size: Vec3::new(len * 0.28, 0.012, 0.015),
            }))),
            Transform::from_xyz(0.0, -hgt * 0.15, side * wid * 0.5),
            ChildOf(e),
        ));
    }

    // 四轮（多辐轮毂视觉：圆柱+中心盘）
    let wheel_mesh = meshes.add(Mesh::from(bevy::prelude::Cylinder::new(cfg.wheel_radius, 0.24)));
    let hub_mesh = meshes.add(Mesh::from(bevy::prelude::Cylinder::new(cfg.wheel_radius * 0.55, 0.25)));
    let wheel_offsets = [
        Vec3::new(cfg.wheelbase * 0.5, -cfg.com_height + cfg.wheel_radius, cfg.track_half),
        Vec3::new(cfg.wheelbase * 0.5, -cfg.com_height + cfg.wheel_radius, -cfg.track_half),
        Vec3::new(-cfg.wheelbase * 0.5, -cfg.com_height + cfg.wheel_radius, cfg.track_half),
        Vec3::new(-cfg.wheelbase * 0.5, -cfg.com_height + cfg.wheel_radius, -cfg.track_half),
    ];
    let mut wheels = [Entity::PLACEHOLDER; 4];
    for (i, off) in wheel_offsets.iter().enumerate() {
        let we = cmds
            .spawn((
                Transform::from_translation(*off)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                Visibility::default(),
                ChildOf(e),
            ))
            .id();
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(rubber.clone()),
            Mesh3d(wheel_mesh.clone()),
            ChildOf(we),
        ));
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(cyan_glow.clone()),
            Mesh3d(hub_mesh.clone()),
            ChildOf(we),
        ));
        wheels[i] = we;
    }
    let mut ec = cmds.entity(e);
    ec.insert(WheelVisuals(wheels));
    e
}

/// 楔形车身网格（低模但轮廓可辨：尖鼻、切面、宽体）
fn wedge_mesh(len: f32, wid: f32, hgt: f32, nose: f32) -> Mesh {
    let (l, w) = (len * 0.5, wid * 0.5);
    // 顶点：底面 4 + 上部切面 6
    let v = [
        Vec3::new(l, -hgt * 0.5, w),   // 0 右下前
        Vec3::new(l, -hgt * 0.5, -w),  // 1 左下前
        Vec3::new(-l, -hgt * 0.5, -w), // 2 左下后
        Vec3::new(-l, -hgt * 0.5, w),  // 3 右下后
        Vec3::new(l * 0.55, hgt * 0.35, w * 0.75), // 4 右上腰
        Vec3::new(l * 0.55, hgt * 0.35, -w * 0.75), // 5 左上腰
        Vec3::new(-l * 0.15, hgt, -w * 0.55), // 6 座舱后左
        Vec3::new(-l * 0.15, hgt, w * 0.55),  // 7 座舱后右
        Vec3::new(-l, hgt * 0.55, w * 0.8),   // 8 右后上
        Vec3::new(-l, hgt * 0.55, -w * 0.8),  // 9 左后上
        Vec3::new(l, -nose, 0.0),             // 10 鼻尖
    ];
    let faces: &[(usize, usize, usize)] = &[
        (10, 4, 5), (10, 0, 4), (10, 5, 1), (0, 1, 2), (0, 2, 3), // 底
        (0, 4, 7), (0, 7, 3), // 右
        (1, 5, 4), (1, 4, 0), // 前上
        (1, 2, 9), (1, 9, 5), // 左
        (3, 7, 8), (3, 8, 2), // 后
        (2, 8, 9), (5, 9, 7), (5, 7, 6), (6, 7, 8), (6, 8, 9), (5, 6, 9), // 顶/座舱
    ];
    let mut positions = Vec::with_capacity(faces.len() * 3);
    let mut normals = Vec::with_capacity(faces.len() * 3);
    for &(a, b, c) in faces {
        let (pa, pb, pc) = (v[a], v[b], v[c]);
        let n = (pb - pa).cross(pc - pa).try_normalize().unwrap_or(Vec3::Y);
        positions.extend_from_slice(&[pa, pb, pc]);
        normals.extend_from_slice(&[n, n, n]);
    }
    let mut mesh = Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh
}

/// 轮子视觉旋转（Update）
pub fn wheel_visual_system(
    time: Res<Time>,
    mut q: Query<(&WheelVisuals, &VehicleStats, &ControlInput, &VehicleConfig, &Transform), With<Vehicle>>,
    mut wheels: Query<&mut Transform, Without<Vehicle>>,
) {
    let dt = time.delta_secs();
    for (wv, stats, ctrl, cfg, _vt) in q.iter() {
        let spin = stats.v_long / cfg.wheel_radius * dt;
        for (i, &we) in wv.0.iter().enumerate() {
            let Ok(mut t) = wheels.get_mut(we) else { continue };
            let front = i < 2;
            let steer = if front { ctrl.steer * 0.5 } else { 0.0 };
            t.rotation = Quat::from_rotation_y(steer) * Quat::from_rotation_z(spin);
        }
    }
}

/// 追尾相机（Update）：主相机跟随指定车辆
pub fn chase_camera_system(
    track: Res<TrackRes>,
    time: Res<Time>,
    mut cams: Query<(&mut Transform, &crate::game::Follows), With<Camera3d>>,
    vehicles: Query<(&GlobalTransform, &VehicleStats)>,
) {
    let dt: f32 = time.delta_secs().min(1.0 / 30.0);
    let _ = &track;
    for (mut ct, follow) in cams.iter_mut() {
        let Ok((vt, stats)) = vehicles.get(follow.0) else { continue };
        let p = vt.translation();
        let up = vt.up();
        let back = -vt.right(); // 车辆 +X 为前 → 相机在 -X 后方
        let want = p + back * 7.5 + up * 2.6;
        let look = p + back * -6.0 + up * 0.6;
        let k: f32 = 1.0 - (-12.0f32 * dt).exp();
        ct.translation = ct.translation.lerp(want, k);
        *ct = ct.clone().looking_at(look, up.max(Vec3::Y * 0.5));
        // 动态模糊强度由 render_tier 系统读取 stats.speed 设置
        let _ = stats;
    }
}
