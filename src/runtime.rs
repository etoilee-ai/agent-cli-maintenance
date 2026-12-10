//! Build runtimes for synchronous operations; async hosts call through `spawn_blocking`.
pub(crate) fn blocking() -> Result<tokio::runtime::Runtime, crate::Error> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}
