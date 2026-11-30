use super::*;
use crate::config::preferences::Preference;

#[test]
fn nested_agent_tab_names_round_trip_without_changing_other_sidebar_settings() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config-gpui.local.toml");
    let original = "[sidebar]\nsize = 14 # keep\n";
    fs::write(&path, original)?;
    assert!(!Config::parse(original)?.sidebar_style.show_agent_tab_names);
    for show in [true, false] {
        Config::save_preference_path(Preference::SidebarAgentTabNames(show), &path)?;
        let text = fs::read_to_string(&path)?;
        assert!(text.contains("size = 14 # keep"));
        assert_eq!(
            Config::parse(&text)?.sidebar_style.show_agent_tab_names,
            show
        );
    }
    assert!(Config::parse("[sidebar]\nshow_agent_tab_names = 'yes'").is_err());
    Ok(())
}
