//! 音频：菜单/比赛循环音乐（自制 CC0，见 AUDIO_CREDITS.md）+ RPM 驱动引擎音。
//! 文件缺失时静默降级，不阻塞游戏。音量可调节（-/=）。
use bevy::audio::Volume;
use bevy::prelude::*;

#[derive(Resource)]
pub struct AudioState {
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub menu: Option<Entity>,
    pub race: Option<Entity>,
    pub engine: Option<Entity>,
}

impl Default for AudioState {
    fn default() -> Self {
        Self { music_volume: 0.5, sfx_volume: 0.7, menu: None, race: None, engine: None }
    }
}

pub struct AudioPlugin;

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AudioState>()
            .add_systems(OnEnter(crate::game::AppState::Menu), play_menu_music)
            .add_systems(OnEnter(crate::game::AppState::Racing), play_race_music)
            .add_systems(Update, volume_keys)
            .add_systems(Update, engine_pitch.run_if(crate::game::in_race_active));
    }
}

fn has_file(p: &str) -> bool {
    std::path::Path::new(p).exists()
}

fn play_menu_music(mut cmds: Commands, assets: Res<AssetServer>, mut st: ResMut<AudioState>) {
    if !has_file("assets/audio/menu.wav") {
        info!("assets/audio/menu.wav 缺失，跳过音乐（见 AUDIO_CREDITS.md）");
        return;
    }
    let src: Handle<AudioSource> = assets.load("audio/menu.wav");
    let e = cmds
        .spawn((
            AudioPlayer::new(src),
            PlaybackSettings {
                mode: bevy::audio::PlaybackMode::Loop,
                volume: Volume::Linear(st.music_volume),
                ..default()
            },
            Name::new("MenuMusic"),
        ))
        .id();
    st.menu = Some(e);
}

fn play_race_music(mut cmds: Commands, assets: Res<AssetServer>, mut st: ResMut<AudioState>) {
    if let Some(e) = st.menu.take() {
        cmds.entity(e).despawn();
    }
    if has_file("assets/audio/race.wav") {
        let src: Handle<AudioSource> = assets.load("audio/race.wav");
        let e = cmds
            .spawn((
                AudioPlayer::new(src),
                PlaybackSettings {
                    mode: bevy::audio::PlaybackMode::Loop,
                    volume: Volume::Linear(st.music_volume),
                    ..default()
                },
                Name::new("RaceMusic"),
            ))
            .id();
        st.race = Some(e);
    }
    if has_file("assets/audio/engine.wav") {
        let src: Handle<AudioSource> = assets.load("audio/engine.wav");
        let e = cmds
            .spawn((
                AudioPlayer::new(src),
                PlaybackSettings {
                    mode: bevy::audio::PlaybackMode::Loop,
                    volume: Volume::Linear(st.sfx_volume * 0.6),
                    ..default()
                },
                Name::new("Engine"),
            ))
            .id();
        st.engine = Some(e);
    }
}

fn volume_keys(keys: Res<ButtonInput<KeyCode>>, mut st: ResMut<AudioState>, mut sinks: Query<&mut bevy::audio::AudioSink>) {
    let step = 0.1;
    if keys.just_pressed(KeyCode::Minus) {
        st.music_volume = (st.music_volume - step).max(0.0);
    }
    if keys.just_pressed(KeyCode::Equal) {
        st.music_volume = (st.music_volume + step).min(1.0);
    }
    if keys.just_pressed(KeyCode::Minus) || keys.just_pressed(KeyCode::Equal) {
        for mut sink in sinks.iter_mut() {
            sink.set_volume(bevy::audio::Volume::Linear(st.music_volume));
        }
    }
}

/// 引擎音高由 RPM 驱动
fn engine_pitch(st: Res<AudioState>, q: Query<&crate::vehicle::VehicleStats, With<crate::vehicle::Vehicle>>, mut sinks: Query<&mut bevy::audio::AudioSink>) {
    let Some(_e) = st.engine else { return };
    let rpm = q.iter().map(|s| s.rpm).fold(0.0f32, f32::max);
    for mut sink in sinks.iter_mut() {
        sink.set_speed(0.7 + rpm * 1.1);
    }
}
