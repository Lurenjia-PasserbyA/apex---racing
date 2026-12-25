//! 在线接口占位：只定义 trait 与消息协议，不实现服务器。
//! 预留 WebSocket / PeerJS 适配器位；默认 NoopTransport（单机零开销）。
use bevy::prelude::*;

/// 输入位打包（网络协议：每 tick 每玩家的紧凑输入）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputBits(pub u8);
impl InputBits {
    pub const THROTTLE: u8 = 1 << 0;
    pub const BRAKE: u8 = 1 << 1;
    pub const LEFT: u8 = 1 << 2;
    pub const RIGHT: u8 = 1 << 3;
    pub const HANDBRAKE: u8 = 1 << 4;
    pub const NITRO: u8 = 1 << 5;
}

/// 网络消息（协议注释见每条变体）
#[derive(Debug, Clone)]
pub enum NetMsg {
    /// 加入房间：room 房间号，player 玩家槽位，name 显示名
    Join { room: String, player: u32, name: String },
    /// 状态广播：固定 tick 的位置/速度/朝向/圈数/能量（服务器权威或帧同步快照）
    State { tick: u32, player: u32, pos: [f32; 3], vel: [f32; 3], yaw: f32, lap: u32, energy: f32 },
    /// 输入上报：帧同步模式下每 tick 的打包输入
    Input { tick: u32, player: u32, keys: InputBits },
    /// 技能动作：选卡/释放/微决策答案（decision: 0..3, None=无微决策）
    Skill { tick: u32, player: u32, card_id: String, decision: Option<u8> },
    /// 离开房间
    Leave { player: u32 },
}

/// 传输抽象：WebSocket / PeerJS / 本地回环各自实现
pub trait NetTransport: Send + Sync {
    fn send(&mut self, msg: NetMsg);
    fn poll(&mut self) -> Vec<NetMsg>;
    fn is_connected(&self) -> bool {
        false
    }
}

/// 默认空实现：单机模式零开销
pub struct NoopTransport;

impl NetTransport for NoopTransport {
    fn send(&mut self, _msg: NetMsg) {}
    fn poll(&mut self) -> Vec<NetMsg> {
        Vec::new()
    }
}

// 适配器占位（不实现）：
// pub struct WsTransport { /* tungstenite 连接、重连、tick 对齐 */ }
// pub struct PeerJsTransport { /* wasm PeerJS，主机权威 */ }

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Net(NoopTransport));
    }
}

#[derive(Resource)]
pub struct Net(pub NoopTransport);
