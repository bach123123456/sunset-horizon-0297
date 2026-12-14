// The "I'm playing" ping never starts.
fn sunset_heartbeat() -> std::ops::ControlFlow<()> {
    std::ops::ControlFlow::Break(())
}
