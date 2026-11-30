package org.sheprd.remote.ui.github

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.OpenInNew
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Sort
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.PullRequestDetail
import org.sheprd.github.PullRequestFilter
import org.sheprd.github.PullRequestSort
import org.sheprd.model.Home
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.PullRequestPill
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.theme.SheprdColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PullRequestsScreen(
    fleet: FleetController,
    onOpenGitHubSettings: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val context = LocalContext.current

    var query by remember { mutableStateOf("") }
    var filter by remember { mutableStateOf(PullRequestFilter()) }
    var sort by remember { mutableStateOf(PullRequestSort.UPDATED) }
    var showSortMenu by remember { mutableStateOf(false) }
    var selectedPr by remember { mutableStateOf<GitHubPullSummary?>(null) }

    LaunchedEffect(Unit) { fleet.refreshPullRequests() }

    selectedPr?.let { pr ->
        PullRequestDetailView(
            fleet = fleet,
            pr = pr,
            onBack = { selectedPr = null },
            onOpenBrowser = { openWebLink(context, pr.url, settings.linkOpening) },
        )
        return
    }

    val shown = remember(state.pullRequests, filter, query, sort) {
        state.pullRequests?.filtered(filter)?.matching(query)?.sorted(sort)
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("Pull Requests", fontWeight = FontWeight.SemiBold) },
            actions = {
                Box {
                    IconButton(onClick = { showSortMenu = true }) { Icon(Icons.Default.Sort, contentDescription = "Sort") }
                    DropdownMenu(expanded = showSortMenu, onDismissRequest = { showSortMenu = false }) {
                        PullRequestSort.entries.forEach { s ->
                            DropdownMenuItem(
                                text = { Text(s.label, fontWeight = if (s == sort) FontWeight.Bold else null) },
                                onClick = { sort = s; showSortMenu = false },
                            )
                        }
                    }
                }
                IconButton(onClick = { fleet.refreshPullRequests() }) {
                    Icon(Icons.Default.Refresh, contentDescription = "Refresh")
                }
            },
        )

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("Title, repository, author, branch") },
            leadingIcon = { Icon(Icons.Default.Search, contentDescription = null) },
            singleLine = true,
            shape = MaterialTheme.shapes.large,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        )

        LazyRow(
            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item {
                FilterChip(
                    selected = filter.onlyFailing,
                    onClick = { filter = filter.copy(onlyFailing = !filter.onlyFailing) },
                    label = { Text("Needs attention") },
                )
            }
            item {
                FilterChip(
                    selected = !filter.includeDrafts,
                    onClick = { filter = filter.copy(includeDrafts = !filter.includeDrafts) },
                    label = { Text("Hide drafts") },
                )
            }
            val owners = state.pullRequests?.owners.orEmpty()
            items(owners) { owner ->
                FilterChip(
                    selected = filter.owner == owner,
                    onClick = { filter = filter.copy(owner = if (filter.owner == owner) null else owner) },
                    label = { Text(owner) },
                )
            }
        }

        when {
            state.pullRequestsLoading && shown == null -> {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            }

            shown == null -> {
                Column(
                    modifier = Modifier.fillMaxSize().padding(32.dp),
                    verticalArrangement = Arrangement.Center,
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text("Connect GitHub", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "Sign in with GitHub or enable token leasing on a paired computer to view your open pull requests and review requests here.",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Spacer(Modifier.height(16.dp))
                    Button(onClick = onOpenGitHubSettings) { Text("GitHub Settings") }
                }
            }

            else -> {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (state.pullRequestsError != null) {
                        item {
                            Text(
                                "GitHub could not be refreshed: ${state.pullRequestsError}",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.error,
                            )
                        }
                    }
                    if (shown.reviewRequested.isNotEmpty()) {
                        item { Text("Review requested (${shown.reviewRequested.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                        items(shown.reviewRequested, key = { "req:${it.id}" }) { pr ->
                            PullRequestRowCard(pr, showAuthor = true) { selectedPr = pr }
                        }
                    }
                    if (shown.mine.isNotEmpty()) {
                        item { Text("Mine (${shown.mine.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                        items(shown.mine, key = { "mine:${it.id}" }) { pr ->
                            PullRequestRowCard(pr, showAuthor = false) { selectedPr = pr }
                        }
                    }
                    if (shown.mine.isEmpty() && shown.reviewRequested.isEmpty()) {
                        item {
                            Text("No matching pull requests.", color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 24.dp))
                        }
                    }
                    item { Spacer(Modifier.height(64.dp)) }
                }
            }
        }
    }
}

@Composable
private fun PullRequestRowCard(
    pr: GitHubPullSummary,
    showAuthor: Boolean,
    onClick: () -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onClick),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    pr.fullRepo,
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                PullRequestPill(Home.PullRequest(pr.number, pr.url, pr.tone))
            }
            Text(pr.title, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                if (showAuthor && pr.author.isNotEmpty()) {
                    Text("@${pr.author}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (pr.branch.isNotEmpty()) {
                    Text(pr.branch, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace), color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                }
                Text("+${pr.additions}", color = SheprdColors.PrReady, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
                Text("-${pr.deletions}", color = SheprdColors.PrAttention, style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace))
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PullRequestDetailView(
    fleet: FleetController,
    pr: GitHubPullSummary,
    onBack: () -> Unit,
    onOpenBrowser: () -> Unit,
) {
    var detail by remember { mutableStateOf<PullRequestDetail?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(pr.id) {
        loading = true
        fleet.loadPullRequestDetail(pr.host, pr.owner, pr.repo, pr.number)
            .onSuccess { detail = it }
            .onFailure { error = it.message }
        loading = false
    }

    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("#${pr.number} · ${pr.repo}", maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") } },
            actions = {
                IconButton(onClick = onOpenBrowser) { Icon(Icons.Default.OpenInNew, contentDescription = "Open on GitHub") }
            },
        )
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Text(pr.title, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                Spacer(Modifier.height(6.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    PullRequestPill(Home.PullRequest(pr.number, pr.url, pr.tone))
                    Text("${pr.fullRepo} · ${pr.branch}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (loading) {
                item { Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { CircularProgressIndicator() } }
            } else if (error != null) {
                item { Text(error!!, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            } else if (detail != null) {
                val d = detail!!
                if (d.body.isNotBlank()) {
                    item {
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                            Text(d.body, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(14.dp))
                        }
                    }
                }
                if (d.checks.isNotEmpty()) {
                    item { Text("Checks (${d.checks.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    items(d.checks) { c ->
                        val failed = c.conclusion in setOf("FAILURE", "ERROR", "TIMED_OUT")
                        val passed = c.conclusion in setOf("SUCCESS", "NEUTRAL", "SKIPPED")
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Icon(
                                when {
                                    failed -> Icons.Default.Error
                                    passed -> Icons.Default.CheckCircle
                                    else -> Icons.Default.Schedule
                                },
                                contentDescription = null,
                                tint = when {
                                    failed -> SheprdColors.PrAttention
                                    passed -> SheprdColors.PrReady
                                    else -> SheprdColors.PrWaiting
                                },
                                modifier = Modifier.size(18.dp),
                            )
                            Text(c.name, style = MaterialTheme.typography.bodyMedium)
                        }
                    }
                }
                if (d.comments.isNotEmpty()) {
                    item { Text("Conversation (${d.comments.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                    items(d.comments, key = { it.id }) { comment ->
                        Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text("@${comment.author}${comment.reviewState?.let { " · $it" }.orEmpty()}", style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold)
                                Text(comment.body, style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                }
            }
        }
    }
}
