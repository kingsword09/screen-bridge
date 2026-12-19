package io.github.kingsword09.screenbridge

import io.github.kingsword09.screenbridge.model.AddressParser
import io.github.kingsword09.screenbridge.model.AppConfig
import io.github.kingsword09.screenbridge.model.Appearance
import io.github.kingsword09.screenbridge.model.CodecPref
import io.github.kingsword09.screenbridge.model.ConnectionPreset
import io.github.kingsword09.screenbridge.model.ConnectionReachability
import io.github.kingsword09.screenbridge.model.DiscoveredHost
import io.github.kingsword09.screenbridge.model.Quality
import io.github.kingsword09.screenbridge.model.RemoteCombo
import io.github.kingsword09.screenbridge.model.RemoteFileEntry
import io.github.kingsword09.screenbridge.model.Resolution
import io.github.kingsword09.screenbridge.model.SavedHost
import io.github.kingsword09.screenbridge.model.SessionInfo
import io.github.kingsword09.screenbridge.model.StreamSettings
import io.github.kingsword09.screenbridge.model.TransferItem
import io.github.kingsword09.screenbridge.model.UiConfig
import io.github.kingsword09.screenbridge.model.MobileHostAvailability
import io.github.kingsword09.screenbridge.model.MobileHostCapabilities
import io.github.kingsword09.screenbridge.model.MobileHostCapability
import io.github.kingsword09.screenbridge.model.MobileHostState
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ModelsSerializationTest {
    @Test
    fun mobileHostCapabilityProbeModelRoundTripsAndKeepsUnknownStateSafe() {
        val value = MobileHostCapabilities(
            platform = "android",
            osVersion = "14",
            state = MobileHostState.InputUnavailable,
            capabilities = listOf(MobileHostCapability("remote_input", MobileHostAvailability.Unsupported, "not available")),
            limitation = "system controlled",
        )
        val parsed = value.toJson()
        assertEquals("android", parsed.getString("platform"))
        assertEquals("input_unavailable", parsed.getString("state"))
        assertEquals("remote_input", parsed.getJSONArray("capabilities").getJSONObject(0).getString("id"))
        assertEquals(MobileHostState.Stopped, MobileHostState.fromId("unknown"))
    }

    @Test
    fun mobileHostTouchAndKeyboardAreIndependentCapabilities() {
        for (isAgent in listOf(false, true)) {
            val ids = MobileHostCapabilities.inputCapabilities(isAgent).associateBy { it.id }
            val touch = ids.getValue("remote_touch")
            val keyboard = ids.getValue("remote_keyboard")
            assertEquals(MobileHostAvailability.Unsupported, touch.availability)
            assertEquals(MobileHostAvailability.Unsupported, keyboard.availability)
            assertTrue(touch.reason.isNotBlank())
            assertTrue(keyboard.reason.isNotBlank())
            assertTrue(touch.reason != keyboard.reason)
        }
    }
    @Test
    fun connectionReachabilitySeparatesDiscoveryFromSessionConnection() {
        assertEquals("正在检查", ConnectionReachability.label(discovering = true, discovered = false))
        assertEquals("可达", ConnectionReachability.label(discovering = true, discovered = true))
        assertEquals("离线或未响应", ConnectionReachability.label(discovering = false, discovered = false))
    }

    @Test
    fun streamSettingsBitrateAndHevcAutoRules() {
        val settings = StreamSettings(
            resolution = Resolution.R2160,
            fps = 60,
            quality = Quality.Ultra,
            codec = CodecPref.Auto,
            chroma444 = false,
        )
        assertTrue(settings.useHevc(3840, 2160, hevcAvailable = true))
        assertFalse(settings.useHevc(3840, 2160, hevcAvailable = false))
        assertEquals(74649, settings.bitrateKbps(3840, 2160))

        val custom = settings.copy(quality = Quality.Custom, customMbps = 500)
        assertEquals(400_000, custom.bitrateKbps(3840, 2160))

        val s444 = StreamSettings(resolution = Resolution.R1080, codec = CodecPref.Auto, chroma444 = true)
        assertTrue(s444.useHevc(1920, 1080, hevcAvailable = true))
    }

    @Test
    fun configAndConnectParamsRoundTrip() {
        val cfg = AppConfig(
            settings = StreamSettings(
                resolution = Resolution.R1080,
                fps = 90,
                quality = Quality.Original,
                customMbps = 120,
                codec = CodecPref.Hevc,
                chroma444 = true,
                audio = false,
                clipboard = true,
                cursorInVideo = true,
                swapCtrlCmd = false,
                showStats = false,
                edgePos = 0.25f,
            ),
            hosts = listOf(
                SavedHost(addr = "192.168.1.20", port = 47800, name = "Studio-Mac", password = "secret", displayId = 2, os = 0),
            ),
            ui = UiConfig(appearance = Appearance.Dark),
        )
        val parsed = AppConfig.fromJsonString(cfg.toJsonString())
        assertEquals(Resolution.R1080, parsed.settings.resolution)
        assertEquals(90, parsed.settings.fps)
        assertEquals(Quality.Original, parsed.settings.quality)
        assertEquals(CodecPref.Hevc, parsed.settings.codec)
        assertTrue(parsed.settings.chroma444)
        assertFalse(parsed.settings.audio)
        assertEquals(Appearance.Dark, parsed.ui.appearance)
        assertEquals(1, parsed.hosts.size)
        assertEquals("Studio-Mac", parsed.hosts[0].name)

        val connectJson = JSONObject(
            parsed.settings.toConnectParamsJson("192.168.1.20", 47800, "secret", 2, 2560, 1440, true, 1920, 1080),
        )
        assertEquals("192.168.1.20", connectJson.getString("host"))
        assertEquals(47800, connectJson.getInt("port"))
        assertEquals(1920, connectJson.getInt("width"))
        assertEquals(1080, connectJson.getInt("height"))
        assertEquals(90, connectJson.getInt("fps"))
        assertTrue(connectJson.getBoolean("hevc"))
        assertTrue(connectJson.getBoolean("chroma_444"))
    }

    @Test
    fun addressParserHandlesIpv4PortAndIpv6() {
        val p1 = AddressParser.parseHostPort("192.168.1.10")
        assertEquals("192.168.1.10", p1?.host)
        assertEquals(SavedHost.DEFAULT_PORT, p1?.port)

        val p2 = AddressParser.parseHostPort("192.168.1.10:47900")
        assertEquals("192.168.1.10", p2?.host)
        assertEquals(47900, p2?.port)

        val p3 = AddressParser.parseHostPort("[fe80::1]:47805")
        assertEquals("fe80::1", p3?.host)
        assertEquals(47805, p3?.port)

        assertNull(AddressParser.parseHostPort("192.168.1.10:99999"))
        assertNull(AddressParser.parseHostPort("   "))
    }

    @Test
    fun onlyExplicitMacAdvertisementEnablesMacTrackpad() {
        assertTrue(SessionInfo.fromJson("""{"host_os":0,"mac_trackpad":true}""")!!.macTrackpad)
        for (raw in listOf("""{"host_os":0}""", """{"mac_trackpad":true}""", """{"host_os":2,"mac_trackpad":true}""")) {
            assertTrue(!SessionInfo.fromJson(raw)!!.macTrackpad)
        }
    }

    @Test
    fun discoverySessionAndTransferJsonParsing() {
        val disc = DiscoveredHost.listFromJson(
            """[{"addr":"192.168.1.8","port":47800,"version":2,"name":"WorkPC","os":1,"displays":[{"id":1,"width":2560,"height":1440,"main":true,"name":"DELL"}]}]""",
        )
        assertEquals(1, disc.size)
        assertEquals("Windows", disc[0].osLabel)
        assertEquals(2560 to 1440, disc[0].primaryDisplaySize)

        val info = SessionInfo.fromJson(
            """{"token":123,"udp_port":47801,"width":2560,"height":1440,"fps":120,"kbps":80000,"hevc":true,"chroma_444":true,"audio":true,"clipboard":true,"file_clip":true,"file_clip_bidir":true,"file_browse":true,"telemetry":true,"display_id":1,"displays":[],"host_name":"MacMini","host_os":0,"peer_ip":"192.168.1.9"}""",
        )
        assertNotNull(info)
        assertEquals("HEVC 4:4:4", info?.codecLabel)
        assertTrue(info?.fileBrowse == true)

        val androidHost = SessionInfo.fromJson(
            """{"token":124,"udp_port":47801,"width":1280,"height":720,"fps":30,"kbps":4000,"host_name":"Android Agent","host_os":2,"peer_ip":"192.168.1.10"}""",
        )
        assertEquals("Android", androidHost?.hostOsName)
        assertTrue(androidHost?.isViewOnly == true)
        val iosHost = androidHost?.copy(hostOs = 3, hostName = "iOS ReplayKit")
        assertEquals("iOS/iPadOS", iosHost?.hostOsName)
        assertTrue(iosHost?.isViewOnly == true)
        assertFalse(info?.isViewOnly == true)

        val dir = RemoteFileEntry.parseListing(
            """{"dir":"/Users/test","parent":"/Users","entries":[{"name":"Docs","path":"/Users/test/Docs","kind":"folder","size":0,"modified_ms":100}]}""",
        )
        assertNull(dir.error)
        assertEquals(1, dir.entries.size)
        assertTrue(dir.entries[0].isNavigable)

        val transfers = TransferItem.listFromJson(
            """[{"dir":"recv","title":"photos.zip","detail":"50%","fraction":0.5,"cancelling":false}]""",
        )
        assertEquals(1, transfers.size)
        assertEquals(0.5f, transfers[0].fraction ?: 0f, 0.001f)

        assertEquals(10, RemoteCombo.fallbackForHostOs(1).size)
        assertEquals(9, RemoteCombo.fallbackForHostOs(0).size)
    }

    @Test
    fun connectionPresetsMatchSettingsAndCursorOverridePreservesSetting() {
        val crisp = StreamSettings(
            resolution = Resolution.R1440,
            fps = 90,
            quality = Quality.Original,
            codec = CodecPref.Auto,
            chroma444 = true,
        )
        assertEquals("crisp_444", ConnectionPreset.matching(crisp, hevc444Available = true)?.id)
        assertNull(ConnectionPreset.matching(crisp, hevc444Available = false))

        val base = StreamSettings(cursorInVideo = false)
        val json = JSONObject(
            base.toConnectParamsJson("192.168.1.20", 47800, "pw", 0, 1920, 1080, true, cursorInVideoOverride = true),
        )
        assertTrue(json.getBoolean("cursor_in_video"))
        assertFalse(base.cursorInVideo)
    }
}
