# The title bar: travel through the window's history, the sidebar toggle,
# the account button, and the window controls Linux and Windows draw.

titlebar-back = Back
titlebar-forward = Forward
# The button that shows or hides the sidebar, as a screen reader names it.
titlebar-sidebar = Sidebar
# The button that shows or hides the details pane beside the terminals.
titlebar-details = Details
# The account picture's button; the second while an account needs signing
# in again.
titlebar-accounts = Accounts
titlebar-accounts-attention = Accounts, needs attention
titlebar-minimize = Minimize
titlebar-maximize = Maximize
# Maximize's name while the window is maximized.
titlebar-restore = Restore
titlebar-close = Close
# Beside the Git button: the branch has commits and no pull request yet.
titlebar-unopened = { $commits ->
        [one] 1 commit, no PR
       *[other] { $commits } commits, no PR
    }
# A worktree build's banner: the pull request its branch belongs to.
titlebar-pull-request = PR #{ $number }
# The clickable chip showing the issue, pull request, or task the active space
# or tab was created from; $identifier is its number or ID (such as "#377") and
# $title is its title.
titlebar-origin-tooltip = Created from { $identifier }: { $title }
titlebar-origin-tooltip-id = Created from { $identifier }
