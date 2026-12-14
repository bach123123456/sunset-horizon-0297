// With remote skins off, only textures already on disk (your own offline skin) load.
fn sunset_skin_download(downloader: &mut Downloader, url: &str) -> std::ops::ControlFlow<Download> {
    if !crate::sunset::config().block_remote_skins {
        return std::ops::ControlFlow::Continue(());
    }
    let cached = texture_hash(url).is_some_and(|hash| {
        let digest: String = skin_location(&hash)["skins/".len()..].to_owned();
        downloader.root.join(&digest[..2]).join(&digest).is_file()
    });
    if cached {
        std::ops::ControlFlow::Continue(())
    } else {
        std::ops::ControlFlow::Break(Download::Failed)
    }
}
