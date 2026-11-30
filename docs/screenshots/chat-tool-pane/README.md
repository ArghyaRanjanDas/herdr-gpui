# Chat tool activity pane

macOS captures of the native chat renderer's tool activity pane during a
working turn. The conversation and calls are synthetic; no personal session is
included.

- [Before](before.png): a plain count, text tabs, one `Run` group for every
  command, and states written as `failed · running`.
- [By tool, light](light.png): the card header counts running, failed, and
  done calls beside a small By tool / Timeline pill; commands group by program,
  and a leading `cd DIR &&` shows as a folder tag.
- [By tool, dark](dark.png).
- [Timeline](timeline.png): the running call is tinted and shows its time.
- [Narrow window](narrow.png).

Close-ups of the pane alone, cropped from the captures above:
[before](pane-before.png), [light](pane-light.png), [dark](pane-dark.png),
[Timeline](pane-timeline.png), and [narrow](pane-narrow.png).

Build the fixture with:

```sh
cargo build --locked -p sheprd-gpui --bin sheprd --features integration-test,mockup
```

Run it with `HERDR_TEST_RICH_CHAT=tool-pane`, `HERDR_TEST_RICH_CHAT_WORKING=1`,
`HERDR_TEST_RICH_CHAT_CAPTURE=/absolute/output.png`, and `--sidebar-test`. Set
`HERDR_TEST_RICH_CHAT_THEME=light` or `HERDR_TEST_RICH_CHAT_SIZE=narrow` for
the other variants. Use private `HOME`, `XDG_CONFIG_HOME`, `XDG_STATE_HOME`,
and `HERDR_CONFIG_PATH` when capturing. The before capture came from the same
fixture with the previous pane code, and the timeline capture from a build
whose pane opened in Timeline. No VM or installed app was changed.
