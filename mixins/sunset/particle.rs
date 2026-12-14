// A new particle: combat particles always, only a share of the decorative ones.
fn sunset_particle(options: &ParticleOptions) -> std::ops::ControlFlow<()> {
    if crate::sunset::keep_particle(options.ty.name()) {
        std::ops::ControlFlow::Continue(())
    } else {
        std::ops::ControlFlow::Break(())
    }
}
