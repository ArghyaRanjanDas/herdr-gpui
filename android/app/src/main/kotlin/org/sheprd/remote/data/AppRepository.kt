package org.sheprd.remote.data

import android.content.Context
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import org.sheprd.model.ActivityGrouping
import org.sheprd.model.AgentSort
import org.sheprd.model.AppAppearance
import org.sheprd.model.Computer
import org.sheprd.model.Home
import org.sheprd.model.LinkOpening
import org.sheprd.model.LiveActivityStyle
import org.sheprd.model.RowLines
import org.sheprd.model.SheprdJson
import org.sheprd.model.TextShortcuts
import org.sheprd.relay.SavedRelay
import org.sheprd.terminal.TermKeysLayout
import org.sheprd.voice.SpeechAccount
import java.io.File

private val Context.dataStore by preferencesDataStore(name = "sheprd_prefs")

data class UserSettings(
    val appearance: AppAppearance = AppAppearance.SYSTEM,
    val dynamicColor: Boolean = true,
    val linkOpening: LinkOpening = LinkOpening.IN_APP,
    val liveStyle: LiveActivityStyle = LiveActivityStyle.STANDARD,
    val activityGrouping: ActivityGrouping = ActivityGrouping.ONE_PER_HOST,
    val pushRelayEnabled: Boolean = true,
    val backgroundSync: Boolean = false,
    val titleLines: Int = RowLines.TITLE_DEFAULT,
    val detailLines: Int = RowLines.DETAIL_DEFAULT,
    val agentSort: AgentSort = AgentSort.PRIORITY,
    val unreadOnly: Boolean = false,
    val effectSounds: Boolean = true,
    val haptics: Boolean = true,
    val voiceSpeaks: Boolean = true,
    val voiceConfirms: Boolean = false,
    val voicePhoneLanguage: Boolean = false,
    val requireBiometricLock: Boolean = false,
    val speechAccount: SpeechAccount = SpeechAccount(),
    val termKeys: TermKeysLayout = TermKeysLayout(),
    val shortcuts: TextShortcuts = TextShortcuts(),
    val relays: List<SavedRelay> = defaultRelays,
    val githubToken: String = "",
    val githubHost: String = "github.com",
    val githubLogin: String = "",
) {
    companion object {
        val defaultRelays = listOf(
            SavedRelay("https://us.relay.sheprd.org", name = "US Relay", region = "us"),
            SavedRelay("https://eu.relay.sheprd.org", name = "EU Relay", region = "eu"),
        )
    }
}

/**
 * Persists user settings, paired computers, and instant-launch cached homes/transcripts.
 */
class AppRepository(private val context: Context) {
    private val cacheDir = File(context.cacheDir, "sheprd_cache").apply { mkdirs() }
    private val computersFile = File(context.filesDir, "computers.json")
    private val homesCacheFile = File(cacheDir, "homes.json")

    val settingsFlow: Flow<UserSettings> = context.dataStore.data.map { p ->
        UserSettings(
            appearance = p[KEY_APPEARANCE]?.let { runCatching { AppAppearance.valueOf(it) }.getOrNull() } ?: AppAppearance.SYSTEM,
            dynamicColor = p[KEY_DYNAMIC_COLOR] ?: true,
            linkOpening = p[KEY_LINK_OPENING]?.let { runCatching { LinkOpening.valueOf(it) }.getOrNull() } ?: LinkOpening.IN_APP,
            liveStyle = p[KEY_LIVE_STYLE]?.let { runCatching { LiveActivityStyle.valueOf(it) }.getOrNull() } ?: LiveActivityStyle.STANDARD,
            activityGrouping = p[KEY_GROUPING]?.let { runCatching { ActivityGrouping.valueOf(it) }.getOrNull() } ?: ActivityGrouping.ONE_PER_HOST,
            pushRelayEnabled = p[KEY_PUSH_RELAY] ?: true,
            backgroundSync = p[KEY_BG_SYNC] ?: false,
            titleLines = p[KEY_TITLE_LINES] ?: RowLines.TITLE_DEFAULT,
            detailLines = p[KEY_DETAIL_LINES] ?: RowLines.DETAIL_DEFAULT,
            agentSort = p[KEY_SORT]?.let { runCatching { AgentSort.valueOf(it) }.getOrNull() } ?: AgentSort.PRIORITY,
            unreadOnly = p[KEY_UNREAD_ONLY] ?: false,
            effectSounds = p[KEY_SOUNDS] ?: true,
            haptics = p[KEY_HAPTICS] ?: true,
            voiceSpeaks = p[KEY_VOICE_SPEAKS] ?: true,
            voiceConfirms = p[KEY_VOICE_CONFIRMS] ?: false,
            voicePhoneLanguage = p[KEY_VOICE_LANG] ?: false,
            requireBiometricLock = p[KEY_BIOMETRIC_LOCK] ?: false,
            speechAccount = p[KEY_SPEECH]?.let { runCatching { SheprdJson.decodeFromString<SpeechAccount>(it) }.getOrNull() } ?: SpeechAccount(),
            termKeys = p[KEY_TERM_KEYS]?.let { runCatching { SheprdJson.decodeFromString<TermKeysLayout>(it) }.getOrNull() } ?: TermKeysLayout(),
            shortcuts = p[KEY_SHORTCUTS]?.let { runCatching { SheprdJson.decodeFromString<TextShortcuts>(it) }.getOrNull() } ?: TextShortcuts(),
            relays = p[KEY_RELAYS]?.let { runCatching { SheprdJson.decodeFromString(ListSerializer(SavedRelay.serializer()), it) }.getOrNull() }
                ?: UserSettings.defaultRelays,
            githubToken = p[KEY_GH_TOKEN] ?: "",
            githubHost = p[KEY_GH_HOST] ?: "github.com",
            githubLogin = p[KEY_GH_LOGIN] ?: "",
        )
    }

    suspend fun updateSettings(transform: (UserSettings) -> UserSettings) {
        context.dataStore.edit { p ->
            val current = UserSettings(
                appearance = p[KEY_APPEARANCE]?.let { runCatching { AppAppearance.valueOf(it) }.getOrNull() } ?: AppAppearance.SYSTEM,
                dynamicColor = p[KEY_DYNAMIC_COLOR] ?: true,
                linkOpening = p[KEY_LINK_OPENING]?.let { runCatching { LinkOpening.valueOf(it) }.getOrNull() } ?: LinkOpening.IN_APP,
                liveStyle = p[KEY_LIVE_STYLE]?.let { runCatching { LiveActivityStyle.valueOf(it) }.getOrNull() } ?: LiveActivityStyle.STANDARD,
                activityGrouping = p[KEY_GROUPING]?.let { runCatching { ActivityGrouping.valueOf(it) }.getOrNull() } ?: ActivityGrouping.ONE_PER_HOST,
                pushRelayEnabled = p[KEY_PUSH_RELAY] ?: true,
                backgroundSync = p[KEY_BG_SYNC] ?: false,
                titleLines = p[KEY_TITLE_LINES] ?: RowLines.TITLE_DEFAULT,
                detailLines = p[KEY_DETAIL_LINES] ?: RowLines.DETAIL_DEFAULT,
                agentSort = p[KEY_SORT]?.let { runCatching { AgentSort.valueOf(it) }.getOrNull() } ?: AgentSort.PRIORITY,
                unreadOnly = p[KEY_UNREAD_ONLY] ?: false,
                effectSounds = p[KEY_SOUNDS] ?: true,
                haptics = p[KEY_HAPTICS] ?: true,
                voiceSpeaks = p[KEY_VOICE_SPEAKS] ?: true,
                voiceConfirms = p[KEY_VOICE_CONFIRMS] ?: false,
                voicePhoneLanguage = p[KEY_VOICE_LANG] ?: false,
                requireBiometricLock = p[KEY_BIOMETRIC_LOCK] ?: false,
                speechAccount = p[KEY_SPEECH]?.let { runCatching { SheprdJson.decodeFromString<SpeechAccount>(it) }.getOrNull() } ?: SpeechAccount(),
                termKeys = p[KEY_TERM_KEYS]?.let { runCatching { SheprdJson.decodeFromString<TermKeysLayout>(it) }.getOrNull() } ?: TermKeysLayout(),
                shortcuts = p[KEY_SHORTCUTS]?.let { runCatching { SheprdJson.decodeFromString<TextShortcuts>(it) }.getOrNull() } ?: TextShortcuts(),
                relays = p[KEY_RELAYS]?.let { runCatching { SheprdJson.decodeFromString(ListSerializer(SavedRelay.serializer()), it) }.getOrNull() }
                    ?: UserSettings.defaultRelays,
                githubToken = p[KEY_GH_TOKEN] ?: "",
                githubHost = p[KEY_GH_HOST] ?: "github.com",
                githubLogin = p[KEY_GH_LOGIN] ?: "",
            )
            val next = transform(current)
            p[KEY_APPEARANCE] = next.appearance.name
            p[KEY_DYNAMIC_COLOR] = next.dynamicColor
            p[KEY_LINK_OPENING] = next.linkOpening.name
            p[KEY_LIVE_STYLE] = next.liveStyle.name
            p[KEY_GROUPING] = next.activityGrouping.name
            p[KEY_PUSH_RELAY] = next.pushRelayEnabled
            p[KEY_BG_SYNC] = next.backgroundSync
            p[KEY_TITLE_LINES] = next.titleLines
            p[KEY_DETAIL_LINES] = next.detailLines
            p[KEY_SORT] = next.agentSort.name
            p[KEY_UNREAD_ONLY] = next.unreadOnly
            p[KEY_SOUNDS] = next.effectSounds
            p[KEY_HAPTICS] = next.haptics
            p[KEY_VOICE_SPEAKS] = next.voiceSpeaks
            p[KEY_VOICE_CONFIRMS] = next.voiceConfirms
            p[KEY_VOICE_LANG] = next.voicePhoneLanguage
            p[KEY_BIOMETRIC_LOCK] = next.requireBiometricLock
            p[KEY_SPEECH] = SheprdJson.encodeToString(SpeechAccount.serializer(), next.speechAccount)
            p[KEY_TERM_KEYS] = SheprdJson.encodeToString(TermKeysLayout.serializer(), next.termKeys)
            p[KEY_SHORTCUTS] = SheprdJson.encodeToString(TextShortcuts.serializer(), next.shortcuts)
            p[KEY_RELAYS] = SheprdJson.encodeToString(ListSerializer(SavedRelay.serializer()), next.relays)
            p[KEY_GH_TOKEN] = next.githubToken
            p[KEY_GH_HOST] = next.githubHost
            p[KEY_GH_LOGIN] = next.githubLogin
        }
    }

    fun loadComputers(): List<Computer> = runCatching {
        if (!computersFile.exists()) emptyList()
        else SheprdJson.decodeFromString(ListSerializer(Computer.serializer()), computersFile.readText())
    }.getOrDefault(emptyList())

    fun saveComputers(list: List<Computer>) {
        runCatching {
            computersFile.writeText(SheprdJson.encodeToString(ListSerializer(Computer.serializer()), list))
        }
    }

    fun loadCachedHomes(): Map<String, Home> = runCatching {
        if (!homesCacheFile.exists()) emptyMap()
        else SheprdJson.decodeFromString(MapSerializer(String.serializer(), Home.serializer()), homesCacheFile.readText())
    }.getOrDefault(emptyMap())

    fun saveCachedHomes(homes: Map<String, Home>) {
        runCatching {
            homesCacheFile.writeText(SheprdJson.encodeToString(MapSerializer(String.serializer(), Home.serializer()), homes))
        }
    }

    fun cacheSizeBytes(): Long = cacheDir.walkTopDown().filter { it.isFile }.sumOf { it.length() }

    fun clearCache() {
        cacheDir.listFiles()?.forEach { it.deleteRecursively() }
    }

    companion object {
        private val KEY_APPEARANCE = stringPreferencesKey("appearance")
        private val KEY_DYNAMIC_COLOR = booleanPreferencesKey("dynamic_color")
        private val KEY_LINK_OPENING = stringPreferencesKey("link_opening")
        private val KEY_LIVE_STYLE = stringPreferencesKey("live_style")
        private val KEY_GROUPING = stringPreferencesKey("activity_grouping")
        private val KEY_PUSH_RELAY = booleanPreferencesKey("push_relay_enabled")
        private val KEY_BG_SYNC = booleanPreferencesKey("background_sync")
        private val KEY_TITLE_LINES = intPreferencesKey("title_lines")
        private val KEY_DETAIL_LINES = intPreferencesKey("detail_lines")
        private val KEY_SORT = stringPreferencesKey("agent_sort")
        private val KEY_UNREAD_ONLY = booleanPreferencesKey("unread_only")
        private val KEY_SOUNDS = booleanPreferencesKey("effect_sounds")
        private val KEY_HAPTICS = booleanPreferencesKey("haptics")
        private val KEY_VOICE_SPEAKS = booleanPreferencesKey("voice_speaks")
        private val KEY_VOICE_CONFIRMS = booleanPreferencesKey("voice_confirms")
        private val KEY_VOICE_LANG = booleanPreferencesKey("voice_lang")
        private val KEY_BIOMETRIC_LOCK = booleanPreferencesKey("biometric_lock")
        private val KEY_SPEECH = stringPreferencesKey("speech_account")
        private val KEY_TERM_KEYS = stringPreferencesKey("term_keys")
        private val KEY_SHORTCUTS = stringPreferencesKey("text_shortcuts")
        private val KEY_RELAYS = stringPreferencesKey("saved_relays")
        private val KEY_GH_TOKEN = stringPreferencesKey("github_token")
        private val KEY_GH_HOST = stringPreferencesKey("github_host")
        private val KEY_GH_LOGIN = stringPreferencesKey("github_login")
    }
}
