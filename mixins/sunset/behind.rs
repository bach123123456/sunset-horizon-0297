// A helper thread starts. On Windows `behind_server` itself does nothing, so lower it here.
fn sunset_behind() {
    if HELPERS_BEHIND.load(std::sync::atomic::Ordering::Relaxed) {
        crate::sunset_pool::lower_current();
    }
}
