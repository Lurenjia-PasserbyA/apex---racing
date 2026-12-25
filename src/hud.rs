//! HUD 与界面：菜单 / 选择 / 比赛（速度、圈数、名次、双能量、栈、候选卡、微决策、天气）/ 结算复盘。
//! 本地双人分屏：两台 3D 相机各挂一套 HUD；HUD 不受动态模糊影响。
use bevy::prelude::*;

use crate::cards::*;
use crate::game::{in_menu, in_race_active, in_result, in_select, AppState, Follows, SubjectPoints};
use crate::track::TrackProgress;
use crate::vehicle::{Vehicle, VehicleKind, VehicleStats};

pub const CJK: &str = "fonts/NotoSansSC.ttf";
pub const MONO: &str = "fonts/Orbitron.ttf";

#[derive(Resource)]
pub struct Fonts {
    pub cjk: Handle<Font>,
    pub mono: Handle<Font>,
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuSel>()
            .add_systems(Startup, load_fonts)
            .add_systems(OnEnter(AppState::Menu), enter_menu)
            .add_systems(OnExit(AppState::Menu), clear_ui)
            .add_systems(OnEnter(AppState::Select), enter_select)
            .add_systems(OnExit(AppState::Select), clear_ui)
            .add_systems(OnEnter(AppState::Racing), spawn_race_hud)
            .add_systems(OnExit(AppState::Racing), (clear_ui, clear_follow_cams))
            .add_systems(OnEnter(AppState::Result), spawn_result)
            .add_systems(OnExit(AppState::Result), clear_ui)
            .add_systems(Update, (menu_keys, redraw_menu).run_if(in_menu))
            .add_systems(Update, (select_keys, redraw_select).run_if(in_select))
            .add_systems(Update, result_keys.run_if(in_result))
            .add_systems(Update, update_hud.run_if(in_race_active));
    }
}

fn load_fonts(mut cmds: Commands, assets: Res<AssetServer>) {
    cmds.insert_resource(Fonts {
        cjk: assets.load(CJK),
        mono: assets.load(MONO),
    });
}

#[derive(Component)]
pub struct UiRootTag;

#[derive(Component, Clone, Copy)]
pub struct Field {
    pub kind: FieldKind,
    pub owner: Entity,
}

#[derive(Clone, Copy)]
pub enum FieldKind {
    Speed,
    LapRank,
    DriveBar,
    ComputeBar,
    Stack,
    Candidates,
    Micro,
    Weather,
}

fn field(kind: FieldKind, owner: Entity) -> Field {
    Field { kind, owner }
}

fn clear_ui(mut cmds: Commands, ui: Query<Entity, With<UiRootTag>>) {
    for e in ui.iter() {
        cmds.entity(e).despawn();
    }
}

fn clear_follow_cams(mut cmds: Commands, cams: Query<Entity, With<Follows>>) {
    for e in cams.iter() {
        cmds.entity(e).despawn();
    }
}

fn txt(font: &Handle<Font>, size: f32, color: Color, s: impl Into<String>) -> (Text, TextFont, TextColor) {
    (
        Text::new(s),
        TextFont { font: bevy::text::FontSource::Handle(font.clone()), font_size: bevy::text::FontSize::Px(size), ..default() },
        TextColor(color),
    )
}

// ---------- 菜单 ----------
#[derive(Resource)]
struct MenuSel {
    idx: usize,
    items: Vec<&'static str>,
    dirty: bool,
}

impl Default for MenuSel {
    fn default() -> Self {
        Self { idx: 0, items: vec!["开始比赛", "操作说明", "退出"], dirty: false }
    }
}

fn spawn_menu(cmds: &mut Commands, fonts: &Fonts, sel: &mut MenuSel) {
    sel.dirty = false;
    let f = fonts.cjk.clone();
    let m = fonts.mono.clone();
    cmds.spawn((
        Camera2d::default(),
        Camera { order: 10, clear_color: ClearColorConfig::Custom(Color::srgb(0.043, 0.051, 0.063)), ..default() },
        UiRootTag,
        Name::new("MenuUi"),
    ));
    cmds.spawn((
        Node { width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, justify_content: JustifyContent::Center, row_gap: Val::Px(20.0), ..default() },
        UiRootTag,
    ))
    .with_children(|root| {
        root.spawn(txt(&m, 110.0, Color::srgb(0.0, 0.94, 1.0), "弯 心"));
        root.spawn(txt(&f, 26.0, Color::srgb(1.0, 0.42, 0.0), "APEX — 3D 学科融合技能赛车"));
        root.spawn((
            Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), margin: UiRect::top(Val::Px(40.0)), ..default() },
        )).with_children(|list| {
            for (i, it) in sel.items.iter().enumerate() {
                let active = i == sel.idx;
                let color = if active { Color::srgb(0.0, 0.94, 1.0) } else { Color::srgb(0.45, 0.48, 0.52) };
                let mark = if active { "▶ " } else { "  " };
                list.spawn(txt(&f, 32.0, color, format!("{mark}{it}")));
            }
        });
        root.spawn(txt(&f, 18.0, Color::srgb(0.55, 0.58, 0.62), "↑↓ 选择 · Enter 确认 · 空格手刹 · Shift 氮气 · 1/2/3 选卡 · Q 释放栈顶"));
    });
}

fn menu_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut sel: ResMut<MenuSel>,
    mut next: ResMut<NextState<AppState>>,
    mut exit: MessageWriter<AppExit>,
) {
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS) {
        sel.idx = (sel.idx + 1) % sel.items.len();
        sel.dirty = true;
    }
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW) {
        sel.idx = (sel.idx + sel.items.len() - 1) % sel.items.len();
        sel.dirty = true;
    }
    if keys.just_pressed(KeyCode::Enter) {
        match sel.items[sel.idx] {
            "开始比赛" => { next.set(AppState::Select); }
            "退出" => { exit.write(AppExit::Success); }
            _ => {}
        }
    }
}

fn redraw_menu(
    mut sel: ResMut<MenuSel>,
    mut cmds: Commands,
    fonts: Res<Fonts>,
    ui: Query<Entity, With<UiRootTag>>,
) {
    if !sel.dirty {
        return;
    }
    for e in ui.iter() {
        cmds.entity(e).despawn();
    }
    spawn_menu(&mut cmds, &fonts, &mut sel);
}

// ---------- 选择 ----------
fn spawn_select(cmds: &mut Commands, fonts: &Fonts, setup: &crate::team::RaceSetup, points: &SubjectPoints) {
    let f = fonts.cjk.clone();
    let m = fonts.mono.clone();
    let mode_s = match setup.mode {
        crate::team::RaceModeKind::VsAi => "人机",
        crate::team::RaceModeKind::LocalVs => "本地双人同屏",
        crate::team::RaceModeKind::TeamBattle => "团战",
    };
    let rule_s = match setup.team_rule {
        crate::team::TeamRaceRule::Relay => "轮发",
        crate::team::TeamRaceRule::SimultaneousNoCollision => "同时发·无碰撞",
        crate::team::TeamRaceRule::SimultaneousNoFriendlyCollision => "同时发·无友方碰撞",
    };
    let tracks = ["高原拉力（巴音布鲁克式）", "工业环线（赛博城市边缘）", "山脊高速"];
    let cars = &crate::vehicle::CARS;
    let up = &points.up;
    cmds.spawn((
        Camera2d::default(),
        Camera { order: 10, clear_color: ClearColorConfig::Custom(Color::srgb(0.043, 0.051, 0.063)), ..default() },
        UiRootTag,
        Name::new("SelectUi"),
    ));
    cmds.spawn((
        Node { width: Val::Percent(100.0), height: Val::Percent(100.0), padding: UiRect::all(Val::Px(70.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(16.0), ..default() },
        UiRootTag,
    ))
    .with_children(|root| {
        root.spawn(txt(&m, 44.0, Color::srgb(0.0, 0.94, 1.0), "赛前整备"));
        root.spawn(txt(&f, 24.0, Color::WHITE, format!("[M] 模式：{mode_s}")));
        root.spawn(txt(&f, 24.0, Color::WHITE, format!("[N] 团战规则：{rule_s}")));
        root.spawn(txt(&f, 24.0, Color::WHITE, format!("[T] 赛道：{}", tracks[setup.track_index.min(2)])));
        root.spawn(txt(&f, 24.0, Color::WHITE, format!("[C] P1：{}    [V] P2：{}", cars[setup.car_p1].name, cars[setup.car_p2].name)));
        root.spawn(txt(&f, 24.0, Color::srgb(1.0, 0.42, 0.0), format!("学科点数：{}", points.points)));
        root.spawn(txt(&f, 20.0, Color::srgb(0.0, 0.94, 1.0), format!(
            "升级(10点/级)：引擎{} 轮胎{} 悬挂{} 氮气{} 轻量{}",
            up.engine, up.tires, up.suspension, up.nitro, up.lightweight
        )));
        root.spawn(txt(&f, 18.0, Color::srgb(0.7, 0.72, 0.75), "[Z]引擎 [X]轮胎 [P]悬挂 [A]氮气 [L]轻量化"));
        root.spawn(txt(&f, 26.0, Color::srgb(1.0, 0.42, 0.0), "Enter 开始比赛 · Esc 返回菜单"));
    });
}

fn select_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut setup: ResMut<crate::team::RaceSetup>,
    mut points: ResMut<SubjectPoints>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyM) {
        setup.mode = match setup.mode {
            crate::team::RaceModeKind::VsAi => crate::team::RaceModeKind::LocalVs,
            crate::team::RaceModeKind::LocalVs => crate::team::RaceModeKind::TeamBattle,
            crate::team::RaceModeKind::TeamBattle => crate::team::RaceModeKind::VsAi,
        };
    }
    if keys.just_pressed(KeyCode::KeyN) {
        setup.team_rule = match setup.team_rule {
            crate::team::TeamRaceRule::Relay => crate::team::TeamRaceRule::SimultaneousNoCollision,
            crate::team::TeamRaceRule::SimultaneousNoCollision => crate::team::TeamRaceRule::SimultaneousNoFriendlyCollision,
            crate::team::TeamRaceRule::SimultaneousNoFriendlyCollision => crate::team::TeamRaceRule::Relay,
        };
    }
    if keys.just_pressed(KeyCode::KeyT) {
        setup.track_index = (setup.track_index + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyC) {
        setup.car_p1 = (setup.car_p1 + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        setup.car_p2 = (setup.car_p2 + 1) % 3;
    }
    let ups = [
        (KeyCode::KeyZ, crate::vehicle::UpgradeKind::Engine),
        (KeyCode::KeyX, crate::vehicle::UpgradeKind::Tires),
        (KeyCode::KeyP, crate::vehicle::UpgradeKind::Suspension),
        (KeyCode::KeyA, crate::vehicle::UpgradeKind::Nitro),
        (KeyCode::KeyL, crate::vehicle::UpgradeKind::Lightweight),
    ];
    for (kc, kind) in ups {
        if keys.just_pressed(kc) && points.points >= 10 {
            if points.up.apply_upgrade(kind) {
                points.points -= 10;
            }
        }
    }
    if keys.just_pressed(KeyCode::Enter) {
        next.set(AppState::Racing);
    }
    if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Menu);
    }
}

fn redraw_select(
    setup: Res<crate::team::RaceSetup>,
    points: Res<SubjectPoints>,
    mut cmds: Commands,
    fonts: Res<Fonts>,
    ui: Query<Entity, With<UiRootTag>>,
) {
    if setup.is_changed() || points.is_changed() {
        for e in ui.iter() {
            cmds.entity(e).despawn();
        }
        spawn_select(&mut cmds, &fonts, &setup, &points);
    }
}

fn enter_menu(mut cmds: Commands, fonts: Res<Fonts>, mut sel: ResMut<MenuSel>) {
    spawn_menu(&mut cmds, &fonts, &mut sel);
}

fn enter_select(mut cmds: Commands, fonts: Res<Fonts>, setup: Res<crate::team::RaceSetup>, points: Res<SubjectPoints>) {
    spawn_select(&mut cmds, &fonts, &setup, &points);
}

// ---------- 比赛 HUD ----------
fn spawn_race_hud(
    mut cmds: Commands,
    fonts: Res<Fonts>,
    setup: Res<crate::team::RaceSetup>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    vehicles: Query<(Entity, &VehicleKind), With<Vehicle>>,
) {
    let f = fonts.cjk.clone();
    let m = fonts.mono.clone();
    let players: Vec<(Entity, u8)> = vehicles
        .iter()
        .filter_map(|(e, k)| match k {
            VehicleKind::Player(i) => Some((e, *i)),
            VehicleKind::Ai => None,
        })
        .collect();
    let size = windows
        .iter()
        .next()
        .map(|w| w.physical_size())
        .unwrap_or(UVec2::new(1600, 900));
    let split = matches!(setup.mode, crate::team::RaceModeKind::LocalVs) && players.len() > 1;

    for (slot, (owner, _pidx)) in players.iter().enumerate() {
        let vp = if split {
            bevy::camera::Viewport {
                physical_position: UVec2::new(slot as u32 * size.x / 2, 0),
                physical_size: UVec2::new(size.x / 2, size.y),
                ..default()
            }
        } else {
            bevy::camera::Viewport { physical_position: UVec2::ZERO, physical_size: size, ..default() }
        };
        // 3D 跟随相机（动态模糊只挂这里；HUD 子节点不受影响）
        let cam = cmds
            .spawn((
                Camera3d::default(),
                Camera { viewport: Some(vp), order: slot as isize, clear_color: ClearColorConfig::Custom(Color::srgb(0.043, 0.051, 0.063)), ..default() },
                Follows(*owner),
                Name::new(format!("Cam{slot}")),
            ))
            .id();
        let _ = cam;
        // HUD 根（UI 相机渲染全部 UiRootTag）
        let root = cmds
            .spawn((
                Node { width: Val::Percent(100.0), height: Val::Percent(100.0), position_type: PositionType::Absolute, ..default() },
                UiRootTag,
                Name::new(format!("Hud{slot}")),
            ))
            .id();
        let mut ec = cmds.entity(root);
        ec.with_children(|r| {
            // 左下：速度 / 圈数名次
            r.spawn((
                Node { position_type: PositionType::Absolute, left: Val::Px(24.0), bottom: Val::Px(24.0), flex_direction: FlexDirection::Column, ..default() },
            )).with_children(|col| {
                col.spawn((txt(&m, 72.0, Color::srgb(0.0, 0.94, 1.0), "0"), field(FieldKind::Speed, *owner)));
                col.spawn((txt(&f, 22.0, Color::WHITE, "LAP 1/3 · P1"), field(FieldKind::LapRank, *owner)));
            });
            // 能量双条
            r.spawn((
                Node { position_type: PositionType::Absolute, left: Val::Px(24.0), bottom: Val::Px(190.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), ..default() },
            )).with_children(|col| {
                col.spawn(Node { width: Val::Px(260.0), height: Val::Px(16.0), ..default() }).with_children(|bar| {
                    bar.spawn((Node { width: Val::Percent(60.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(1.0, 0.42, 0.0)), field(FieldKind::DriveBar, *owner)));
                });
                col.spawn(Node { width: Val::Px(260.0), height: Val::Px(16.0), ..default() }).with_children(|bar| {
                    bar.spawn((Node { width: Val::Percent(60.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(0.0, 0.94, 1.0)), field(FieldKind::ComputeBar, *owner)));
                });
            });
            // 底部中央：压栈
            r.spawn((
                Node { position_type: PositionType::Absolute, bottom: Val::Px(24.0), left: Val::Percent(38.0), ..default() },
                txt(&f, 20.0, Color::srgb(0.75, 0.78, 0.82), "栈: —"),
                field(FieldKind::Stack, *owner),
            ));
            // 右上：候选卡
            r.spawn((
                Node { position_type: PositionType::Absolute, top: Val::Px(70.0), right: Val::Px(24.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), ..default() },
                txt(&f, 20.0, Color::WHITE, ""),
                field(FieldKind::Candidates, *owner),
            ));
            // 中央：微决策
            r.spawn((
                Node { position_type: PositionType::Absolute, top: Val::Percent(28.0), left: Val::Percent(32.0), width: Val::Percent(36.0), padding: UiRect::all(Val::Px(16.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() },
                BackgroundColor(Color::srgba(0.04, 0.05, 0.06, 0.9)),
                txt(&f, 24.0, Color::srgb(1.0, 0.42, 0.0), ""),
                field(FieldKind::Micro, *owner),
            ));
            // 顶栏：天气
            r.spawn((
                Node { position_type: PositionType::Absolute, top: Val::Px(14.0), left: Val::Px(24.0), ..default() },
                txt(&f, 18.0, Color::srgb(0.6, 0.65, 0.7), "天气: 干燥"),
                field(FieldKind::Weather, *owner),
            ));
        });
    }
    // UI 相机（渲染所有 UI 根）
    cmds.spawn((
        Camera2d::default(),
        Camera { order: 100, clear_color: ClearColorConfig::None, ..default() },
        UiRootTag,
        Name::new("UiCam"),
    ));
}

fn update_hud(
    track: Option<Res<crate::track::TrackRes>>,
    weather: Res<crate::weather::WeatherRes>,
    defs: Res<CardDefs>,
    time: Res<Time>,
    vehicles: Query<(
        Entity,
        &VehicleStats,
        &TrackProgress,
        &Energy,
        &CardStack,
        &DrawOffer,
        &MicroDecision,
        &VehicleKind,
        &VehicleMods,
    ), With<Vehicle>>,
    mut texts: Query<(&mut Text, &Field)>,
    mut bars: Query<(&mut Node, &Field), Without<Text>>,
    setup: Res<crate::team::RaceSetup>,
) {
    let Some(track) = track else { return };
    // 名次排序
    let mut ranked: Vec<(f32, Entity)> = vehicles
        .iter()
        .map(|(e, _s, p, _en, _st, _o, _m, _k, _mo)| ((p.lap as f32) * track.0.length + p.s, e))
        .collect();
    ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());

    for (e, stats, prog, energy, stack, offer, micro, kind, mods) in vehicles.iter() {
        let rank = ranked.iter().position(|(_, pe)| *pe == e).unwrap_or(0) + 1;
        let pname = match kind {
            VehicleKind::Player(i) => format!("P{}", i + 1),
            VehicleKind::Ai => "AI".into(),
        };
        let kmh = (stats.speed * 3.6) as u32;
        let stack_txt = if stack.cards.is_empty() {
            "栈: —".to_string()
        } else {
            let names: Vec<String> = stack
                .cards
                .iter()
                .map(|c| defs.get(&c.def_id).map(|d| d.name.clone()).unwrap_or_else(|| c.def_id.clone()))
                .collect();
            format!("栈({}/{}): {} [Q释放栈顶]", stack.cards.len(), 3 + mods.stack_cap_add as usize, names.join(" ← "))
        };
        let mut cand_txt = String::new();
        if !offer.candidates.is_empty() {
            let left = (offer.deadline - time.elapsed_secs()).max(0.0);
            cand_txt.push_str(&format!("选卡 {:.1}s\n", left));
            for (i, id) in offer.candidates.iter().enumerate() {
                if let Some(d) = defs.get(id) {
                    cand_txt.push_str(&format!("{}. {}（{}）\n", i + 1, d.name, d.subject));
                    cand_txt.push_str(&format!("   {}\n", d.desc_release));
                }
            }
        }
        let mut micro_txt = String::new();
        if let Some(st) = &micro.active {
            let left = (st.deadline - time.elapsed_secs()).max(0.0);
            let n = mods.micro_options.min(3) as usize;
            micro_txt.push_str(&format!("微决策 {:.1}s\n", left));
            for (i, opt) in st.options.iter().take(n).enumerate() {
                micro_txt.push_str(&format!("{}. {}\n", i + 1, opt));
            }
        }
        for (mut t, fd) in texts.iter_mut() {
            if fd.owner != e {
                continue;
            }
            match fd.kind {
                FieldKind::Speed => *t = Text::new(format!("{kmh}")),
                FieldKind::LapRank => {
                    *t = Text::new(format!("LAP {}/{} · {} · P{}", (prog.lap + 1).min(track.0.laps), track.0.laps, pname, rank))
                }
                FieldKind::Stack => *t = Text::new(stack_txt.clone()),
                FieldKind::Candidates => *t = Text::new(cand_txt.clone()),
                FieldKind::Micro => *t = Text::new(micro_txt.clone()),
                FieldKind::Weather => {
                    *t = Text::new(format!("天气: {} μ×{:.2}", weather.current.label(), weather.mu_mult))
                }
                _ => {}
            }
        }
        for (mut node, fd) in bars.iter_mut() {
            if fd.owner != e {
                continue;
            }
            match fd.kind {
                FieldKind::DriveBar => node.width = Val::Percent(energy.drive / energy.drive_max * 100.0),
                FieldKind::ComputeBar => node.width = Val::Percent(energy.compute / energy.compute_max * 100.0),
                _ => {}
            }
        }
    }
    let _ = setup;
}

// ---------- 结算 ----------
fn spawn_result(
    mut cmds: Commands,
    fonts: Res<Fonts>,
    vehicles: Query<(&VehicleKind, &TrackProgress, Option<&RaceCardUsage>), With<Vehicle>>,
    defs: Res<CardDefs>,
    points: Res<SubjectPoints>,
    mut awarded: ResMut<crate::game::ResultShown>,
) {
    let f = fonts.cjk.clone();
    let m = fonts.mono.clone();
    let mut rows: Vec<(String, f32, bool)> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for (kind, prog, usage) in vehicles.iter() {
        let name = match kind {
            VehicleKind::Player(i) => format!("P{}", i + 1),
            VehicleKind::Ai => "AI".into(),
        };
        let t = if prog.finished { prog.finish_time } else { 9999.0 };
        rows.push((name, t, prog.finished));
        if matches!(kind, VehicleKind::Player(_)) {
            if let Some(u) = usage {
                for (id, n) in &u.counts {
                    if let Some(d) = defs.get(id) {
                        used.push(format!("{}×{}（{}）", d.name, n, d.subject));
                    }
                }
            }
        }
    }
    rows.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    awarded.0 = true;
    cmds.spawn((
        Camera2d::default(),
        Camera { order: 10, clear_color: ClearColorConfig::Custom(Color::srgb(0.043, 0.051, 0.063)), ..default() },
        UiRootTag,
        Name::new("ResultUi"),
    ));
    cmds.spawn((
        Node { width: Val::Percent(100.0), height: Val::Percent(100.0), padding: UiRect::all(Val::Px(70.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), ..default() },
        UiRootTag,
    ))
    .with_children(|root| {
        root.spawn(txt(&m, 44.0, Color::srgb(0.0, 0.94, 1.0), "结算与知识复盘"));
        for (i, (name, t, fin)) in rows.iter().enumerate() {
            let txt = if *fin {
                format!("{}.  {}   {:.1}s", i + 1, name, t)
            } else {
                format!("{}.  {}   未完赛", i + 1, name)
            };
            let color = if i == 0 { Color::srgb(1.0, 0.42, 0.0) } else { Color::WHITE };
            root.spawn(txt2(&f, 26.0, color, txt));
        }
        root.spawn(txt2(&f, 20.0, Color::srgb(0.7, 0.72, 0.75), "本局用卡（学科溯源）："));
        let shown: Vec<&String> = used.iter().take(14).collect();
        root.spawn(txt2(&f, 18.0, Color::srgb(0.0, 0.94, 1.0), shown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("， ")));
        root.spawn(txt2(&f, 24.0, Color::WHITE, format!("学科点数：{}   Enter 再来一局 · Esc 菜单", points.points)));
    });
}

fn txt2(font: &Handle<Font>, size: f32, color: Color, s: impl Into<String>) -> (Text, TextFont, TextColor) {
    txt(font, size, color, s)
}

fn result_keys(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Menu);
    } else if keys.just_pressed(KeyCode::Enter) {
        next.set(AppState::Select);
    }
}
