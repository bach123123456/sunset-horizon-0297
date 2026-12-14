// The game's frame-rate limit, lowered while the window is in the background.
fn sunset_framerate(value: i32, game: &crate::game::Game<'_>) -> i32 {
    crate::game::sunset_game::framerate(game, value)
}
