# Settings > Sidebar: what the page shows beyond the rows search finds,
# whose titles are in settings.ftl. Host names are data.

settings-sidebar-section-layout = レイアウト
settings-sidebar-section-spacing = 間隔
settings-sidebar-activity-bar-title = アクティビティバーを表示
settings-sidebar-activity-bar-hint = ウインドウの左端にあるアイコンの列です。「Workspaces」「Overview」「Pull requests」「Issues」「Security」「Automations」「Ports」「Usage」「Traces」を切り替えます。
settings-sidebar-automations-title = オートメーションを表示
settings-sidebar-ports-count-title = 「Ports」にサーバー数を表示
settings-sidebar-ports-count-hint = このコンピュータで実行中のサーバーの数を、アクティビティバーの「Ports」アイコンに表示します。オンの場合、「Ports」セクションが閉じている間、Sheprd は 30 秒ごとにこのコンピュータのポートを一覧取得します。
settings-sidebar-auto-workspace-groups-title = フォルダを自動でグループ化
settings-sidebar-auto-workspace-groups-hint = 開いているフォルダの中で 2 つの Git プロジェクト（またはフォルダ名とアンダースコアで始まる名前のプロジェクト 2 つ）も開いていると、そのフォルダが折りたためるグループの見出しになります。オフの場合、[sidebar] workspace_groups に記載したフォルダだけがプロジェクトをグループ化します。
settings-sidebar-automations-hint = アクティビティバーの「Automations」セクションです。オフの場合、Sheprd はどのホストのオートメーションデーモンも読み取らず、起動もしません。
settings-sidebar-agents-header-hint = 並べ替えの切り替えがある「Agents」のタイトル行です。非表示の場合、並び順は Herdr の ui.agent_panel_sort に従います。ただし、プラグインがエージェントビューを設定している場合、この行は残ります。

## Choices.

settings-sidebar-select-row = 行
settings-sidebar-select-group = ホストグループ
settings-sidebar-select-group-dim = グループ（ほかは淡色表示）
settings-sidebar-footer-always = 常に表示
settings-sidebar-footer-auto = 自動
settings-sidebar-footer-never = 表示しない
settings-sidebar-counts-pull-request = プルリクエスト
settings-sidebar-counts-local = 未コミット
settings-sidebar-placement-panel = 独立したセクション
settings-sidebar-placement-nested = ワークスペースの下
settings-sidebar-agent-tab-names = スペースにタブ名を表示
settings-sidebar-agent-tab-names-description = ワークスペースの下に表示するエージェントに、対応するタブ名を添えます。

## Host colours.

settings-sidebar-hosts-empty = ホストに接続すると色を設定できます。
settings-sidebar-host-tint = ホストの見出しと、そのワークスペース、ワークツリー、エージェントに色を付けます。
settings-sidebar-host-uncoloured = 接続済み。色は未設定です。
settings-sidebar-host-offline = 未接続です。
# The hex field of a host with no colour.
