//! 赛道：样条采样、曲率预计算与平滑、路面分区、检查点、程序化网格与护栏。
use avian3d::prelude::*;
use bevy::prelude::*;
use serde::Deserialize;

/// 路面类型（μ 为基准附着系数，天气再乘系数）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum SurfaceType {
    Asphalt,
    Concrete,
    Gravel,
    WetAsphalt,
    Ice,
}

impl SurfaceType {
    pub fn base_mu(self) -> f32 {
        match self {
            SurfaceType::Asphalt => 0.85,
            SurfaceType::Concrete => 0.80,
            SurfaceType::Gravel => 0.55,
            SurfaceType::WetAsphalt => 0.65,
            SurfaceType::Ice => 0.15,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SurfaceType::Asphalt => "沥青",
            SurfaceType::Concrete => "混凝土",
            SurfaceType::Gravel => "砂石",
            SurfaceType::WetAsphalt => "湿沥青",
            SurfaceType::Ice => "冰面",
        }
    }
}

/// 路面分区（RON 资产）：按归一化圈长 [from,to) 指定路面
#[derive(Debug, Clone, Deserialize)]
pub struct SurfaceRange {
    pub from: f32,
    pub to: f32,
    pub surface: SurfaceType,
}

/// 闭环赛道定义：控制点（Catmull-Rom 闭合样条）保证首尾相接
#[derive(Debug, Clone, Deserialize)]
pub struct TrackDef {
    pub name: String,
    pub width: f32,
    pub laps: u32,
    /// 每圈检查点数量（同时用于选卡赛段划分）
    pub checkpoints: u32,
    /// 闭合控制点（水平顺序，Y 为海拔）
    pub points: Vec<[f32; 3]>,
    /// 路面分区（归一化 0..1）
    pub surfaces: Vec<SurfaceRange>,
    /// 默认路面
    pub default_surface: SurfaceType,
}

#[derive(Debug, Clone, Copy)]
pub struct TrackSample {
    pub pos: Vec3,
    /// 行进方向（单位向量，含坡度）
    pub tangent: Vec3,
    /// 水平面法向（指向赛道左侧）
    pub left: Vec3,
    /// 曲率 κ（1/m），带符号
    pub curvature: f32,
    pub mu: f32,
    pub surface: SurfaceType,
    /// 弧长参数 s
    pub s: f32,
}

/// 运行时赛道资源
pub struct Track {
    pub samples: Vec<TrackSample>,
    pub ds: f32,
    pub length: f32,
    pub width: f32,
    pub laps: u32,
    pub name: String,
    /// 检查点弧长（每圈）
    pub checkpoint_s: Vec<f32>,
}

impl Track {
    pub fn sample_s(&self, mut s: f32) -> TrackSample {
        s = s.rem_euclid(self.length);
        let i = ((s / self.ds) as usize).min(self.samples.len() - 1);
        self.samples[i]
    }

    /// 用粗网格加速的最近弧长查询（水平投影）
    pub fn nearest_s(&self, grid: &TrackGrid, pos: Vec3, hint_s: Option<f32>) -> f32 {
        if let Some(h) = hint_s {
            // 局部搜索：h ± 60m
            let n = self.samples.len();
            let start = ((h - 60.0) / self.ds).floor() as isize;
            let end = ((h + 60.0) / self.ds).ceil() as isize;
            let mut best = f32::MAX;
            let mut best_s = h;
            let mut k = start;
            while k <= end {
                let idx = k.rem_euclid(n as isize) as usize;
                let sm = &self.samples[idx];
                let dx = sm.pos.x - pos.x;
                let dz = sm.pos.z - pos.z;
                let d = dx * dx + dz * dz;
                if d < best {
                    best = d;
                    best_s = sm.s;
                }
                k += 1;
            }
            return best_s;
        }
        grid.nearest(self, pos)
    }

    /// 查询某水平坐标处的地面信息（用于悬挂）。返回 (高度, 法向, μ, 路面, s)
    pub fn ground_at(&self, grid: &TrackGrid, pos: Vec3, hint_s: Option<f32>) -> Option<(f32, Vec3, f32, SurfaceType, f32)> {
        let s = self.nearest_s(grid, pos, hint_s);
        let sm = self.sample_s(s);
        let lateral = (sm.left.dot(pos - sm.pos)).abs();
        if lateral > self.width * 0.5 + 1.5 {
            return None; // 已冲出赛道
        }
        // 用切线与上方向构造地面法向（含坡度）
        let up = Vec3::Y;
        let n = sm.tangent.cross(sm.left).try_normalize().unwrap_or(up);
        let n = if n.dot(up) < 0.0 { -n } else { n };
        // 沿法向插值高度
        let y = sm.pos.y + (lateral.min(self.width * 0.5)) * 0.0; // 平面赛道横向无超高
        Some((y, n, sm.mu, sm.surface, sm.s))
    }
}

/// 空间哈希网格，供全局最近查询（出生/复位等无 hint 场景）
pub struct TrackGrid {
    pub cell: f32,
    pub buckets: std::collections::HashMap<(i32, i32), Vec<usize>>,
}

impl TrackGrid {
    pub fn build(track: &Track) -> Self {
        let cell = 20.0;
        let mut buckets: std::collections::HashMap<(i32, i32), Vec<usize>> = Default::default();
        for (i, sm) in track.samples.iter().enumerate() {
            if i % 4 != 0 {
                continue; // 每 4 个采样入格
            }
            let key = ((sm.pos.x / cell).floor() as i32, (sm.pos.z / cell).floor() as i32);
            buckets.entry(key).or_default().push(i);
        }
        Self { cell, buckets }
    }

    pub fn nearest(&self, track: &Track, pos: Vec3) -> f32 {
        let cx = (pos.x / self.cell).floor() as i32;
        let cz = (pos.z / self.cell).floor() as i32;
        let mut best = f32::MAX;
        let mut best_s = 0.0;
        for dx in -2..=2 {
            for dz in -2..=2 {
                if let Some(v) = self.buckets.get(&(cx + dx, cz + dz)) {
                    for &i in v {
                        let sm = &track.samples[i];
                        let d = sm.pos.distance_squared(pos);
                        if d < best {
                            best = d;
                            best_s = sm.s;
                        }
                    }
                }
            }
        }
        best_s
    }
}

/// 车辆赛道进度
#[derive(Component)]
pub struct TrackProgress {
    pub s: f32,
    pub lap: u32,
    pub next_cp: usize,
    pub last_safe: (Vec3, f32),
    pub finished: bool,
    pub finish_time: f32,
    pub lap_times: Vec<f32>,
    pub lap_start: f32,
}

impl TrackProgress {
    pub fn new(start_s: f32) -> Self {
        Self {
            s: start_s,
            lap: 0,
            next_cp: 1,
            last_safe: (Vec3::ZERO, start_s),
            finished: false,
            finish_time: 0.0,
            lap_times: Vec::new(),
            lap_start: 0.0,
        }
    }
}

/// 选卡赛段完成事件（每圈分为 checkpoints 段）
#[derive(Message, Debug)]
pub struct SegmentCompleted {
    pub vehicle: Entity,
    pub segment: usize,
    pub lap: u32,
}

#[derive(Message, Debug)]
pub struct LapCompleted {
    pub vehicle: Entity,
    pub lap: u32,
    pub lap_time: f32,
}

pub struct TrackPlugin;

impl Plugin for TrackPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<SegmentCompleted>().add_message::<LapCompleted>();
    }
}

/// 从 TrackDef 生成闭环采样赛道（Catmull-Rom，均匀弧长采样）
pub fn build_track(def: &TrackDef) -> (Track, TrackGrid) {
    let pts: Vec<Vec3> = def.points.iter().map(|p| Vec3::new(p[0], p[1], p[2])).collect();
    let n = pts.len();
    assert!(n >= 6, "闭环至少需要 6 个控制点");
    let ds = 1.0f32;

    // 1) 密集采样（细分控制段），Catmull-Rom 闭合
    let mut raw: Vec<Vec3> = Vec::new();
    let sub = 40usize; // 每控制段细分点数
    for i in 0..n {
        let p0 = pts[(i + n - 1) % n];
        let p1 = pts[i];
        let p2 = pts[(i + 1) % n];
        let p3 = pts[(i + 2) % n];
        for j in 0..sub {
            let t = j as f32 / sub as f32;
            raw.push(catmull_rom(p0, p1, p2, p3, t));
        }
    }

    // 2) 重采样为均匀弧长 ds（闭合回绕）
    let total_raw = raw.len();
    let seg_len = |i: usize| (raw[(i + 1) % total_raw] - raw[i]).length();
    let total_len: f32 = (0..total_raw).map(seg_len).sum();
    let n_samples = (total_len / ds) as usize;
    let mut samples: Vec<TrackSample> = Vec::with_capacity(n_samples);
    let mut acc = 0.0f32;
    let mut i = 0usize;
    for k in 0..n_samples {
        let target = k as f32 * ds;
        let mut sl = seg_len(i);
        while acc + sl < target && i + 1 < total_raw {
            acc += sl;
            i += 1;
            sl = seg_len(i);
        }
        let local = if sl > 1e-6 { ((target - acc) / sl).clamp(0.0, 1.0) } else { 0.0 };
        let p = raw[i].lerp(raw[(i + 1) % total_raw], local);
        samples.push(TrackSample {
            pos: p,
            tangent: Vec3::X,
            left: Vec3::Z,
            curvature: 0.0,
            mu: def.default_surface.base_mu(),
            surface: def.default_surface,
            s: target,
        });
    }
    let length = n_samples as f32 * ds;
    let nsm = samples.len();

    // 3) 切线/法向
    for i in 0..nsm {
        let a = samples[i.max(1) - 1].pos;
        let b = samples[(i + 1) % nsm].pos;
        let t = (b - a).try_normalize().unwrap_or(Vec3::X);
        samples[i].tangent = t;
        samples[i].left = Vec3::new(-t.z, 0.0, t.x);
    }

    // 4) 曲率（相邻切线夹角 / ds）+ 移动平均平滑（发卡弯防自交隐形墙）
    let mut curv = vec![0.0f32; nsm];
    for i in 0..nsm {
        let t0 = samples[i].tangent;
        let t1 = samples[(i + 1) % nsm].tangent;
        let dot = t0.dot(t1).clamp(-1.0, 1.0);
        let cross = t0.cross(t1).y;
        curv[i] = cross.signum() * dot.acos() / ds;
    }
    let win = 15usize;
    for i in 0..nsm {
        let mut sum = 0.0;
        let mut cnt = 0i32;
        for k in -(win as i32)..=(win as i32) {
            let j = (i as i32 + k).rem_euclid(nsm as i32) as usize;
            sum += curv[j];
            cnt += 1;
        }
        samples[i].curvature = sum / cnt as f32;
    }

    // 5) 路面分区（按归一化 s）
    for sm in samples.iter_mut() {
        let u = sm.s / length.max(1.0);
        let mut surf = def.default_surface;
        for r in &def.surfaces {
            if u >= r.from && u < r.to {
                surf = r.surface;
                break;
            }
        }
        sm.surface = surf;
        sm.mu = surf.base_mu();
    }

    let mut checkpoint_s = Vec::new();
    for c in 0..def.checkpoints {
        checkpoint_s.push(length * c as f32 / def.checkpoints as f32);
    }
    let track = Track {
        samples,
        ds,
        length,
        width: def.width,
        laps: def.laps,
        name: def.name.clone(),
        checkpoint_s,
    };
    let grid = TrackGrid::build(&track);
    (track, grid)
}

fn catmull_rom(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// 生成赛道视觉网格 + 护栏碰撞体 + 引导灯带
pub fn spawn_track_geometry(
    world: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    track: &Track,
    tier: crate::render_tier::RenderTier,
) {
    // --- 路面网格 ---
    let n = track.samples.len();
    let mut positions = Vec::with_capacity(n * 2);
    let mut normals = Vec::with_capacity(n * 2);
    let mut uvs = Vec::with_capacity(n * 2);
    let mut indices: Vec<u32> = Vec::with_capacity((n - 1) * 6);
    let hw = track.width * 0.5;
    for (i, sm) in track.samples.iter().enumerate() {
        let l = sm.pos + sm.left * hw;
        let r = sm.pos - sm.left * hw;
        positions.push(l);
        positions.push(r);
        normals.push(sm.tangent.cross(sm.left).try_normalize().unwrap_or(Vec3::Y));
        normals.push(sm.tangent.cross(sm.left).try_normalize().unwrap_or(Vec3::Y));
        uvs.push(Vec2::new(0.0, i as f32 * 0.1));
        uvs.push(Vec2::new(1.0, i as f32 * 0.1));
        if i + 1 < n {
            let b = i as u32 * 2;
            indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
        }
    }
    let mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    let mut mesh = mesh;
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(bevy::mesh::Indices::U32(indices));
    let mesh_handle = meshes.add(mesh);
    let road_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.09, 0.10, 0.12), // 钛碳黑沥青
        perceptual_roughness: 0.55,
        reflectance: 0.35,
        ..default()
    });
    world.spawn((
        MeshMaterial3d::<StandardMaterial>(road_mat),
        Mesh3d(mesh_handle),
        Name::new("Road"),
    ));

    // --- 护栏：每 ~24m 一段静态碰撞体 ---
    let seg = 24usize;
    let step = (seg as f32 * track.ds) as usize;
    let mut i = 0;
    while i + step < n {
        let a = &track.samples[i];
        let b = &track.samples[i + step];
        let mid = (a.pos + b.pos) * 0.5;
        let dir = (b.pos - a.pos);
        let len = dir.length() * 0.5 + 0.5;
        let yaw = dir.z.atan2(dir.x);
        let rot = Quat::from_rotation_y(-yaw + std::f32::consts::FRAC_PI_2);
        for side in [1.0, -1.0] {
            let off = a.left * (hw + 0.6) * side;
            world.spawn((
                RigidBody::Static,
                Collider::cuboid(0.4, 1.2, len),
                CollisionLayers::from_bits(
                    crate::team::Layer::WALL,
                    crate::team::Layer::VEHICLES,
                ),
                Friction::new(0.1),
                Restitution::new(0.25),
                Transform::from_translation(mid + off + Vec3::Y * 0.6).with_rotation(rot),
                Visibility::default(),
            ));
        }
        i += step;
    }

    // --- 引导灯带：琥珀/青低强度，仅边界点缀（不过度原则），按画质分级密度 ---
    let light_every = match tier.0 {
        crate::render_tier::Tier::Low => 60usize,
        crate::render_tier::Tier::Medium => 36,
        crate::render_tier::Tier::High => 24,
    };
    let amber = mats.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.06, 0.02),
        emissive: LinearRgba::new(1.0, 0.42, 0.0, 6.0),
        ..default()
    });
    let cyan = mats.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.08, 0.1),
        emissive: LinearRgba::new(0.0, 0.94, 1.0, 5.0),
        ..default()
    });
    let post = meshes.add(Mesh::from(bevy::prelude::Cylinder::new(0.09, 0.5)));
    let mut k = 0;
    for i in (0..n).step_by(light_every) {
        let sm = &track.samples[i];
        for side in [1.0, -1.0] {
            let mat = if (k / 2) % 2 == 0 { amber.clone() } else { cyan.clone() };
            world.spawn((
                MeshMaterial3d::<StandardMaterial>(mat),
                Mesh3d(post.clone()),
                Transform::from_translation(sm.pos + sm.left * (hw + 1.0) * side + Vec3::Y * 0.25),
                Visibility::default(),
            ));
            k += 1;
        }
    }

    // --- 检查点门（可视化细线框） ---
    let gate_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.10, 0.12),
        emissive: LinearRgba::new(0.0, 0.94, 1.0, 2.0),
        ..default()
    });
    let gate_mesh = meshes.add(Mesh::from(bevy::prelude::Cuboid {
        half_size: Vec3::new(hw, 0.06, 0.06),
    }));
    for &cs in &track.checkpoint_s {
        let sm = track.sample_s(cs);
        let yaw = sm.tangent.z.atan2(sm.tangent.x);
        world.spawn((
            MeshMaterial3d::<StandardMaterial>(gate_mat.clone()),
            Mesh3d(gate_mesh.clone()),
            Transform::from_translation(sm.pos + Vec3::Y * 2.2).with_rotation(Quat::from_rotation_y(-yaw + std::f32::consts::FRAC_PI_2)),
        ));
    }
}

/// 进度推进系统：投影弧长、检查点顺序判定、圈数、赛段事件（FixedUpdate）
pub fn progress_system(
    res: Res<TrackRes>,
    time: Res<Time>,
    mut seg_events: MessageWriter<SegmentCompleted>,
    mut lap_events: MessageWriter<LapCompleted>,
    mut q: Query<(Entity, &GlobalTransform, &mut TrackProgress), With<crate::vehicle::Vehicle>>,
) {
    let (track, grid) = (&res.0, &res.1);
    let now = time.elapsed_secs();
    let ncp = track.checkpoint_s.len();
    for (e, gt, mut prog) in q.iter_mut() {
        if prog.finished {
            continue;
        }
        let pos = gt.translation();
        let prev_s = prog.s;
        let ns = track.nearest_s(grid, pos, Some(prev_s));
        let near = track.sample_s(ns);
        // 守卫：车辆须真的靠近该采样（防止发卡弯两侧误跳 s）
        if pos.distance_squared(near.pos) > (track.width * 2.2).powi(2) {
            continue;
        }
        // 只允许前进方向推进，防止倒转刷段
        let delta = (ns - prev_s).rem_euclid(track.length);
        if delta < track.length * 0.5 && delta < 40.0 {
            prog.s = ns;
            let near = track.sample_s(ns);
            if pos.distance_squared(near.pos) < track.width * track.width {
                prog.last_safe = (near.pos + Vec3::Y * 1.2, ns);
            }
            // 赛段完成：顺序跨过检查点弧长
            while prog.next_cp < ncp && prog.s >= track.checkpoint_s[prog.next_cp] {
                seg_events.write(SegmentCompleted { vehicle: e, segment: prog.next_cp, lap: prog.lap });
                prog.next_cp += 1;
            }
            // 过线（s 回绕）= 完成一圈
            if ns < prev_s && delta > track.length * 0.5 {
                let lap_time = now - prog.lap_start;
                prog.lap_start = now;
                prog.lap_times.push(lap_time);
                prog.lap += 1;
                prog.next_cp = 1;
                lap_events.write(LapCompleted { vehicle: e, lap: prog.lap, lap_time });
                if prog.lap >= track.laps {
                    prog.finished = true;
                    prog.finish_time = now;
                }
            }
        }
    }
}

/// 赛道资源包装（Track + Grid 一起存放）
#[derive(Resource)]
pub struct TrackRes(pub Track, pub TrackGrid);

/// 微决策选项动态生成（由当前赛道/车辆状态驱动，非固定题库）
pub struct MicroDecisionGen;

impl MicroDecisionGen {
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        kind: crate::cards::MicroKind,
        track: &Track,
        s: f32,
        speed: f32,
        mu: f32,
        weather_now: &'static str,
        weather_next: &'static str,
        rng: &mut crate::cards::Rng,
    ) -> (Vec<String>, usize) {
        use crate::cards::MicroKind as K;
        let sm = track.sample_s(s);
        let mut opts: Vec<String> = Vec::with_capacity(3);
        let correct: usize;
        match kind {
            K::SurfaceMu => {
                let v = sm.mu;
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let vals = [v, (v + 0.15).min(0.95), (v - 0.2).max(0.1)];
                let mut perm: Vec<f32> = vals.to_vec();
                perm.swap(0, correct);
                opts = perm.iter().map(|x| format!("μ={:.2}", x)).collect();
                let _ = (v, mu);
            }
            K::CurveRadius => {
                // 找下一个有效弯道半径
                let mut r = 0.0f32;
                for k in 0..200 {
                    let s2 = track.sample_s(s + k as f32 * track.ds * 2.0);
                    if s2.curvature.abs() > 0.004 {
                        r = 1.0 / s2.curvature.abs();
                        break;
                    }
                }
                if r <= 0.0 {
                    r = 80.0;
                }
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let vals = [r, r * 1.6, r * 0.55];
                let mut perm: Vec<f32> = vals.to_vec();
                perm.swap(0, correct);
                opts = perm.iter().map(|x| format!("R≈{:.0}m", x)).collect();
            }
            K::BrakingDist => {
                // d = v² / (2μg)
                let d = speed * speed / (2.0 * mu.max(0.2) * 9.81);
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let vals = [d, d * 1.5, d * 0.6];
                let mut perm: Vec<f32> = vals.to_vec();
                perm.swap(0, correct);
                opts = perm.iter().map(|x| format!("{:.0}m", x)).collect();
            }
            K::SurfaceType => {
                let right = sm.surface.label();
                let pool = ["沥青", "混凝土", "砂石", "湿沥青", "冰面"];
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let mut others: Vec<&str> = pool.iter().copied().filter(|x| *x != right).collect();
                for _ in 0..2 {
                    let i = (crate::cards::next_u64(rng) % others.len() as u64) as usize;
                    opts.push(others.remove(i).to_string());
                }
                opts.insert(correct, right.to_string());
            }
            K::WindDir => {
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let right = weather_now; // 当前风向由天气系统给出标签
                let pool = ["顺风", "逆风", "左侧风", "右侧风"];
                let mut others: Vec<&str> = pool.iter().copied().filter(|x| *x != right).collect();
                for _ in 0..2 {
                    let i = (crate::cards::next_u64(rng) % others.len() as u64) as usize;
                    opts.push(others.remove(i).to_string());
                }
                opts.insert(correct, right.to_string());
            }
            K::NextWeather => {
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let pool = ["干燥", "湿润", "小雨", "大雨"];
                let mut others: Vec<&str> = pool.iter().copied().filter(|x| *x != weather_next).collect();
                for _ in 0..2 {
                    let i = (crate::cards::next_u64(rng) % others.len() as u64) as usize;
                    opts.push(others.remove(i).to_string());
                }
                opts.insert(correct, weather_next.to_string());
            }
            K::LookaheadPoint | K::ApexAngle => {
                // 前瞻点/切入角：正确项 = 按曲率计算的最佳值
                let best = if sm.curvature.abs() > 0.002 { 25.0 } else { 60.0 };
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let vals = [best, best * 1.7, best * 0.5];
                let mut perm: Vec<f32> = vals.to_vec();
                perm.swap(0, correct);
                opts = perm.iter().map(|x| format!("{:.0}m 处", x)).collect();
            }
            K::TurnProb => {
                let next = track.sample_s(s + 80.0);
                let right = if next.curvature > 0.003 {
                    "左转"
                } else if next.curvature < -0.003 {
                    "右转"
                } else {
                    "直行"
                };
                correct = (crate::cards::next_u64(rng) % 3) as usize;
                let pool = ["左转", "右转", "直行"];
                let mut others: Vec<&str> = pool.iter().copied().filter(|x| *x != right).collect();
                for _ in 0..2 {
                    let i = (crate::cards::next_u64(rng) % others.len() as u64) as usize;
                    opts.push(others.remove(i).to_string());
                }
                opts.insert(correct, right.to_string());
            }
        }
        (opts, correct)
    }
}
