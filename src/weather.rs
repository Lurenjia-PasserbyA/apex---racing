//! 天气：干/湿/小雨/大雨状态机、路面 μ 插值、粒子雨、雾与动态模糊强度。
use bevy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Dry,
    Wet,
    Drizzle,
    Downpour,
}

impl WeatherKind {
    pub fn mu_mult(self) -> f32 {
        match self {
            WeatherKind::Dry => 1.0,
            WeatherKind::Wet => 0.88,
            WeatherKind::Drizzle => 0.78,
            WeatherKind::Downpour => 0.62,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            WeatherKind::Dry => "干燥",
            WeatherKind::Wet => "湿润",
            WeatherKind::Drizzle => "小雨",
            WeatherKind::Downpour => "大雨",
        }
    }
    pub fn visibility(self) -> f32 {
        match self {
            WeatherKind::Dry => 1.0,
            WeatherKind::Wet => 0.9,
            WeatherKind::Drizzle => 0.75,
            WeatherKind::Downpour => 0.55,
        }
    }
    pub fn rain_count(self) -> usize {
        match self {
            WeatherKind::Dry => 0,
            WeatherKind::Wet => 0,
            WeatherKind::Drizzle => 400,
            WeatherKind::Downpour => 900,
        }
    }
}

#[derive(Resource)]
pub struct WeatherRes {
    pub current: WeatherKind,
    pub target: WeatherKind,
    pub mu_mult: f32,
    pub visibility: f32,
    pub next_change: f32,
    pub cycle: Vec<WeatherKind>,
    pub cycle_idx: usize,
    pub wind_dir: Vec3,
    pub wind_speed: f32,
    pub locked_until: f32,
}

impl Default for WeatherRes {
    fn default() -> Self {
        Self {
            current: WeatherKind::Dry,
            target: WeatherKind::Dry,
            mu_mult: 1.0,
            visibility: 1.0,
            next_change: 30.0,
            cycle: vec![WeatherKind::Dry, WeatherKind::Drizzle, WeatherKind::Wet, WeatherKind::Downpour],
            cycle_idx: 0,
            wind_dir: Vec3::X,
            wind_speed: 3.0,
            locked_until: 0.0,
        }
    }
}

impl WeatherRes {
    pub fn wind_label(&self) -> &'static str {
        "顺风" // 原型：风场沿行进方向近似（G05 判定用风速符号）
    }
    pub fn next_label(&self) -> &'static str {
        self.cycle[(self.cycle_idx + 1) % self.cycle.len()].label()
    }
}

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WeatherRes>()
            .add_systems(FixedUpdate, weather_tick)
            .add_systems(Update, (weather_switch, sync_rain_particles, apply_fog).chain());
    }
}

/// 状态机切换（每 next_change 秒推进一个阶段；X04 天气锚定冻结）
fn weather_switch(mut w: ResMut<WeatherRes>, time: Res<Time>, q: Query<&crate::cards::VehicleMods, With<crate::vehicle::Vehicle>>) {
    let now = time.elapsed_secs();
    let locked = q.iter().any(|m| m.weather_lock);
    if locked || now < w.locked_until {
        return;
    }
    if now > w.next_change {
        w.cycle_idx = (w.cycle_idx + 1) % w.cycle.len();
        w.target = w.cycle[w.cycle_idx];
        w.next_change = now + 25.0 + 15.0 * (w.cycle_idx as f32 * 7.13).fract();
        info!("天气切换 → {}", w.target.label());
    }
}

/// μ / 能见度平滑插值（FixedUpdate）
fn weather_tick(mut w: ResMut<WeatherRes>, time: Res<Time>) {
    let dt = time.delta_secs();
    let t_mu = w.target.mu_mult();
    w.mu_mult += (t_mu - w.mu_mult) * (dt * 0.5).min(1.0);
    let t_v = w.target.visibility();
    w.visibility += (t_v - w.visibility) * (dt * 0.3).min(1.0);
    if w.mu_mult > t_mu - 0.01 {
        w.current = w.target;
    }
}

/// 雾（按天气与画质分级）
fn apply_fog(
    w: Res<WeatherRes>,
    tier: Res<crate::render_tier::RenderTier>,
    mut cams: Query<&mut bevy::pbr::DistanceFog, With<Camera3d>>,
) {
    let density = match tier.0 {
        crate::render_tier::Tier::Low => 0.0,
        crate::render_tier::Tier::Medium => (1.0 - w.visibility) * 0.012,
        crate::render_tier::Tier::High => (1.0 - w.visibility) * 0.02,
    };
    for mut fog in cams.iter_mut() {
        fog.color = Color::srgb(0.04, 0.06, 0.08);
        fog.falloff = bevy::pbr::FogFalloff::Exponential { density: density.max(1e-6f32) };
    }
}

/// 雨粒子（简单实体池，按画质与天气数量）
#[derive(Component)]
pub struct RainDrop;

fn sync_rain_particles(
    w: Res<WeatherRes>,
    tier: Res<crate::render_tier::RenderTier>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cmds: Commands,
    mut q: Query<&mut Transform, With<RainDrop>>,
    time: Res<Time>,
) {
    let want = match tier.0 {
        crate::render_tier::Tier::Low => (w.target.rain_count() / 3).min(120),
        crate::render_tier::Tier::Medium => w.target.rain_count() / 2,
        crate::render_tier::Tier::High => w.target.rain_count(),
    };
    let have = q.iter_mut().count();
    if have < want {
        let mat = pool_mat(&mut mats);
        let drop = drop_mesh(&mut meshes);
        for _ in have..want {
            cmds.spawn((
                RainDrop,
                MeshMaterial3d::<StandardMaterial>(mat.clone()),
                Mesh3d(drop.clone()),
                Visibility::default(),
                Transform::from_xyz(
                    (fastrand() - 0.5) * 60.0,
                    6.0 + fastrand() * 10.0,
                    (fastrand() - 0.5) * 60.0,
                )
                .with_scale(Vec3::splat(0.02 + fastrand() * 0.02)),
            ));
        }
    } else if have > want {
        // 多余粒子降为不可见（复用而非删除，避免频繁 spawn 开销）
        let mut n = have - want;
        for mut t in q.iter_mut() {
            if n == 0 {
                break;
            }
            t.translation.y = -50.0; // 藏到地下
            n -= 1;
        }
    }
    // 下落 + 回收（围绕相机区域循环）
    let dt = time.delta_secs();
    let speed = 28.0 + w.visibility * 10.0;
    for mut t in q.iter_mut() {
        t.translation.y -= speed * dt;
        if t.translation.y < -1.0 {
            t.translation.y = 12.0 + fastrand() * 6.0;
            t.translation.x = (fastrand() - 0.5) * 60.0;
            t.translation.z = (fastrand() - 0.5) * 60.0;
        }
    }

}

fn pool_mat(mats: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: Color::srgba(0.6, 0.8, 1.0, 0.35),
        emissive: LinearRgba::new(0.1, 0.3, 0.4, 1.2),
        ..default()
    })
}

fn drop_mesh(meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
    meshes.add(Mesh::from(bevy::prelude::Cuboid {
        half_size: Vec3::new(0.02, 0.4, 0.02),
    }))
}

/// 简易伪随机（无外部依赖）
fn fastrand() -> f32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static S: AtomicU64 = AtomicU64::new(0x243F6A8885A308D3);
    let mut x = S.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    S.store(x, Ordering::Relaxed);
    ((x >> 40) as f32) / (1u64 << 24) as f32
}
