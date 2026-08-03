package com.example.nasclientandroid.data

/**
 * Client-side mirror of the server's logical path component rules.
 *
 * This is an early UX validation layer, not a filesystem sandbox. The server remains authoritative,
 * and callers must never append the result to a local device path or use it to address `.dir`/
 * `.nas-file-v1.json` storage internals.
 */
object RemotePath {
    private const val MAX_COMPONENT_CHARS = 255
    private val reservedNames = buildSet {
        addAll(listOf("CON", "PRN", "AUX", "NUL"))
        (1..9).forEach {
            add("COM$it")
            add("LPT$it")
        }
    }

    fun join(parent: String, child: String): String {
        val safeChild = validateName(child)
        return if (parent.isBlank()) safeChild else "${normalize(parent)}/$safeChild"
    }

    fun parent(path: String): String =
        normalize(path).substringBeforeLast('/', missingDelimiterValue = "")

    fun normalize(path: String): String {
        val trimmed = path.trim().replace('\\', '/').trim('/')
        if (trimmed.isEmpty()) return ""
        val parts = trimmed.split('/')
        require(parts.none { it.isEmpty() || it == "." || it == ".." }) {
            "路径包含无效片段。"
        }
        parts.forEach(::validateName)
        return parts.joinToString("/")
    }

    fun validateName(raw: String): String {
        val value = raw.trim()
        require(value.isNotEmpty()) { "名称不能为空。" }
        require(value.length <= MAX_COMPONENT_CHARS) { "名称过长。" }
        require(value != "." && value != "..") { "名称无效。" }
        require('/' !in value && '\\' !in value) { "名称不能包含路径分隔符。" }
        require(value.none { it.code < 32 || it.code == 127 }) { "名称不能包含控制字符。" }
        require(!value.endsWith(' ') && !value.endsWith('.')) {
            "名称不能以空格或句点结尾。"
        }
        val stem = value.substringBefore('.').uppercase()
        require(stem !in reservedNames) { "该名称为系统保留名称。" }
        return value
    }
}
