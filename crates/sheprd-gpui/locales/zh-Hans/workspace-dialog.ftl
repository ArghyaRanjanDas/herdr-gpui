workspace-dialog-rename-title = 重命名工作区
workspace-dialog-rename = 重命名
workspace-dialog-rename-note = 编辑工作区名称。
workspace-dialog-new-worktree-title = 新建工作树
workspace-dialog-open-worktree-title = 打开工作树
workspace-dialog-open = 打开
workspace-dialog-new-tab-title = 新建标签页
workspace-dialog-new-tab-note = 为标签页命名，或使用 Herdr 自动分配的编号。
workspace-dialog-new-workspace-title = 新建工作区
workspace-dialog-new-workspace-note = 为工作区命名，或使用 Herdr 自动分配的名称。
workspace-dialog-note-title = 笔记
workspace-dialog-note-note = 此笔记仅保存在 Sheprd 中，与当前检出目录及其分支关联。保存空白内容即可删除。
workspace-dialog-save = 保存
workspace-dialog-force-delete-title = 强制删除工作树？
workspace-dialog-force-remove = 强制移除
workspace-dialog-delete-title = 删除本地工作树？
workspace-dialog-remove = 移除
workspace-dialog-create = 创建
workspace-dialog-create-on = 在{ $host }上创建
workspace-dialog-create-in = 在{ $machine }中创建
workspace-dialog-cancel = 取消
workspace-dialog-waiting = 正在等待…
workspace-dialog-waiting-spoken = 正在等待

workspace-dialog-opens-on = 在{ $host }上打开仓库的主工作树。
workspace-dialog-opens-on-clone = 先将仓库克隆到{ $host }，然后打开主工作树。
workspace-dialog-opens-in = 创建{ $machine }，将仓库克隆到其中并打开。

workspace-dialog-close-note = 将关闭 { $count } 个工作区并终止其中运行的终端。检出目录中的文件和分支会保留。

workspace-dialog-name = 名称
workspace-dialog-branch = 分支
workspace-dialog-lands-in = 首个窗格
workspace-dialog-creates-on = 在{ $host }上从{ $base }创建工作树。此操作不会授予仓库信任权限。
workspace-dialog-creates-on-clone = 先将仓库克隆到{ $host }，再从{ $base }创建工作树。此操作不会授予仓库信任权限。
workspace-dialog-creates-in = 创建{ $machine }并克隆仓库，然后从{ $base }创建工作树。此操作不会授予仓库信任权限。
workspace-dialog-creates-here = 从{ $base }创建此目录。此操作不会授予仓库信任权限。
workspace-dialog-daemon-names = 守护进程会为检出目录命名。
workspace-dialog-daemon-chooses = 守护进程会选择检出目录。
workspace-dialog-host-chooses = { $host }的守护进程会选择检出目录。
workspace-dialog-its-daemon-chooses = 其守护进程会选择检出目录。

workspace-dialog-merged = 拉取请求 #{ $number } 已合并。
workspace-dialog-force-removes = 将强制移除以下检出目录：
workspace-dialog-removes = 将移除以下检出目录：
workspace-dialog-path-pending = 正在等待守护进程确定检出目录…
workspace-dialog-force-note = 已修改和未跟踪的文件（包括子模块中的内容）将被丢弃。分支会保留，对应的 Herdr 工作区会关闭。
workspace-dialog-delete-note = 分支会保留，对应的 Herdr 工作区会关闭。
workspace-dialog-archive-checking = 正在查找归档脚本…
workspace-dialog-archive-failed = 归档脚本无法运行：{ $error }
workspace-dialog-archive-trusted = 将先在新标签页中运行仓库的归档脚本。脚本成功后才会移除检出目录。
workspace-dialog-archive-untrusted = 此仓库包含归档脚本。你可以在运行前查看脚本。

workspace-dialog-job-waiting = { $status } 关闭此窗口后，操作仍会继续。
workspace-dialog-daemon-waiting = 正在等待守护进程。关闭此窗口后，操作仍会继续。

workspace-dialog-remove-failed = 移除工作树失败：{ $error }
workspace-dialog-unexpected = 守护进程返回了意外响应。请检查当前工作区的状态后再试。
workspace-dialog-setup-failed = 设置脚本未能启动：{ $error }
workspace-dialog-backend = 后端
workspace-dialog-backend-t3 = T3 Code
workspace-dialog-t3-pair = T3 Code 会在此工作树中打开一个会话。在所选主机上运行 sheprd-t3 pair --token-file ~/.sheprd-t3-token 完成配对。
