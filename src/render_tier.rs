//! 画质分级：低/中/高。
//! - 低：关光追/动态模糊，稀疏粒子，低分辨率阴影（核显 60fps 目标）
//! - 中：主渲染器 + 高质量阴影/反射近似
//! - 高：主渲染器；Solari 路径追踪为**可选**（cargo feature `solari`），
//!   Solari 开启时动态模糊关闭/降级（避免与路径追踪后处理冲突）
//! WASM：Solari 与 mesh shader 不可用，强制中低画质。
use bevy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Low,
    Medium,
    High,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderTier(pub Tier);

impl Default for RenderTier {
    fn default() -> Self {
        Self(Tier::Medium)
    }
}

impl RenderTier {
    pub fn parse(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "low" => RenderTier(Tier::Low),
            "high" => RenderTier(Tier::High),
            _ => RenderTier(Tier::Medium),
        }
    }
    pub fn motion_blur(self) -> bool {
        // Solari 路径追踪模式下关闭动态模糊（feature 开启即视为 Solari 高画质路径）
        !cfg!(feature = "solari") && self.0 != Tier::Low
    }
    pub fn shadows(self) -> bool {
        self.0 != Tier::Low
    }
}

pub struct RenderTierPlugin;

impl Plugin for RenderTierPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, log_tier);
    }
}

fn log_tier(tier: Res<RenderTier>) {
    info!(
        "画质档位：{:?} | 光追/GI：{} | 动态模糊：{} | 阴影：{}",
        tier.0,
        if cfg!(feature = "solari") { "Solari 可选开启（高画质）" } else { "主渲染器近似（SSR/环境探针级）" },
        tier.motion_blur(),
        tier.shadows(),
    );
}

/// 根据车速与相机运动设置动态模糊（只作用于游戏相机，不作用于 HUD）
pub fn motion_blur_system(
    tier: Res<RenderTier>,
    mut cams: Query<&mut bevy::post_process::motion_blur::MotionBlur, With<Camera3d>>,
    vehicles: Query<(&GlobalTransform, &crate::vehicle::VehicleStats), With<crate::vehicle::Vehicle>>,
    follow: Query<&crate::game::Follows, With<Camera3d>>,
) {
    if !tier.motion_blur() {
        for mut mb in cams.iter_mut() {
            mb.shutter_angle = 0.0;
        }
        return;
    }
    for (mut mb, follows) in cams.iter_mut().zip(follow.iter()) {
        let speed = vehicles
            .get(follows.0)
            .map(|(_, s)| s.speed)
            .unwrap_or(0.0);
        // 车速 > 24m/s 渐入，上限设死（shutter_angle ≤ 0.6）
        let strength = ((speed - 24.0) / 40.0).clamp(0.0, 0.5);
        mb.shutter_angle = strength;
        mb.samples = if tier.0 == Tier::High { 24 } else { 12 };
    }
}

/// 阴影与 MSAA 分级（在相机生成时调用）
pub fn apply_tier_to_light(tier: RenderTier, light: &mut DirectionalLight) {
    match tier.0 {
        Tier::Low => {
            light.shadow_maps_enabled = false;
            light.illuminance = 3000.0;
        }
        Tier::Medium => {
            light.shadow_maps_enabled = true;
            light.illuminance = 4500.0;
        }
        Tier::High => {
            light.shadow_maps_enabled = true;
            light.illuminance = 6000.0;
        }
    }
}
