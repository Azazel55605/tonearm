package io.github.azazel55605.tonearm

import org.junit.Assert.*
import org.junit.Test

class OutputRoutingTest {
    private val shared = AttachedOutput("usb:8", "DUSK", "usb:1:2", "bus4", systemRoute = true)
    private val direct = shared.copy(id = "usb-host:1:2:bus4", systemRoute = false, usbHost = true)
    private val bt = AttachedOutput("bluetooth:headphones", "Pudding", "headphones", "headphones")
    private val routes = OutputRouting()

    @Test
    fun followsTheMediaDeviceAndKeepsManualSelections() {
        val ports = listOf(bt, shared, direct)
        assertEquals(shared.id, routes.choose("android", ports, null) { false }.id)
        assertEquals(shared.id, routes.choose(bt.id, ports, null) { false }.id)
        routes.manual(bt.id, ports)
        assertEquals(bt.id, routes.choose(bt.id, ports, null) { false }.id)
        assertEquals("silent", routes.choose("silent", ports, null) { true }.id)
        routes.manual("android", ports)
        assertEquals("android", routes.choose("android", ports, null) { true }.id)
        routes.update(listOf(bt))
        assertEquals(shared.id, routes.choose("android", ports, null) { false }.id)
        assertEquals("android", routes.choose(shared.id, emptyList(), null) { true }.id)
    }

    @Test
    fun restoresExclusiveAfterANewUsbAddressAndPromptsOnlyOncePerAttachment() {
        val sharedAgain = shared.copy(id = "usb:20", connection = "bus9")
        val rawAgain = direct.copy(id = "usb-host:1:2:bus9", connection = "bus9")
        val ports = listOf(sharedAgain, rawAgain)
        val choice =
            routes.choose("android", ports, direct.profile) { it.profile == direct.profile }
        assertEquals(RouteChoice(sharedAgain.id, rawAgain.id), choice)
        assertTrue(routes.shouldPrompt(rawAgain.connection))
        routes.update(ports)
        assertFalse(routes.shouldPrompt(rawAgain.connection))
        val authorized = listOf(sharedAgain, rawAgain.copy(granted = true))
        assertEquals(rawAgain.id, routes.choose(sharedAgain.id, authorized, null) { true }.id)
        assertEquals(rawAgain.id, routes.choose(rawAgain.id, ports, null) { true }.id)
        // Android can withdraw its own mixer immediately after Tonearm claims USB.
        assertEquals(rawAgain.id, routes.choose(rawAgain.id, listOf(rawAgain), null) { true }.id)
        routes.update(emptyList())
        assertTrue(routes.shouldPrompt(rawAgain.connection))
    }

    @Test
    fun neverPromptsForAnUnusedDeviceAndRequestsAccessForAHostOnlyDac() {
        assertEquals(RouteChoice(bt.id), routes.choose(bt.id, listOf(bt, direct), null) { true })
        assertEquals(
            RouteChoice("android", direct.id),
            routes.choose("android", listOf(direct), null) { false },
        )
        assertEquals(
            RouteChoice(shared.id),
            routes.choose("android", listOf(shared, direct), null) { false },
        )
    }
}
