//! 《弯心》Bevy 0.20 原型 — App 组装、状态机、调度。
//! 运行：cargo run --release（项目根目录）
//! 参数：--tier low|medium|high  --headless [秒]  --auto（AI 代驾玩家车，用于无头验证）
mod ai;
mod audio;
mod cards;
mod hud;
mod net;
mod render_tier;
mod team;
mod track;
mod vehicle;
mod weather;

use avian3d::prelude::*;
use bevy::prelude::*;

pub mod game {
    use super::*;

    #[derive(States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
    pub enum AppState {
        #[default]
        Menu,
        Select,
        Racing,
        Result,
    }

    /// 相机跟随的车辆
    #[derive(Component)]
    pub struct Follows(pub Entity);

    /// 学科点数（赛前升级货币）
    #[derive(Resource)]
    pub struct SubjectPoints {
        pub points: u32,
        pub up: vehicle::Upgrades,
    }

    impl Default for SubjectPoints {
        fn default() -> Self {
            Self { points: 30, up: vehicle::Upgrades::default() }
        }
    }

    #[derive(Resource, Default)]
    pub struct ResultShown(pub bool);

    pub fn in_menu(s: Res<State<AppState>>) -> bool {
        *s.get() == AppState::Menu
    }
    pub fn in_select(s: Res<State<AppState>>) -> bool {
        *s.get() == AppState::Select
    }
    pub fn in_race_active(s: Res<State<AppState>>) -> bool {
        *s.get() == AppState::Racing
    }
    pub fn in_result(s: Res<State<AppState>>) -> bool {
        *s.get() == AppState::Result
    }
}

/// 比赛实体根标记（退场统一清理）
#[derive(Component)]
pub struct RaceRoot;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let tier = args
        .iter()
        .position(|a| a == "--tier")
        .and_then(|i| args.get(i + 1))
        .map(|s| render_tier::RenderTier::parse(s))
        .unwrap_or_default();
    let headless = args.iter().position(|a| a == "--headless").map(|i| {
        args.get(i + 1)
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(30.0)
    });
    let auto = args.iter().any(|a| a == "--auto");

    let mut app = App::new();
    app.insert_resource(tier);

    if let Some(secs) = headless {
        // 无头验证：仅逻辑插件，跑 N 秒并输出结算
        app.add_plugins(MinimalPlugins)
            .add_plugins((
                bevy::input::InputPlugin,
                bevy::asset::AssetPlugin::default(),
                bevy::mesh::MeshPlugin::default(),
                CorePlugin,
                PhysicsPlugins::default(),
                ai::AiPlugin,
                cards::CardPlugin,
                team::TeamPlugin,
                vehicle::VehiclePlugin,
                track::TrackPlugin,
                weather::WeatherPlugin,
            ));
        app.insert_resource(game::SubjectPoints::default());
        // 无头模式无 PbrPlugin，但生成逻辑需要资产容器资源
        app.insert_resource(Assets::<StandardMaterial>::default());
        app.insert_resource(Assets::<Mesh>::default());
        app.add_systems(Startup, move |mut setup: ResMut<team::RaceSetup>| {
            setup.tier = tier;
            if auto {
                setup.mode = team::RaceModeKind::VsAi;
            }
        });
        app.insert_resource(HeadlessSecs(secs));
        app.add_systems(OnEnter(game::AppState::Racing), (start_race_headless, spawn_track_geometry_bridge).chain());
        app.add_systems(Update, headless_exit);
        app.add_systems(Update, report_standings.run_if(move |t: Res<Time>| t.elapsed_secs() > secs - 0.5));
        app.add_systems(Startup, |mut next: ResMut<NextState<game::AppState>>| {
            next.set(game::AppState::Racing);
        });
    } else {
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "弯心 APEX — 学科融合技能赛车".into(),
                        resolution: bevy::window::WindowResolution::new(1600, 900),
                        present_mode: bevy::window::PresentMode::AutoVsync,
                        ..default()
                    }),
                    ..default()
                })
                .set(bevy::log::LogPlugin {
                    level: bevy::log::Level::INFO,
                    filter: "warn,apex=info,bevy_render=info".to_string(),
                    ..default()
                }),
        );
        app.add_plugins((
            CorePlugin,
            PhysicsPlugins::default(),
            ai::AiPlugin,
            cards::CardPlugin,
            team::TeamPlugin,
            vehicle::VehiclePlugin,
            track::TrackPlugin,
            weather::WeatherPlugin,
            render_tier::RenderTierPlugin,
            hud::HudPlugin,
            audio::AudioPlugin,
            net::NetPlugin,
        ));
        app.init_resource::<game::SubjectPoints>();
        app.add_systems(
            OnEnter(game::AppState::Racing),
            (start_race, spawn_environment, spawn_track_geometry_bridge).chain(),
        );
        app.add_systems(OnExit(game::AppState::Racing), cleanup_race);
        app.add_systems(Update, race_end_check.run_if(game::in_race_active));
        app.add_systems(Update, render_tier::motion_blur_system.run_if(game::in_race_active));
        app.add_systems(Update, vehicle::chase_camera_system.run_if(game::in_race_active));
        app.add_systems(Update, vehicle::wheel_visual_system.run_if(game::in_race_active));
    }
    app.run();
}

/// 公共调度：FixedUpdate 120Hz，渲染在 Update，物理禁止用帧时间积分
fn common_systems(app: &mut App) {
    app.insert_resource(Time::<Fixed>::from_hz(120.0));
    app.add_systems(
        FixedUpdate,
        (
            cards::sync_mods_system,
            vehicle::vehicle_physics_system,
            vehicle::nitro_trigger_system,
            vehicle::speed_recovery_system,
            vehicle::respawn_system,
            track::progress_system,
            team::relay_gate_system,
        )
            .chain()
            .run_if(game::in_race_active),
    );
}

pub struct CorePlugin;
impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy::state::app::StatesPlugin);
        app.init_state::<game::AppState>();
        common_systems(app);
    }
}

/// 环境（灯光/天/远景巨构），赛博朋克+机械、不过度
fn spawn_environment(
    mut cmds: Commands,
    tier: Res<render_tier::RenderTier>,
    track: Res<track::TrackRes>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let root = cmds.spawn(RaceRoot).id();
    let _root_marker = ();
    // 主光（冷青洗墙方向的月光近似）
    let mut light = DirectionalLight {
        illuminance: 2200.0,
        color: Color::srgb(0.55, 0.75, 0.9),
        ..default()
    };
    render_tier::apply_tier_to_light(*tier, &mut light);
    cmds.spawn((
        light,
        Transform::from_rotation(Quat::from_rotation_y(-0.6) * Quat::from_rotation_x(-0.8)),
        Name::new("Moon"),
        ChildOf(root),
    ));
    // 琥珀补光（起点龙门）
    cmds.spawn((
        PointLight {
            color: Color::srgb(1.0, 0.42, 0.0),
            intensity: 60000.0,
            range: 40.0,
            ..default()
        },
        Transform::from_translation(track.0.samples[0].pos + Vec3::Y * 6.0),
        ChildOf(root),
    ));
    // 粗野主义远景巨构 + 同步红色障碍灯
    let tower_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.07, 0.09),
        metallic: 0.3,
        perceptual_roughness: 0.8,
        ..default()
    });
    let beacon = mats.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.01, 0.01),
        emissive: LinearRgba::new(1.0, 0.23, 0.23, 4.0),
        ..default()
    });
    let n_towers = match tier.0 {
        render_tier::Tier::Low => 10,
        render_tier::Tier::Medium => 22,
        render_tier::Tier::High => 36,
    };
    let tower_meshes: Vec<Handle<Mesh>> = (0..n_towers)
        .map(|i| {
            let h = 40.0 + (i as f32 * 3.7).sin().abs() * 120.0;
            meshes.add(Mesh::from(bevy::prelude::Cuboid {
                half_size: Vec3::new(14.0, h * 0.5, 14.0),
            }))
        })
        .collect();
    let beacon_mesh = meshes.add(Mesh::from(bevy::prelude::Sphere { radius: 1.6 }));
    let ground_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.035, 0.04),
        perceptual_roughness: 0.95,
        ..default()
    });
    let ground_mesh = meshes.add(Mesh::from(bevy::prelude::Plane3d::default()));
    for i in 0..n_towers {
        let ang = i as f32 * std::f32::consts::TAU / n_towers as f32;
        let rad = 260.0 + (i as f32 * 7.31).sin() * 90.0;
        let h = 40.0 + (i as f32 * 3.7).sin().abs() * 120.0;
        let x = ang.cos() * rad;
        let z = ang.sin() * rad;
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(tower_mat.clone()),
            Mesh3d(tower_meshes[i].clone()),
            Transform::from_xyz(x, h * 0.5 - 6.0, z),
            ChildOf(root),
        ));
        cmds.spawn((
            MeshMaterial3d::<StandardMaterial>(beacon.clone()),
            Mesh3d(beacon_mesh.clone()),
            Transform::from_xyz(x, h - 5.0, z),
            ChildOf(root),
        ));
    }
    // 地面基底（悬崖下的暗面）
    cmds.spawn((
        MeshMaterial3d::<StandardMaterial>(ground_mat),
        Mesh3d(ground_mesh),
        Transform::from_xyz(0.0, -14.0, 0.0),
        ChildOf(root),
    ));
}

/// 生成比赛（赛道 + 车辆 + 复位天气）
fn start_race(
    mut cmds: Commands,
    mats: ResMut<Assets<StandardMaterial>>,
    meshes: ResMut<Assets<Mesh>>,
    setup: Res<team::RaceSetup>,
    tier: Res<render_tier::RenderTier>,
    mut weather: ResMut<weather::WeatherRes>,
    points: Res<game::SubjectPoints>,
) {
    start_race_impl(&mut cmds, mats, meshes, &setup, &tier, &mut weather, &points);
}

fn start_race_headless(
    mut cmds: Commands,
    mats: ResMut<Assets<StandardMaterial>>,
    meshes: ResMut<Assets<Mesh>>,
    setup: Res<team::RaceSetup>,
    tier: Res<render_tier::RenderTier>,
    mut weather: ResMut<weather::WeatherRes>,
    points: Res<game::SubjectPoints>,
) {
    start_race_impl(&mut cmds, mats, meshes, &setup, &tier, &mut weather, &points);
}

fn start_race_impl(
    cmds: &mut Commands,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    setup: &team::RaceSetup,
    _tier: &render_tier::RenderTier,
    weather: &mut weather::WeatherRes,
    points: &game::SubjectPoints,
) {
    // 赛道
    let defs = ["assets/tracks/plateau.ron", "assets/tracks/industrial.ron", "assets/tracks/ridge.ron"];
    let path = defs[setup.track_index.min(2)];
    let text = std::fs::read_to_string(path).expect("赛道 RON 缺失");
    let def: track::TrackDef = ron::from_str(&text).expect("赛道 RON 解析失败");
    let (trk, grid) = track::build_track(&def);
    eprintln!("[apex] 赛道《{}》：{:.0}m × {} 圈，宽 {}m", trk.name, trk.length, trk.laps, trk.width);

    // 天气复位
    *weather = weather::WeatherRes::default();
    if setup.track_index == 1 {
        weather.target = weather::WeatherKind::Drizzle;
        weather.current = weather::WeatherKind::Wet;
        weather.mu_mult = 0.85;
    }

    // 出生点（本地计算，不依赖已插入资源）
    let mut starts = Vec::new();
    let n = trk.samples.len();
    for gi in 0..8 {
        let sm = trk.samples[(gi * 12) % n];
        let side = if gi % 2 == 0 { 1.0 } else { -1.0 };
        let pos = sm.pos + sm.left * trk.width * 0.22 * side + Vec3::Y * 1.2;
        let yaw = sm.tangent.z.atan2(sm.tangent.x);
        starts.push((pos, yaw));
    }
    let _ = grid;
    cmds.insert_resource(track::TrackRes(trk, grid));

    // 车辆编成
    struct Plan {
        kind: vehicle::VehicleKind,
        car: usize,
        team: usize,
        personality: Option<ai::Personality>,
    }
    let mut plans = Vec::new();
    match setup.mode {
        team::RaceModeKind::VsAi => {
            plans.push(Plan { kind: vehicle::VehicleKind::Player(0), car: setup.car_p1, team: 0, personality: None });
            for (i, p) in [ai::Personality::Conservative, ai::Personality::Aggressive, ai::Personality::Skillful].iter().enumerate() {
                plans.push(Plan { kind: vehicle::VehicleKind::Ai, car: i % 3, team: 1, personality: Some(*p) });
            }
        }
        team::RaceModeKind::LocalVs => {
            plans.push(Plan { kind: vehicle::VehicleKind::Player(0), car: setup.car_p1, team: 0, personality: None });
            plans.push(Plan { kind: vehicle::VehicleKind::Player(1), car: setup.car_p2, team: 1, personality: None });
            plans.push(Plan { kind: vehicle::VehicleKind::Ai, car: 2, team: 0, personality: Some(ai::Personality::Aggressive) });
            plans.push(Plan { kind: vehicle::VehicleKind::Ai, car: 0, team: 1, personality: Some(ai::Personality::Skillful) });
        }
        team::RaceModeKind::TeamBattle => {
            plans.push(Plan { kind: vehicle::VehicleKind::Player(0), car: setup.car_p1, team: 0, personality: None });
            plans.push(Plan { kind: vehicle::VehicleKind::Ai, car: 1, team: 0, personality: Some(ai::Personality::Skillful) });
            plans.push(Plan { kind: vehicle::VehicleKind::Ai, car: 2, team: 1, personality: Some(ai::Personality::Aggressive) });
            plans.push(Plan { kind: vehicle::VehicleKind::Ai, car: 0, team: 1, personality: Some(ai::Personality::Conservative) });
        }
    }

    for (gi, plan) in plans.iter().enumerate() {
        let cfg = vehicle::CARS[plan.car].clone();
        let mut up = points.up.clone();
        if plan.kind == vehicle::VehicleKind::Player(0) {
            let _ = &mut up; // P1 携带升级
        }
        let e = vehicle::spawn_vehicle(cmds, &mut mats, &mut meshes, &cfg, plan.kind, plan.team, setup, starts[gi % starts.len()]);
        let mut ec = cmds.entity(e);
        ec.insert(RaceRoot);
        ec.insert(up);
        if let Some(p) = plan.personality {
            ec.insert(ai::AiBrain {
                personality: p,
                rng: cards::splitmix(0xA17 + gi as u64),
                next_skill_check: 0.0,
            });
        } else if std::env::args().any(|a| a == "--headless") {
            // 无头验证：玩家车由 AI 代驾以驱动逻辑路径
            ec.insert(ai::AiBrain {
                personality: ai::Personality::Skillful,
                rng: cards::splitmix(0xBEEF + gi as u64),
                next_skill_check: 0.0,
            });
        }
    }
}

/// 赛道几何（在 TrackRes 插入后的链式系统中生成）
fn spawn_track_geometry_bridge(
    mut cmds: Commands,
    tr: Res<track::TrackRes>,
    tier: Res<render_tier::RenderTier>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let root = cmds.spawn(RaceRoot).id();
    track::spawn_track_geometry(&mut cmds, &mut meshes, &mut mats, &tr.0, *tier);
}

/// 比赛结束判定：所有玩家完赛 / 超时
fn race_end_check(
    time: Res<Time>,
    track: Option<Res<track::TrackRes>>,
    q: Query<(&vehicle::VehicleKind, &track::TrackProgress), With<vehicle::Vehicle>>,
    mut next: ResMut<NextState<game::AppState>>,
    mut points: ResMut<game::SubjectPoints>,
) {
    let Some(track) = track else { return };
    let now = time.elapsed_secs();
    let players: Vec<_> = q.iter().filter(|(k, _)| matches!(k, vehicle::VehicleKind::Player(_))).collect();
    let all_done = !players.is_empty() && players.iter().all(|(_, p)| p.finished);
    if all_done || now > 600.0 {
        if all_done {
            points.points += 20;
        }
        next.set(game::AppState::Result);
    }
    let _ = track;
}

fn cleanup_race(
    mut cmds: Commands,
    roots: Query<Entity, With<RaceRoot>>,
    mut clock: ResMut<cards::RaceClock>,
) {
    for e in roots.iter() {
        cmds.entity(e).despawn();
    }
    cmds.remove_resource::<track::TrackRes>();
    clock.segment = 0;
}

/// 无头模拟运行秒数（--headless 参数）
#[derive(Resource)]
struct HeadlessSecs(f32);

/// 无头退出
fn headless_exit(time: Res<Time>, secs: Res<HeadlessSecs>, mut exit: MessageWriter<AppExit>) {
    if time.elapsed_secs() > secs.0 {
        exit.write(AppExit::Success);
    }
}

/// 无头结算报告
fn report_standings(
    track: Option<Res<track::TrackRes>>,
    mut printed: Local<bool>,
    q: Query<(&vehicle::VehicleKind, &track::TrackProgress, &vehicle::VehicleStats, Option<&ai::AiBrain>), With<vehicle::Vehicle>>,
) {
    if *printed {
        return;
    }
    let Some(track) = track else { return };
    *printed = true;
    let mut rows: Vec<(String, f32, u32, bool)> = q
        .iter()
        .map(|(k, p, _s, brain)| {
            let name = match k {
                vehicle::VehicleKind::Player(i) => format!("P{}", i + 1),
                vehicle::VehicleKind::Ai => match brain {
                    Some(b) => format!("AI-{:?}", b.personality),
                    None => "AI".into(),
                },
            };
            (name, p.lap as f32 * track.0.length + p.s, p.lap, p.finished)
        })
        .collect();
    rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    println!("== 无头模拟结算 ==");
    for (i, (n, dist, lap, fin)) in rows.iter().enumerate() {
        println!("{}. {n:14} 进度 {dist:8.0}m 圈 {lap} {}", i + 1, if *fin { "完赛" } else { "进行中" });
    }
}
