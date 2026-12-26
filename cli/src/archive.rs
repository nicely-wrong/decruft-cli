use anyhow::{Context, Result};
use std::path::PathBuf;

pub async fn stream_tar_gz_paths(
    root: PathBuf,
    selected: Vec<PathBuf>,
) -> Result<(
    usize,
    reqwest::Body,
    tokio::task::JoinHandle<Result<usize>>,
)> {
    let count = selected.len();
    let (reader, writer) = tokio::io::duplex(64 * 1024);

    let task = tokio::task::spawn_blocking(move || {
        let encoder = flate2::write::GzEncoder::new(
            tokio_util::io::SyncIoBridge::new(writer),
            flate2::Compression::default(),
        );
        let mut archive = tar::Builder::new(encoder);
        archive.sparse(false);
        archive.follow_symlinks(false);
        for relative in &selected {
            let tar_name = relative.to_string_lossy().replace('\\', "/");
            archive
                .append_path_with_name(root.join(relative), tar_name)
                .with_context(|| format!("Archiving {}", relative.display()))?;
        }
        archive.into_inner()?.finish()?;
        Ok(selected.len())
    });

    Ok((
        count,
        reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(reader)),
        task,
    ))
}
