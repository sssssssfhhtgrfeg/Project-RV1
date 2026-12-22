use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevTrainerState {
    pub overlay_open: bool,
    pub active_outfit: String,
    pub golden_peely_percent: u8,
    pub scratched_8ball_percent: u8,
    pub god_mode: bool,
    pub fly_noclip: bool,
    pub speed_multiplier: f32,
    pub teleport_xyz: [f32; 3],
    pub bot_count: u32,
    pub storm_paused: bool,
    pub spawn_queue: Vec<String>,
}

impl Default for DevTrainerState {
    fn default() -> Self {
        Self {
            overlay_open: false,
            active_outfit: "AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold".to_string(),
            golden_peely_percent: 100,
            scratched_8ball_percent: 100,
            god_mode: false,
            fly_noclip: false,
            speed_multiplier: 1.0,
            teleport_xyz: [0.0, 0.0, 1000.0],
            bot_count: 99,
            storm_paused: false,
            spawn_queue: Vec::new(),
        }
    }
}

static TRAINER_STATE: OnceLock<Mutex<DevTrainerState>> = OnceLock::new();

pub fn state_lock() -> &'static Mutex<DevTrainerState> {
    TRAINER_STATE.get_or_init(|| Mutex::new(DevTrainerState::default()))
}

pub fn toggle_overlay() -> bool {
    if let Ok(mut guard) = state_lock().lock() {
        guard.overlay_open = !guard.overlay_open;
        return guard.overlay_open;
    }
    false
}

pub fn queue_spawn(item_id: &str) {
    if let Ok(mut guard) = state_lock().lock() {
        guard.spawn_queue.push(item_id.to_string());
    }
}

pub fn snapshot_json() -> String {
    if let Ok(guard) = state_lock().lock() {
        serde_json::to_string(&*guard).unwrap_or_else(|_| "{}".to_string())
    } else {
        "{}".to_string()
    }
}

#[cfg(windows)]
pub mod win {
    use super::toggle_overlay;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F8, VK_INSERT};

    static WATCHER_STOP: AtomicBool = AtomicBool::new(false);

    pub fn stop_hotkey_watcher() {
        WATCHER_STOP.store(true, Ordering::SeqCst);
    }

    pub fn spawn_hotkey_watcher() {
        WATCHER_STOP.store(false, Ordering::SeqCst);
        thread::spawn(|| {
            let mut prev_insert = false;
            let mut prev_f8 = false;
            while !WATCHER_STOP.load(Ordering::Relaxed) {
                unsafe {
                    let ins = (GetAsyncKeyState(VK_INSERT.0 as i32) as u16 & 0x8000) != 0;
                    let f8 = (GetAsyncKeyState(VK_F8.0 as i32) as u16 & 0x8000) != 0;
                    if (ins && !prev_insert) || (f8 && !prev_f8) {
                        let _ = toggle_overlay();
                    }
                    prev_insert = ins;
                    prev_f8 = f8;
                }
                thread::sleep(Duration::from_millis(35));
            }
        });
    }
}
