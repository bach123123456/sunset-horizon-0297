// The window's side of Sunset, added to the game as `crate::game::sunset_game`.

use super::{Game, Screen};
use horizon_client::{chat::ChatSource, sunset, text::Text};
use horizon_threads::sunset_pool as pool;
use std::cell::RefCell;
use std::time::Instant;

struct State {
    governor: sunset::Governor,
    start: Option<Instant>,
    last: Option<Instant>,
}

thread_local! {
    // The window's game runs on one thread.
    static STATE: RefCell<State> = const {
        RefCell::new(State { governor: sunset::Governor::new(), start: None, last: None })
    };
}

/// Scripted runs keep their own settings and pace.
fn automated(game: &Game<'_>) -> bool {
    game.options.benchmark.is_some() || game.control.is_some()
}

pub(crate) fn frame(game: &mut Game<'_>) {
    let first = STATE.with(|s| s.borrow().start.is_none());
    if first {
        // Four cores: Horizon raises no thread itself (`favour_current`).
        pool::raise_current();
        if !sunset::config().preset_applied && !automated(game) {
            apply_preset(game);
        }
    }
    let config = sunset::config();
    let playing = game.title.is_none() && game.screen == Screen::Playing;
    let now = Instant::now();
    let cap = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let start = *s.start.get_or_insert(now);
        let frame_ms = s
            .last
            .replace(now)
            .map_or(0.0, |last| (now - last).as_secs_f32() * 1000.0);
        let cap = s.governor.frame(
            config.workers as usize,
            playing,
            (now - start).as_secs_f64(),
            frame_ms,
        );
        if config.governor { cap } else { 0 }
    });
    pool::set_cap(cap);
}

pub(crate) fn framerate(game: &Game<'_>, limit: i32) -> i32 {
    if automated(game) {
        return limit;
    }
    let minimized = game
        .window
        .as_ref()
        .is_some_and(|w| w.is_minimized().unwrap_or(false));
    sunset::frame_limit(
        &sunset::config(),
        limit,
        game.focused,
        minimized,
        game.title.is_none(),
    )
}

/// Writes the low-end preset into the game's options. The files as they were are kept
/// beside them as `*.before-sunset` (the first time only).
fn apply_preset(game: &mut Game<'_>) {
    let options = Game::options_path();
    for name in ["options.txt", "horizon-graphics.txt"] {
        let from = options.with_file_name(name);
        let to = options.with_file_name(format!("{name}.before-sunset"));
        if from.is_file()
            && !to.exists()
            && let Err(e) = std::fs::copy(&from, &to)
        {
            log::warn!("Sunset: preset not applied, could not back up {name}: {e}");
            return;
        }
    }
    let s = &mut game.settings;
    s.graphics_preset = "custom".into();
    s.render_distance = s.render_distance.min(8);
    s.simulation_distance = s.simulation_distance.min(6);
    s.clouds = "false".into();
    // All: Sunset's own budget thins them and keeps the combat ones.
    s.particles = 0;
    s.entity_shadows = false;
    s.biome_blend = 0;
    s.mipmap_levels = 2;
    s.weather_radius = 3;
    s.chunk_fade = 0.0;
    s.vignette = false;
    s.cutout_leaves = false;
    s.improved_transparency = false;
    s.menu_blur = 0;
    s.vsync = false;
    let g = &mut s.horizon;
    g.sky = false;
    g.fog = false;
    g.weather = false;
    g.animated_textures = false;
    g.cave_culling = true;
    g.entity_culling = true;
    g.lod_distance = 0;
    g.chunk_updates = 4;
    g.upload_budget_kib = 512;
    g.resolution_scale = 75;
    g.fxaa = false;
    game.apply_settings();
    game.settings.save(&options);
    let mut config = sunset::config();
    config.preset_applied = true;
    sunset::set_config(config);
}

fn say(game: &mut Game<'_>, line: &str) {
    let focused = game.screen == Screen::Chat;
    game.ui.chat.add(
        &game.gui.atlas,
        Text::literal(line),
        None,
        ChatSource::Client,
        game.ticks,
        focused,
    );
}

/// Whether `message` was a `/sunset` command, which is then done.
pub(crate) fn command(game: &mut Game<'_>, message: &str) -> bool {
    let Some(cmd) = sunset::parse_cmd(message) else {
        return false;
    };
    game.ui.chat.add_recent(message);
    let config = sunset::config();
    match cmd {
        sunset::Cmd::Status => {
            let (ema, cuts) =
                STATE.with(|s| (s.borrow().governor.ema_ms, s.borrow().governor.cuts));
            let cap = pool::cap();
            say(
                game,
                &format!(
                    "Sunset {}: workers {} (cap now {}, {} waiting), stutter cuts {cuts}, avg frame {ema:.1} ms",
                    sunset::VERSION,
                    config.workers,
                    if cap == 0 {
                        "none".into()
                    } else {
                        cap.to_string()
                    },
                    pool::waiting(),
                ),
            );
            say(
                game,
                &format!(
                    "background {} FPS, minimized {} FPS, particles 1 in {}, remote skins {}",
                    config.background_fps,
                    config.minimized_fps,
                    config.particle_every,
                    if config.block_remote_skins {
                        "blocked"
                    } else {
                        "allowed"
                    },
                ),
            );
        }
        sunset::Cmd::Help => {
            for line in sunset::HELP {
                say(game, line);
            }
        }
        sunset::Cmd::Preset => {
            apply_preset(game);
            say(game, "Sunset: low-end preset applied.");
        }
        sunset::Cmd::Reset => {
            // The preset stays as the player has it now; only Sunset's own settings reset.
            let mut defaults = sunset::Config::DEFAULT;
            defaults.preset_applied = true;
            sunset::set_config(defaults);
            say(game, "Sunset: settings back to their defaults.");
        }
        sunset::Cmd::Set(key, value) => match sunset::with_setting(config, key, &value) {
            Some(next) => {
                let saved = sunset::set_config(next);
                say(
                    game,
                    &format!(
                        "Sunset: {key} = {value}{}",
                        if saved {
                            ""
                        } else {
                            " (could not write sunset.txt)"
                        }
                    ),
                );
            }
            None => say(game, "Sunset: that value is not accepted."),
        },
        sunset::Cmd::Error => say(game, "Sunset: unknown command, see /sunset help"),
    }
    true
}
