// A head or profile that would be looked up online: answer "no profile" at once.
fn sunset_profile_lookup() -> std::ops::ControlFlow<Resolve> {
    if crate::sunset::config().block_remote_skins {
        std::ops::ControlFlow::Break(Resolve::Done(None))
    } else {
        std::ops::ControlFlow::Continue(())
    }
}
