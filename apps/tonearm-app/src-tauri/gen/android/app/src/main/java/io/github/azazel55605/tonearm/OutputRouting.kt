package io.github.azazel55605.tonearm

/**
 * An id addresses the current Android port. The profile survives a reconnect. A connection groups
 * the system and USB-host ports of one attached DAC.
 */
internal data class AttachedOutput(
    val id: String,
    val name: String,
    val profile: String,
    val connection: String,
    val direct: Boolean = false,
    val systemRoute: Boolean = false,
    val usbHost: Boolean = false,
    val granted: Boolean = false,
    val fallbackProfile: String = profile,
)

internal data class OutputProfile(val key: String, val fallback: String)

internal data class RouteChoice(val id: String, val requestUsb: String? = null)

internal class OutputRouting {
    private val keptOnSystem = mutableSetOf<String>()
    private val prompted = mutableSetOf<String>()
    private var manualConnection: String? = null

    fun update(devices: List<AttachedOutput>) {
        val present = devices.mapTo(mutableSetOf()) { it.connection }
        keptOnSystem.retainAll(present)
        prompted.retainAll(present)
        if (manualConnection !in present) manualConnection = null
    }

    fun manual(id: String, devices: List<AttachedOutput>) {
        manualConnection = devices.find { it.id == id }?.connection
        if (id == "android") keptOnSystem.addAll(devices.map { it.connection })
        else manualConnection?.let(keptOnSystem::remove)
    }

    fun shouldPrompt(connection: String) = prompted.add(connection)

    fun choose(
        current: String,
        devices: List<AttachedOutput>,
        lastProfile: String?,
        prefersExclusive: (AttachedOutput) -> Boolean,
    ): RouteChoice {
        if (current == "silent") return RouteChoice(current)
        val available = devices.filterNot { it.connection in keptOnSystem }
        val held = available.find { it.id == current }
        // A manual USB selection has just passed the live permission check. The inventory
        // can still contain the pre-dialog grant until the next scan.
        if (held?.usbHost == true) return RouteChoice(held.id)
        val groups =
            available
                .groupBy { it.connection }
                .values
                .sortedWith(
                    compareByDescending<List<AttachedOutput>> { ports ->
                            ports.any { it.connection == manualConnection }
                        }
                        .thenByDescending { ports -> ports.any { it.systemRoute } }
                        .thenByDescending { held != null && held in it }
                        .thenByDescending { ports ->
                            ports.any {
                                it.profile == lastProfile || it.fallbackProfile == lastProfile
                            }
                        }
                )
        for (ports in groups) {
            val shared = ports.firstOrNull { !it.usbHost }
            val raw = ports.firstOrNull { it.usbHost }
            if (raw != null && (prefersExclusive(raw) || shared == null)) {
                if (raw.granted) return RouteChoice(raw.id)
                return RouteChoice(shared?.id ?: "android", raw.id)
            }
            if (shared != null) return RouteChoice(shared.id)
        }
        return RouteChoice("android")
    }
}
