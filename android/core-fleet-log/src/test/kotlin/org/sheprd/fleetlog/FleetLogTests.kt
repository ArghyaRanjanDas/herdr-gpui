package org.sheprd.fleetlog

import org.junit.Assert.assertEquals
import org.junit.Test

class FleetLogTests {
    @Test
    fun fleetStatusSummaryFormatting() {
        assertEquals("Not joined", FleetStatus().summary)
        assertEquals("Waiting", FleetStatus(pending = true).summary)
        assertEquals(
            "2 members",
            FleetStatus(
                admitted = true,
                view = FleetView(
                    fleetId = "f1",
                    members = listOf(
                        FleetMember("m1", "Studio"),
                        FleetMember("m2", "Pixel 10"),
                    ),
                ),
            ).summary,
        )
    }
}
