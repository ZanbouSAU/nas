package com.example.nasclientandroid.data

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/**
 * 已验证并规范化的服务器基地址。
 *
 * 仅回环、模拟器、私有网络、链路本地和 mDNS 主机允许使用 HTTP；公网必须使用 HTTPS。
 */
class ServerAddress private constructor(
    val baseUrl: HttpUrl,
) {
    val displayValue: String = baseUrl.toString().removeSuffix("/")
    val usesUnencryptedHttp: Boolean = baseUrl.scheme == "http"

    fun endpoint(path: String, query: Map<String, String> = emptyMap()): HttpUrl {
        val builder = baseUrl.newBuilder()
        val cleanPath = path.trim('/')
        if (cleanPath.isNotEmpty()) {
            builder.addPathSegments(cleanPath)
        }
        query.forEach { (name, value) -> builder.addQueryParameter(name, value) }
        return builder.build()
    }

    override fun equals(other: Any?): Boolean =
        other is ServerAddress && baseUrl == other.baseUrl

    override fun hashCode(): Int = baseUrl.hashCode()

    companion object {
        const val DEFAULT = "http://10.0.2.2:6182"

        fun parse(rawValue: String): ServerAddress {
            val trimmed = rawValue.trim()
            require(trimmed.isNotEmpty()) { "服务器地址不能为空。" }
            require(trimmed.none(Char::isISOControl)) { "服务器地址不能包含控制字符。" }
            val parsed = trimmed.toHttpUrlOrNull()
                ?: throw IllegalArgumentException("服务器地址无效，请包含 HTTP/HTTPS 协议和端口。")
            require(parsed.scheme == "http" || parsed.scheme == "https") {
                "仅支持 HTTP 或 HTTPS。"
            }
            require(parsed.username.isEmpty() && parsed.password.isEmpty()) {
                "服务器地址不能包含用户名或密码。"
            }
            require(parsed.querySize == 0 && parsed.fragment == null) {
                "服务器地址不能包含查询参数或片段。"
            }
            require(parsed.pathSegments.none { it == "." || it == ".." }) {
                "服务器地址路径无效。"
            }
            if (parsed.scheme == "http") {
                require(isLocalHost(parsed.host)) {
                    "远程服务器必须使用 HTTPS；HTTP 仅限本机、模拟器或局域网。"
                }
            }
            val normalizedPath = parsed.encodedPath.trimEnd('/').ifEmpty { "/" }
            val normalized = parsed.newBuilder()
                .encodedPath(normalizedPath)
                .query(null)
                .fragment(null)
                .build()
            return ServerAddress(normalized)
        }

        internal fun isLocalHost(host: String): Boolean {
            val normalized = host.lowercase().trim('[', ']')
            if (
                normalized == "localhost" ||
                normalized == "::1" ||
                normalized.endsWith(".local")
            ) {
                return true
            }
            if (
                normalized.startsWith("fe80:") ||
                normalized.startsWith("fc") ||
                normalized.startsWith("fd")
            ) {
                return true
            }
            val octets = normalized.split('.')
            if (octets.size != 4) return false
            val values = octets.map { it.toIntOrNull() ?: return false }
            if (values.any { it !in 0..255 }) return false
            val first = values[0]
            val second = values[1]
            return first == 10 ||
                first == 127 ||
                (first == 169 && second == 254) ||
                (first == 172 && second in 16..31) ||
                (first == 192 && second == 168)
        }
    }
}
