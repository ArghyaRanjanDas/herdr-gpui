package org.sheprd.github

import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.model.Home

class GitHubListsTests {
    @Test
    fun filtersSearchesAndSortsPullRequestLists() {
        val lists = GitHubClient.demoLists
        assertEquals(2, lists.mine.size)
        assertEquals(1, lists.reviewRequested.size)

        val noDrafts = lists.filtered(PullRequestFilter(includeDrafts = false))
        assertEquals(1, noDrafts.mine.size)

        val searched = lists.matching("widget")
        assertEquals(1, searched.mine.size)
        assertEquals(1, searched.reviewRequested.size)

        val sorted = lists.sorted(PullRequestSort.ATTENTION)
        assertEquals(Home.PullRequest.Tone.WAITING, sorted.mine.first().tone)
    }
}
