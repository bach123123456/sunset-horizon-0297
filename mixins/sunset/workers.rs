// The game asks how many chunk workers to start: no more than Sunset's limit.
fn sunset_workers(value: usize) -> usize {
    crate::sunset::config().cap_workers(value)
}
