// Block break crumbs: decorative.
fn sunset_terrain_particle() -> std::ops::ControlFlow<()> {
    if crate::sunset::keep_particle("block") {
        std::ops::ControlFlow::Continue(())
    } else {
        std::ops::ControlFlow::Break(())
    }
}
