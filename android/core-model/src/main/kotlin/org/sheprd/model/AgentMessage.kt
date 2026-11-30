package org.sheprd.model

/**
 * Rich chat text sizes (`:big[text]`), bubble effects (`:::slam`), screen effects (`::confetti`),
 * semantic cues (`::cue yubikey`), interactive agent cards (`:::urgent`, `:::runbook`, etc.),
 * and line-based Markdown blocks—matching `ios/SheprdRemoteCore/Sources/SheprdRemoteCore/Chat/`.
 */
enum class TextSize(val wire: String, val scale: Float, val heavy: Boolean) {
    SMALL("small", 0.85f, false),
    BIG("big", 1.35f, true),
    HUGE("huge", 2.0f, true),
    GIANT("giant", 3.0f, true);

    internal val marker: Char
        get() = when (this) {
            SMALL -> '\uE001'
            BIG -> '\uE002'
            HUGE -> '\uE003'
            GIANT -> '\uE004'
        }

    companion object {
        internal fun fromMarker(c: Char): TextSize? = entries.firstOrNull { it.marker == c }
    }
}

data class SizedSpan(val text: String, val size: TextSize? = null)

object InlineTextSize {
    private const val MAX_OPEN = 8
    private const val CLOSING = '\uE000'

    /** Splits [text] into runs with optional [TextSize], ignoring code spans and escaped chars. */
    fun parseSpans(text: String): List<SizedSpan> {
        val marked = mark(text)
        val out = ArrayList<SizedSpan>()
        val open = ArrayDeque<TextSize>()
        val buf = StringBuilder()

        fun flush() {
            if (buf.isNotEmpty()) {
                out.add(SizedSpan(buf.toString(), open.lastOrNull()))
                buf.setLength(0)
            }
        }

        for (c in marked) {
            when {
                c == CLOSING -> {
                    flush()
                    if (open.isNotEmpty()) open.removeLast()
                }
                TextSize.fromMarker(c) != null -> {
                    flush()
                    open.addLast(TextSize.fromMarker(c)!!)
                }
                else -> buf.append(c)
            }
        }
        flush()
        return out
    }

    /** Strips size directives, leaving plain readable text. */
    fun plain(text: String): String = parseSpans(text).joinToString("") { it.text }

    internal fun mark(text: String): String {
        val source = text.filter { it != CLOSING && TextSize.fromMarker(it) == null }.toCharArray()
        val out = StringBuilder(source.size)
        val open = ArrayDeque<Int>()
        var i = 0
        while (i < source.size) {
            val c = source[i]
            when {
                c == '\\' && i + 1 < source.size -> {
                    out.append(c).append(source[i + 1])
                    i += 2
                    continue
                }
                c == '`' -> {
                    var run = 0
                    while (i + run < source.size && source[i + run] == '`') run++
                    val end = closingTicks(source, i + run, run)
                    if (end != null) {
                        out.append(source, i, end - i)
                        i = end
                    } else {
                        out.append(source, i, run)
                        i += run
                    }
                    continue
                }
                c == ':' && startsDirective(if (i > 0) source[i - 1] else null) -> {
                    if (open.size < MAX_OPEN) {
                        val opening = openingSize(source, i + 1)
                        if (opening != null) {
                            out.append(opening.first.marker)
                            open.addLast(1)
                            i += 1 + opening.second
                            continue
                        }
                    }
                }
                c == '[' -> if (open.isNotEmpty()) open[open.lastIndex] = open.last() + 1
                c == ']' -> if (open.isNotEmpty()) {
                    val depth = open.last()
                    if (depth == 1) {
                        out.append(CLOSING)
                        open.removeLast()
                        i += 1
                        continue
                    } else {
                        open[open.lastIndex] = depth - 1
                    }
                }
            }
            out.append(c)
            i++
        }
        return out.toString()
    }

    private fun startsDirective(before: Char?): Boolean =
        before == null || (!before.isLetterOrDigit() && before != '/')

    private fun openingSize(source: CharArray, start: Int): Pair<TextSize, Int>? {
        for (size in TextSize.entries) {
            val name = size.wire
            val end = start + name.length
            if (end < source.size && source[end] == '[' &&
                (0 until name.length).all { source[start + it] == name[it] }
            ) {
                return size to (name.length + 1)
            }
        }
        return null
    }

    private fun closingTicks(source: CharArray, from: Int, run: Int): Int? {
        var i = from
        while (i < source.size) {
            if (source[i] != '`') {
                i++
                continue
            }
            var len = 0
            while (i + len < source.size && source[i + len] == '`') len++
            if (len == run) return i + len
            i += len
        }
        return null
    }
}

enum class BubbleEffect(val wire: String, val label: String, val durationMs: Long) {
    GENTLE("gentle", "Gentle", 2200L),
    INK("ink", "Invisible ink", 4000L),
    LOUD("loud", "Loud", 1600L),
    SLAM("slam", "Slam", 900L);

    companion object {
        fun fromOpening(line: String): BubbleEffect? {
            val trimmed = directiveLine(line) ?: return null
            if (!trimmed.startsWith(":::")) return null
            val name = trimmed.drop(3)
            return entries.firstOrNull { it.wire == name }
        }

        fun closes(line: String): Boolean = line.trim() == ":::"
    }
}

enum class ScreenEffect(val wire: String, val label: String, val durationMs: Long) {
    BALLOONS("balloons", "Balloons", 4200L),
    CELEBRATION("celebration", "Celebration", 3400L),
    CONFETTI("confetti", "Confetti", 3400L),
    ECHO("echo", "Echo", 3800L),
    FIREWORKS("fireworks", "Fireworks", 4000L),
    LASERS("lasers", "Lasers", 3600L),
    LOVE("love", "Love", 3000L),
    SPOTLIGHT("spotlight", "Spotlight", 3300L),
    WIZZ("wizz", "Wizz", 1200L),
    ZAP("zap", "Zap", 4600L);

    companion object {
        fun fromLine(line: String): ScreenEffect? {
            val trimmed = directiveLine(line) ?: return null
            if (!trimmed.startsWith("::") || trimmed.startsWith(":::")) return null
            val name = trimmed.drop(2)
            return entries.firstOrNull { it.wire == name }
        }
    }
}

enum class InteractionCue(val wire: String) {
    COUNTDOWN("countdown"),
    DECISION("decision"),
    DONE("done"),
    SECRET("secret"),
    YUBIKEY("yubikey");

    companion object {
        fun fromLine(line: String): InteractionCue? {
            val trimmed = directiveLine(line) ?: return null
            if (!trimmed.startsWith("::cue ")) return null
            val name = trimmed.removePrefix("::cue ").trim()
            return entries.firstOrNull { it.wire == name }
        }
    }
}

enum class InteractionDirective(val wire: String, val defaultTitle: String) {
    COUNTDOWN("countdown", "Confirm scheduled action"),
    DIFF("diff", "Approve change?"),
    DROP("drop", "Send a file to the agent"),
    MODAL("modal", "Agent needs your attention"),
    OAUTH("oauth", "Complete sign-in"),
    OTP("otp", "Enter 2FA code"),
    PROGRESS("progress", "Working…"),
    RUNBOOK("runbook", "Shared checklist"),
    SECRET("secret", "Provide secret securely"),
    SPOTLIGHT("spotlight", "Agent highlight"),
    URGENT("urgent", "Action required");

    companion object {
        fun opening(line: String): Pair<InteractionDirective, String>? {
            val trimmed = directiveLine(line) ?: return null
            if (!trimmed.startsWith(":::")) return null
            val rest = trimmed.drop(3).trimStart()
            if (rest.isEmpty()) return null
            val parts = rest.split(Regex("\\s+"), limit = 2)
            val dir = entries.firstOrNull { it.wire == parts[0] } ?: return null
            val title = parts.getOrNull(1)?.trim().orEmpty().take(200)
            return dir to title
        }
    }
}

data class RunbookStep(val label: String, val human: Boolean, val done: Boolean)

sealed class InteractionPayload {
    data class Modal(val preset: String?, val choices: List<String>, val quickReply: Boolean) : InteractionPayload()
    data class Countdown(val seconds: Int) : InteractionPayload()
    data object Otp : InteractionPayload()
    data class OAuth(val url: String, val code: String?) : InteractionPayload()
    data class Secret(val key: String, val dest: String, val saveKeychain: Boolean) : InteractionPayload()
    data class Progress(val percent: Int?, val step: String, val done: Boolean) : InteractionPayload()
    data class Runbook(val steps: List<RunbookStep>) : InteractionPayload()
    data class Drop(val accept: String) : InteractionPayload()
    data class Diff(val file: String, val diff: String) : InteractionPayload()
    data class Spotlight(val target: String, val step: String?) : InteractionPayload()
}

data class AgentInteraction(
    val directive: InteractionDirective,
    val title: String,
    val body: String,
    val cue: InteractionCue?,
    val payload: InteractionPayload,
) {
    companion object {
        fun parse(directive: InteractionDirective, rawTitle: String, inner: String): AgentInteraction {
            var cue: InteractionCue? = when (directive) {
                InteractionDirective.URGENT, InteractionDirective.OTP, InteractionDirective.OAUTH -> InteractionCue.YUBIKEY
                InteractionDirective.MODAL, InteractionDirective.DIFF -> InteractionCue.DECISION
                InteractionDirective.SECRET -> InteractionCue.SECRET
                InteractionDirective.COUNTDOWN -> InteractionCue.COUNTDOWN
                else -> null
            }
            var preset: String? = null
            var choices = emptyList<String>()
            var quickReply = false
            var seconds = 15
            var url = ""
            var code: String? = null
            var key = ""
            var dest = ""
            var saveKeychain = true
            var percent: Int? = null
            var step = ""
            var done = false
            var accept = ""
            var file = ""
            var target = ""
            var stepLabel: String? = null
            val bodyLines = mutableListOf<String>()
            val steps = mutableListOf<RunbookStep>()
            var inHeaders = true

            for (raw in inner.split("\n")) {
                val trimmed = raw.trim()
                if (directive == InteractionDirective.RUNBOOK) {
                    val parsed = parseRunbookLine(trimmed)
                    if (parsed != null) {
                        if (steps.size < 32) steps.add(parsed)
                        inHeaders = false
                        continue
                    }
                }
                if (inHeaders) {
                    val colon = trimmed.indexOf(':')
                    if (colon > 0) {
                        val k = trimmed.substring(0, colon).trim()
                        if (k.all { it in 'a'..'z' || it == '_' }) {
                            val v = trimmed.substring(colon + 1).trim()
                            when (k) {
                                "cue" -> { InteractionCue.entries.firstOrNull { it.wire == v }?.let { cue = it }; continue }
                                "preset" -> { preset = v.takeIf { it.isNotEmpty() }?.take(32); continue }
                                "choices" -> {
                                    choices = v.split("|").map { it.trim() }.filter { it.isNotEmpty() }.take(8).map { it.take(80) }
                                    continue
                                }
                                "reply", "quick_reply" -> { quickReply = v in setOf("true", "1", "yes"); continue }
                                "seconds" -> { v.toIntOrNull()?.let { seconds = it.coerceIn(1, 300) }; continue }
                                "url" -> { url = v.take(512); continue }
                                "code" -> { code = v.takeIf { it.isNotEmpty() }?.take(64); continue }
                                "key" -> { key = v.take(128); continue }
                                "dest" -> { dest = v.take(256); continue }
                                "save_keychain" -> { saveKeychain = v in setOf("true", "1", "yes"); continue }
                                "percent" -> { v.removeSuffix("%").toIntOrNull()?.let { percent = it.coerceIn(0, 100) }; continue }
                                "step" -> {
                                    if (directive == InteractionDirective.SPOTLIGHT) stepLabel = v.takeIf { it.isNotEmpty() }?.take(32)
                                    else step = v.take(160)
                                    continue
                                }
                                "done" -> { done = v in setOf("true", "1", "yes"); if (done) cue = InteractionCue.DONE; continue }
                                "accept" -> { accept = v.take(120); continue }
                                "file" -> { file = v.take(256); continue }
                                "target" -> { target = v.take(160); continue }
                                "scope", "auto_clear" -> continue
                            }
                        }
                    }
                }
                if (trimmed.isNotEmpty()) inHeaders = false
                bodyLines.add(raw)
            }

            val body = bodyLines.joinToString("\n").trim().take(4096)
            val title = rawTitle.trim().takeIf { it.isNotEmpty() }?.take(200) ?: directive.defaultTitle
            val payload = when (directive) {
                InteractionDirective.MODAL, InteractionDirective.URGENT -> InteractionPayload.Modal(preset, choices, quickReply)
                InteractionDirective.COUNTDOWN -> InteractionPayload.Countdown(seconds)
                InteractionDirective.OTP -> InteractionPayload.Otp
                InteractionDirective.OAUTH -> InteractionPayload.OAuth(url, code)
                InteractionDirective.SECRET -> InteractionPayload.Secret(key, dest, saveKeychain)
                InteractionDirective.PROGRESS -> InteractionPayload.Progress(percent, step, done)
                InteractionDirective.RUNBOOK -> InteractionPayload.Runbook(steps)
                InteractionDirective.DROP -> InteractionPayload.Drop(accept)
                InteractionDirective.DIFF -> InteractionPayload.Diff(file, body)
                InteractionDirective.SPOTLIGHT -> InteractionPayload.Spotlight(target, stepLabel)
            }
            return AgentInteraction(
                directive = directive,
                title = title,
                body = if (directive == InteractionDirective.DIFF) "" else body,
                cue = cue,
                payload = payload,
            )
        }

        private fun parseRunbookLine(line: String): RunbookStep? {
            val rest = when {
                line.startsWith("- ") -> line.drop(2)
                line.startsWith("* ") -> line.drop(2)
                else -> return null
            }
            val (done, afterBox) = when {
                rest.startsWith("[x] ") || rest.startsWith("[X] ") -> true to rest.drop(4)
                rest.startsWith("[ ] ") -> false to rest.drop(4)
                else -> return null
            }
            val (human, label) = when {
                afterBox.startsWith("you:") -> true to afterBox.drop(4).trim()
                afterBox.startsWith("human:") -> true to afterBox.drop(6).trim()
                afterBox.startsWith("agent:") -> false to afterBox.drop(6).trim()
                else -> true to afterBox.trim()
            }
            return if (label.isEmpty()) null else RunbookStep(label.take(180), human, done)
        }
    }
}

private fun directiveLine(line: String): String? {
    var indent = 0
    while (indent < line.length && (line[indent] == ' ' || line[indent] == '\t')) {
        if (line[indent] == '\t') return null
        indent++
    }
    return if (indent <= 3) line.trim() else null
}

/** Line-based Markdown blocks for streaming chat rendering. */
sealed class MarkdownBlock {
    data class Paragraph(val text: String) : MarkdownBlock()
    data class Heading(val level: Int, val text: String) : MarkdownBlock()
    data class Code(val language: String?, val text: String) : MarkdownBlock()
    data class BulletList(val ordered: Boolean, val start: Int, val items: List<Item>) : MarkdownBlock()
    data class Quote(val text: String) : MarkdownBlock()
    data class Table(val header: List<String>, val rows: List<List<String>>) : MarkdownBlock()
    data object Rule : MarkdownBlock()

    data class Item(val text: String, val depth: Int = 0, val checked: Boolean? = null)

    companion object {
        fun parse(text: String): List<MarkdownBlock> {
            val lines = text.split("\n").map { it.removeSuffix("\r") }
            val blocks = mutableListOf<MarkdownBlock>()
            var i = 0
            while (i < lines.size) {
                val line = lines[i]
                val fence = parseFence(line)
                val heading = parseHeading(line)
                when {
                    line.isBlank() -> i++
                    fence != null -> {
                        i++
                        val body = mutableListOf<String>()
                        while (i < lines.size) {
                            val l = lines[i++]
                            if (closesFence(l, fence.first, fence.second)) break
                            body.add(l)
                        }
                        blocks.add(Code(fence.third, body.joinToString("\n")))
                    }
                    heading != null -> {
                        blocks.add(heading)
                        i++
                    }
                    isRule(line) -> {
                        blocks.add(Rule)
                        i++
                    }
                    parseQuote(line) != null -> {
                        val body = mutableListOf<String>()
                        while (i < lines.size) {
                            val q = parseQuote(lines[i]) ?: break
                            body.add(q)
                            i++
                        }
                        blocks.add(Quote(body.joinToString("\n")))
                    }
                    parseListItem(line) != null -> {
                        val first = parseListItem(line)!!
                        val items = mutableListOf<Item>()
                        while (i < lines.size) {
                            val cur = lines[i]
                            val parsed = parseListItem(cur)
                            when {
                                parsed != null && (parsed.ordered == first.ordered || parsed.indent > first.indent) -> {
                                    items.add(Item(parsed.text, ((parsed.indent - first.indent) / 2).coerceAtLeast(0), parsed.checked))
                                    i++
                                }
                                cur.isBlank() -> {
                                    val nextNonBlank = lines.drop(i + 1).firstOrNull { it.isNotBlank() }
                                    val nextItem = nextNonBlank?.let { parseListItem(it) }
                                    if (nextItem != null && (nextItem.ordered == first.ordered || nextItem.indent > first.indent)) i++ else break
                                }
                                (cur.startsWith(" ") || cur.startsWith("\t")) && items.isNotEmpty() && parseFence(cur) == null -> {
                                    val prev = items.removeLast()
                                    items.add(prev.copy(text = prev.text + "\n" + cur.trim()))
                                    i++
                                }
                                else -> break
                            }
                        }
                        blocks.add(BulletList(first.ordered, first.number, items))
                    }
                    i + 1 < lines.size && '|' in line && isTableDelimiter(lines[i + 1]) -> {
                        val header = splitCells(line)
                        i += 2
                        val rows = mutableListOf<List<String>>()
                        while (i < lines.size && '|' in lines[i] && lines[i].isNotBlank()) {
                            val cells = splitCells(lines[i]).toMutableList()
                            while (cells.size < header.size) cells.add("")
                            rows.add(cells.take(header.size))
                            i++
                        }
                        blocks.add(Table(header, rows))
                    }
                    else -> {
                        val body = mutableListOf<String>()
                        while (i < lines.size) {
                            val cur = lines[i]
                            if (cur.isBlank()) break
                            if (body.isNotEmpty() && startsBlock(cur)) break
                            body.add(cur)
                            i++
                        }
                        blocks.add(Paragraph(body.joinToString("\n")))
                    }
                }
            }
            return blocks
        }

        internal fun parseFence(line: String): Triple<Char, Int, String?>? {
            val indent = line.takeWhile { it == ' ' }.length
            if (indent > 3) return null
            val rest = line.drop(indent)
            val marker = rest.firstOrNull() ?: return null
            if (marker != '`' && marker != '~') return null
            val len = rest.takeWhile { it == marker }.length
            if (len < 3) return null
            val info = rest.drop(len).trim()
            if (marker == '`' && '`' in info) return null
            val lang = info.split(' ').firstOrNull()?.takeIf { it.isNotEmpty() }
            return Triple(marker, len, lang)
        }

        internal fun closesFence(line: String, marker: Char, len: Int): Boolean {
            val rest = line.dropWhile { it == ' ' }
            val run = rest.takeWhile { it == marker }.length
            return run >= len && rest.drop(run).isBlank()
        }

        private fun startsBlock(line: String): Boolean =
            parseFence(line) != null || parseHeading(line) != null || isRule(line) || parseQuote(line) != null || parseListItem(line) != null

        private fun parseHeading(line: String): Heading? {
            val indent = line.takeWhile { it == ' ' }.length
            if (indent > 3) return null
            val rest = line.drop(indent)
            val level = rest.takeWhile { it == '#' }.length
            if (level !in 1..6) return null
            val after = rest.drop(level)
            if (after.isNotEmpty() && after[0] != ' ' && after[0] != '\t') return null
            return Heading(level, after.trim().trimEnd('#').trim())
        }

        private fun isRule(line: String): Boolean {
            if (line.takeWhile { it == ' ' }.length > 3) return false
            val marks = line.filterNot { it.isWhitespace() }
            val first = marks.firstOrNull() ?: return false
            return marks.length >= 3 && first in "-*_" && marks.all { it == first }
        }

        private fun parseQuote(line: String): String? {
            val rest = line.dropWhile { it == ' ' }
            if (line.length - rest.length > 3 || !rest.startsWith(">")) return null
            val inner = rest.drop(1)
            return if (inner.startsWith(" ")) inner.drop(1) else inner
        }

        private data class ParsedItem(val indent: Int, val ordered: Boolean, val number: Int, val text: String, val checked: Boolean?)

        private fun parseListItem(line: String): ParsedItem? {
            var indent = 0
            var idx = 0
            while (idx < line.length && (line[idx] == ' ' || line[idx] == '\t')) {
                indent += if (line[idx] == '\t') 4 else 1
                idx++
            }
            val rest = line.drop(idx)
            if (rest.isEmpty()) return null
            var ordered = false
            var num = 1
            val body: String
            if (rest[0] in "-*+") {
                body = rest.drop(1)
            } else {
                val digits = rest.takeWhile { it.isDigit() }
                if (digits.length !in 1..9) return null
                val after = rest.drop(digits.length)
                if (after.isEmpty() || (after[0] != '.' && after[0] != ')')) return null
                ordered = true
                num = digits.toIntOrNull() ?: return null
                body = after.drop(1)
            }
            if (body.isNotEmpty() && body[0] != ' ' && body[0] != '\t') return null
            var text = body.trim()
            val checked = when {
                text.startsWith("[ ] ") || text == "[ ]" -> { text = text.drop(3).trim(); false }
                text.startsWith("[x] ", ignoreCase = true) || text.equals("[x]", ignoreCase = true) -> { text = text.drop(3).trim(); true }
                else -> null
            }
            return ParsedItem(indent, ordered, num, text, checked)
        }

        private fun isTableDelimiter(line: String): Boolean {
            if ('-' !in line) return false
            val cells = splitCells(line)
            return cells.isNotEmpty() && cells.all { cell ->
                val core = cell.removePrefix(":").removeSuffix(":")
                core.isNotEmpty() && core.all { it == '-' }
            }
        }

        private fun splitCells(line: String): List<String> {
            val cells = mutableListOf<String>()
            val cur = StringBuilder()
            var inCode = false
            var escaped = false
            for (c in line.trim()) {
                when {
                    escaped -> { cur.append(c); escaped = false }
                    c == '\\' -> { escaped = true; cur.append(c) }
                    c == '`' -> { inCode = !inCode; cur.append(c) }
                    c == '|' && !inCode -> { cells.add(cur.toString()); cur.setLength(0) }
                    else -> cur.append(c)
                }
            }
            cells.add(cur.toString())
            if (cells.firstOrNull()?.isBlank() == true) cells.removeFirst()
            if (cells.lastOrNull()?.isBlank() == true) cells.removeLast()
            return cells.map { it.trim().replace("\\|", "|") }
        }
    }
}

/** Parsed agent reply with effects, interactions, cues, and Markdown blocks. */
data class AgentMessage(
    val parts: List<Part>,
    val screen: ScreenEffect? = null,
) {
    sealed class Part {
        data class Markdown(val blocks: List<MarkdownBlock>) : Part()
        data class Bubble(val effect: BubbleEffect, val blocks: List<MarkdownBlock>) : Part()
        data class Interaction(val interaction: AgentInteraction) : Part()
        data class Cue(val cue: InteractionCue) : Part()
    }

    val interactions: List<AgentInteraction> get() = parts.mapNotNull { (it as? Part.Interaction)?.interaction }
    val cues: List<InteractionCue> get() = parts.mapNotNull { (it as? Part.Cue)?.cue }

    fun gist(limit: Int = 48): String {
        val para = parts.asSequence().flatMap { part ->
            when (part) {
                is Part.Markdown -> part.blocks.asSequence()
                is Part.Bubble -> part.blocks.asSequence()
                else -> emptySequence()
            }
        }.filterIsInstance<MarkdownBlock.Paragraph>().firstOrNull()?.text ?: return ""
        return InlineTextSize.plain(para).replace("\n", " ").trim().take(limit)
    }

    companion object {
        const val MAX_BUBBLES = 8

        fun rowLine(line: String): String {
            val words = line.split(Regex("\\s+")).filter { token ->
                token.isNotEmpty() &&
                    token != ":::" &&
                    token != "::cue" &&
                    BubbleEffect.fromOpening(token) == null &&
                    ScreenEffect.fromLine(token) == null &&
                    InteractionDirective.opening(token) == null
            }
            return InlineTextSize.plain(words.joinToString(" "))
        }

        fun parse(text: String): AgentMessage {
            val lines = text.split("\n").map { it.removeSuffix("\r") }
            val parts = mutableListOf<Part>()
            var screen: ScreenEffect? = null
            val md = mutableListOf<String>()
            var fence: Pair<Char, Int>? = null
            var bubbles = 0
            var i = 0

            fun flush() {
                if (md.isNotEmpty()) {
                    val blocks = MarkdownBlock.parse(md.joinToString("\n"))
                    if (blocks.isNotEmpty()) parts.add(Part.Markdown(blocks))
                    md.clear()
                }
            }

            while (i < lines.size) {
                val line = lines[i++]
                if (fence != null) {
                    if (MarkdownBlock.closesFence(line, fence.first, fence.second)) fence = null
                    md.add(line)
                    continue
                }
                val openFence = MarkdownBlock.parseFence(line)
                if (openFence != null) {
                    fence = openFence.first to openFence.second
                    md.add(line)
                    continue
                }
                val screenHit = ScreenEffect.fromLine(line)
                if (screenHit != null) {
                    if (screen == null) screen = screenHit
                    continue
                }
                val cueHit = InteractionCue.fromLine(line)
                if (cueHit != null) {
                    flush()
                    parts.add(Part.Cue(cueHit))
                    continue
                }
                val interHit = InteractionDirective.opening(line)
                if (interHit != null) {
                    flush()
                    val inner = mutableListOf<String>()
                    var innerFence: Pair<Char, Int>? = null
                    while (i < lines.size) {
                        val l = lines[i++]
                        if (innerFence != null) {
                            if (MarkdownBlock.closesFence(l, innerFence.first, innerFence.second)) innerFence = null
                        } else if (BubbleEffect.closes(l)) {
                            break
                        } else {
                            MarkdownBlock.parseFence(l)?.let { innerFence = it.first to it.second }
                        }
                        inner.add(l)
                    }
                    parts.add(Part.Interaction(AgentInteraction.parse(interHit.first, interHit.second, inner.joinToString("\n"))))
                    continue
                }
                val bubbleHit = BubbleEffect.fromOpening(line)
                if (bubbleHit != null) {
                    flush()
                    val inner = mutableListOf<String>()
                    var innerFence: Pair<Char, Int>? = null
                    while (i < lines.size) {
                        val l = lines[i++]
                        if (innerFence != null) {
                            if (MarkdownBlock.closesFence(l, innerFence.first, innerFence.second)) innerFence = null
                        } else if (BubbleEffect.closes(l)) {
                            break
                        } else {
                            val nestedScreen = ScreenEffect.fromLine(l)
                            if (nestedScreen != null) {
                                if (screen == null) screen = nestedScreen
                                continue
                            }
                            MarkdownBlock.parseFence(l)?.let { innerFence = it.first to it.second }
                        }
                        inner.add(l)
                    }
                    val blocks = MarkdownBlock.parse(inner.joinToString("\n"))
                    if (blocks.isNotEmpty()) {
                        if (bubbles < MAX_BUBBLES) {
                            bubbles++
                            parts.add(Part.Bubble(bubbleHit, blocks))
                        } else {
                            parts.add(Part.Markdown(blocks))
                        }
                    }
                    continue
                }
                md.add(line)
            }
            flush()
            return AgentMessage(parts, screen)
        }
    }
}
