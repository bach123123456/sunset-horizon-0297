// A section is about to be meshed: the governor may hold this worker back briefly.
fn sunset_gate() {
    horizon_threads::sunset_pool::gate();
}
