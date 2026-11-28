//! Labs: experimental and developer `[features]` flags separated from General,
//! plus the MCP server client-config helper.
// i18n: migrated
use super::{SettingsWindow, ui};
use crate::{
    config::{Feature, preferences::Preference},
    i18n::{self, fl},
};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(in crate::settings_window) fn render_labs(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let flags: Vec<_> = Feature::ALL
            .iter()
            .copied()
            .filter(|feature| !feature.is_cloud())
            .collect();
        let mcp_row = self.mcp_rows(cx);
        let total = flags.len() + usize::from(mcp_row.is_some());
        let mut card = ui::card(theme);
        for (index, feature) in flags.into_iter().enumerate() {
            let mut row = self.feature_row(feature, cx);
            if index + 1 == total {
                row = row.last();
            }
            card = card.child(row);
        }
        if let Some(mcp) = mcp_row {
            card = card.child(mcp.last());
        }
        div()
            .flex()
            .flex_col()
            .child(ui::section(
                theme,
                &fl!("settings-general-section-features"),
                None,
            ))
            .child(card)
    }

    pub(in crate::settings_window) fn feature_row(
        &self,
        feature: Feature,
        cx: &mut Context<Self>,
    ) -> ui::Row {
        let id = feature.setting_id();
        let on = self.config.features.enabled(feature);
        ui::row(&self.theme, id, i18n::message(feature.message(), &[]))
            .description(i18n::message(feature.description_message(), &[]))
            .switch(self.preference_toggle(
                format!("{id}-toggle"),
                on,
                Preference::Feature(feature, !on),
                cx,
            ))
    }

    /// A button copying what MCP clients such as Claude Desktop and
    /// Cursor read to start the MCP server, usable while it is on. The
    /// text names this executable, which is looked up off the UI thread when
    /// the button is pressed, never while drawing.
    #[cfg(feature = "mcp")]
    fn mcp_rows(&self, cx: &mut Context<Self>) -> Option<ui::Row> {
        let id = "general-mcp-config";
        let on = self.config.features.mcp;
        let mut button = ui::button(
            &self.theme,
            format!("{id}-button"),
            fl!("mcp-settings-copy-button"),
            on,
        );
        if on {
            button = button.on_click(cx.listener(|_, _, _, cx| copy_mcp_config(cx)));
        }
        let row = ui::row(&self.theme, id, fl!("mcp-settings-copy"))
            .description(fl!("mcp-settings-copy-description"))
            .control(button);
        Some(if on {
            row
        } else {
            row.disabled(fl!("mcp-settings-copy-off"))
        })
    }

    #[cfg(not(feature = "mcp"))]
    fn mcp_rows(&self, _: &mut Context<Self>) -> Option<ui::Row> {
        None
    }
}

/// Puts the MCP client setup on the pasteboard once it is built.
#[cfg(feature = "mcp")]
fn copy_mcp_config(cx: &mut Context<SettingsWindow>) {
    let work = cx
        .background_executor()
        .spawn(async { crate::mcp::client_config() });
    cx.spawn(async move |_, cx| {
        if let Some(config) = work.await {
            cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(config)));
        }
    })
    .detach();
}
