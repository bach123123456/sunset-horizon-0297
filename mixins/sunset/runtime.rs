// Sunset's plain logic, added to the game's library as `horizon_client::sunset`, and the
// Cargo library so `cargo test` runs it without a game. Only std.

use std::path::Path;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU32, Ordering};

pub const VERSION: &str = "0.4.0";
/// Beside options.txt, in the game folder.
pub const FILE: &str = "sunset.txt";

// ── Settings ─────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Chunk workers the game starts (applies at the next start). 1..=8.
    pub workers: u32,
    /// Hold workers back after a stutter.
    pub governor: bool,
    /// Frame cap for an unfocused window with a world open; 0 is none.
    pub background_fps: u32,
    /// Frame cap for a minimised window; 0 is none.
    pub minimized_fps: u32,
    /// Keep one decorative particle in this many; 1 keeps all, 0 none.
    pub particle_every: u32,
    /// Never fetch skins or profiles from the network.
    pub block_remote_skins: bool,
    /// The graphics preset was written into the game's options once.
    pub preset_applied: bool,
}

impl Config {
    pub const DEFAULT: Self = Self {
        workers: 2,
        governor: true,
        background_fps: 15,
        minimized_fps: 5,
        particle_every: 10,
        block_remote_skins: true,
        preset_applied: false,
    };

    /// `key=value` lines; missing or bad values keep their defaults.
    pub fn parse(text: &str) -> Self {
        let mut c = Self::DEFAULT;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            let number =
                |low: u32, high: u32| value.parse().ok().filter(|n| (low..=high).contains(n));
            match key.trim() {
                "workers" => c.workers = number(1, 8).unwrap_or(c.workers),
                "governor" => c.governor = parse_bool(value).unwrap_or(c.governor),
                "background_fps" => c.background_fps = number(0, 260).unwrap_or(c.background_fps),
                "minimized_fps" => c.minimized_fps = number(0, 260).unwrap_or(c.minimized_fps),
                "particle_every" => c.particle_every = number(0, 1000).unwrap_or(c.particle_every),
                "block_remote_skins" => {
                    c.block_remote_skins = parse_bool(value).unwrap_or(c.block_remote_skins)
                }
                "preset_applied" => {
                    c.preset_applied = parse_bool(value).unwrap_or(c.preset_applied)
                }
                _ => {}
            }
        }
        c
    }

    pub fn serialize(&self) -> String {
        format!(
            "workers={}\ngovernor={}\nbackground_fps={}\nminimized_fps={}\nparticle_every={}\nblock_remote_skins={}\npreset_applied={}\n",
            self.workers,
            on_off(self.governor),
            self.background_fps,
            self.minimized_fps,
            self.particle_every,
            on_off(self.block_remote_skins),
            on_off(self.preset_applied),
        )
    }

    /// The game's own worker count, held to Sunset's limit.
    pub fn cap_workers(&self, game: usize) -> usize {
        game.min(self.workers as usize).max(1)
    }
}

pub fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "on" | "true" => Some(true),
        "off" | "false" => Some(false),
        _ => None,
    }
}

pub fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

static CONFIG: RwLock<Option<Config>> = RwLock::new(None);

/// The settings, read from `sunset.txt` the first time.
pub fn config() -> Config {
    if let Some(c) = *CONFIG.read().unwrap_or_else(|e| e.into_inner()) {
        return c;
    }
    let read = std::fs::read_to_string(FILE)
        .map(|t| Config::parse(&t))
        .unwrap_or(Config::DEFAULT);
    *CONFIG
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert(read)
}

/// Keeps `c` and writes it; whether the file was written.
pub fn set_config(c: Config) -> bool {
    *CONFIG.write().unwrap_or_else(|e| e.into_inner()) = Some(c);
    std::fs::write(Path::new(FILE), c.serialize()).is_ok()
}

// ── Particle budget ──────────────────────────────────────────────────────────

/// Particles that tell a fighter something: always kept.
const IMPORTANT: [&str; 13] = [
    "crit",
    "enchanted_hit",
    "damage_indicator",
    "sweep_attack",
    "effect",
    "instant_effect",
    "entity_effect",
    "witch",
    "totem_of_undying",
    "explosion",
    "explosion_emitter",
    "dragon_breath",
    "sonic_boom",
];

static DECORATIVE: AtomicU32 = AtomicU32::new(0);

/// Whether the particle numbered `count` of the decorative ones is made.
pub fn keeps(name: &str, count: u32, every: u32) -> bool {
    IMPORTANT.contains(&name) || (every != 0 && count.is_multiple_of(every))
}

pub fn keep_particle(name: &str) -> bool {
    if IMPORTANT.contains(&name) {
        return true;
    }
    let count = DECORATIVE.fetch_add(1, Ordering::Relaxed);
    keeps(name, count, config().particle_every)
}

// ── Background FPS ───────────────────────────────────────────────────────────

/// The lower of the game's limit and Sunset's for a window nobody is using.
pub fn frame_limit(c: &Config, game: i32, focused: bool, minimized: bool, in_world: bool) -> i32 {
    let cap = if minimized && c.minimized_fps > 0 {
        c.minimized_fps
    } else if !focused && in_world && c.background_fps > 0 {
        c.background_fps
    } else {
        return game;
    };
    game.min(cap as i32)
}

// ── Worker governor ──────────────────────────────────────────────────────────

const STUTTER_RATIO: f32 = 2.0;
const STUTTER_MARGIN_MS: f32 = 8.0;
const STUTTER_FLOOR_MS: f32 = 20.0;
const CUT_COOLDOWN_S: f64 = 0.5;
const RAISE_AFTER_S: f64 = 4.0;
const EMA_ALPHA: f32 = 0.05;

/// Starts with every worker; one fewer after a stutter, one more after smooth seconds.
#[derive(Clone, Copy, Debug)]
pub struct Governor {
    /// Workers allowed to mesh now; 0 until the first frame.
    pub cap: usize,
    pub ema_ms: f32,
    pub cuts: u32,
    smooth_since: f64,
    last_cut: f64,
}

impl Governor {
    pub const fn new() -> Self {
        Self {
            cap: 0,
            ema_ms: 0.0,
            cuts: 0,
            smooth_since: 0.0,
            last_cut: f64::NEG_INFINITY,
        }
    }

    pub fn is_stutter(&self, frame_ms: f32) -> bool {
        self.ema_ms > 0.0
            && frame_ms >= STUTTER_FLOOR_MS
            && frame_ms > self.ema_ms * STUTTER_RATIO
            && frame_ms > self.ema_ms + STUTTER_MARGIN_MS
    }

    /// One frame: the cap for the pool, 0 for none. Menus get every worker.
    pub fn frame(&mut self, workers: usize, playing: bool, now: f64, frame_ms: f32) -> usize {
        let workers = workers.max(1);
        if !playing {
            return 0;
        }
        if self.cap == 0 {
            self.cap = workers;
            self.smooth_since = now;
        }
        self.cap = self.cap.min(workers);
        if frame_ms.is_finite() && frame_ms > 0.0 {
            if self.is_stutter(frame_ms) {
                if now - self.last_cut >= CUT_COOLDOWN_S && self.cap > 1 {
                    self.cap -= 1;
                    self.cuts += 1;
                    self.last_cut = now;
                }
                self.smooth_since = now;
            } else {
                self.ema_ms = if self.ema_ms == 0.0 {
                    frame_ms
                } else {
                    self.ema_ms + (frame_ms - self.ema_ms) * EMA_ALPHA
                };
                if now - self.smooth_since >= RAISE_AFTER_S {
                    self.cap = (self.cap + 1).min(workers);
                    self.smooth_since = now;
                }
            }
        }
        if self.cap >= workers { 0 } else { self.cap }
    }
}

impl Default for Governor {
    fn default() -> Self {
        Self::new()
    }
}

// ── /sunset ──────────────────────────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
pub enum Cmd {
    Status,
    Help,
    Preset,
    Reset,
    Set(&'static str, String),
    Error,
}

/// `None`: not a `/sunset` command.
pub fn parse_cmd(message: &str) -> Option<Cmd> {
    let mut words = message.strip_prefix('/')?.split_whitespace();
    if words.next()? != "sunset" {
        return None;
    }
    let args: Vec<&str> = words.collect();
    let set = |key: &'static str, value: &str| Cmd::Set(key, value.to_owned());
    Some(match args.as_slice() {
        [] | ["status"] => Cmd::Status,
        ["help"] => Cmd::Help,
        ["preset"] => Cmd::Preset,
        ["reset"] => Cmd::Reset,
        ["workers", v] => set("workers", v),
        ["governor", v] => set("governor", v),
        ["bgfps", v] => set("background_fps", v),
        ["minfps", v] => set("minimized_fps", v),
        ["particles", v] => set("particle_every", v),
        ["skins", "block"] => set("block_remote_skins", "on"),
        ["skins", "allow"] => set("block_remote_skins", "off"),
        _ => Cmd::Error,
    })
}

/// `c` with one setting changed; `None` for a value the setting refuses.
pub fn with_setting(c: Config, key: &str, value: &str) -> Option<Config> {
    let value = match (key, value) {
        ("background_fps" | "minimized_fps", "off") => "0",
        _ => value,
    };
    let valid = match key {
        "governor" | "block_remote_skins" => parse_bool(value).is_some(),
        "workers" => value.parse().is_ok_and(|n: u32| (1..=8).contains(&n)),
        "particle_every" => value.parse().is_ok_and(|n: u32| n <= 1000),
        _ => value.parse().is_ok_and(|n: u32| n <= 260),
    };
    valid.then(|| Config::parse(&format!("{}{key}={value}\n", c.serialize())))
}

pub const HELP: [&str; 4] = [
    "/sunset | /sunset preset | /sunset reset",
    "/sunset workers <1-8> (restart) | governor <on|off>",
    "/sunset bgfps <N|off> | minfps <N|off>",
    "/sunset particles <keep 1 in N, 0 = none> | skins <block|allow>",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_survive_bad_values() {
        let c = Config {
            workers: 1,
            governor: false,
            background_fps: 0,
            minimized_fps: 1,
            particle_every: 0,
            block_remote_skins: false,
            preset_applied: true,
        };
        assert_eq!(Config::parse(&c.serialize()), c);
        assert_eq!(
            Config::parse("workers=99\ngovernor=banana\n"),
            Config::DEFAULT
        );
    }

    #[test]
    fn workers_are_only_lowered() {
        assert_eq!(Config::DEFAULT.cap_workers(3), 2);
        assert_eq!(Config::DEFAULT.cap_workers(1), 1);
    }

    #[test]
    fn combat_particles_stay_and_a_tenth_of_the_rest() {
        assert!(keeps("crit", 3, 10) && keeps("totem_of_undying", 3, 0));
        let kept = (0..100).filter(|&n| keeps("smoke", n, 10)).count();
        assert_eq!(kept, 10);
        assert!(!keeps("smoke", 0, 0));
    }

    #[test]
    fn background_caps_only_lower_the_games_limit() {
        let c = Config::DEFAULT;
        assert_eq!(frame_limit(&c, 120, true, false, true), 120);
        assert_eq!(frame_limit(&c, 120, false, false, true), 15);
        assert_eq!(frame_limit(&c, 120, false, false, false), 120);
        assert_eq!(frame_limit(&c, 120, false, true, true), 5);
        assert_eq!(frame_limit(&c, 10, false, false, true), 10);
    }

    #[test]
    fn a_stutter_takes_a_worker_and_smooth_seconds_give_it_back() {
        let mut g = Governor::new();
        for i in 0..100 {
            assert_eq!(g.frame(2, true, i as f64 * 0.01, 10.0), 0);
        }
        assert_eq!(g.frame(2, true, 1.1, 60.0), 1);
        assert_eq!(g.frame(2, false, 1.2, 60.0), 0);
        assert_eq!(g.frame(2, true, 6.0, 10.0), 0);
        assert_eq!(g.cuts, 1);
    }

    #[test]
    fn commands_parse() {
        assert_eq!(parse_cmd("hello"), None);
        assert_eq!(parse_cmd("/sunsets"), None);
        assert_eq!(parse_cmd("/sunset"), Some(Cmd::Status));
        assert_eq!(
            parse_cmd("/sunset bgfps off"),
            Some(Cmd::Set("background_fps", "off".into()))
        );
        let c = with_setting(Config::DEFAULT, "background_fps", "off").unwrap();
        assert_eq!(c.background_fps, 0);
        assert_eq!(with_setting(c, "workers", "0"), None);
    }
}
