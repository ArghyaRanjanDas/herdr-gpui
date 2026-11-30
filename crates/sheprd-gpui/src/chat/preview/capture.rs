use super::*;

/// Saves a picture of the window to `path`.
pub(super) async fn save(
    handle: WindowHandle<SheprdWindow>,
    path: &std::path::Path,
    cx: &mut AsyncApp,
) -> Result<()> {
    #[cfg(feature = "mockup")]
    {
        let pixels = handle.update(cx, |_, window, _| window.render_to_image())??;
        let path = path.to_owned();
        cx.background_spawn(async move { pixels.save(&path) })
            .await
            .context("saving native fixture screenshot")?;
        Ok(())
    }
    #[cfg(not(feature = "mockup"))]
    {
        let _ = (handle, path, cx);
        bail!(
            "native screenshot capture requires the mockup feature; capture the test window externally"
        );
    }
}
