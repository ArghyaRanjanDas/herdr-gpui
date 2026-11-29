//! Only an authenticated device can fetch a file published on this host.
use super::{ApiError, Device, Shared};
use crate::app::shared_files;
use axum::{
    body::Body,
    extract::{Path, State},
    http::header,
    response::{IntoResponse as _, Response},
};
use tokio::io::AsyncReadExt as _;

pub(super) async fn download(
    _: Device,
    State(state): State<Shared>,
    Path(key): Path<String>,
) -> Result<Response, ApiError> {
    let path = shared_files::resolve(state.auth().state_dir(), &key).ok_or(ApiError::NotFound)?;
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let meta = file.metadata().await.map_err(|_| ApiError::NotFound)?;
    if !shared_files::available(&meta) {
        return Err(ApiError::NotFound);
    }
    let chunks = futures_lite::stream::try_unfold(file.take(meta.len()), |mut file| async move {
        let mut bytes = vec![0; 64 * 1024];
        let n = file.read(&mut bytes).await?;
        bytes.truncate(n);
        Ok::<_, std::io::Error>((n != 0).then_some((bytes, file)))
    });
    Ok((
        [
            (header::CONTENT_LENGTH, meta.len().to_string()),
            (header::CONTENT_TYPE, "application/octet-stream".into()),
            (header::CONTENT_DISPOSITION, "attachment".into()),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        Body::from_stream(chunks),
    )
        .into_response())
}
