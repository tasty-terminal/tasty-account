// Runs the generated Kotlin against a local server: a wait of any length that the Hub asks for has to
// arrive in Kotlin with the error it belongs to. Kotlin has signed integers and times, so 2^63 seconds
// and more are the values that can get lost there. The name of an account must not show in the text of
// a record, which Kotlin would write from all of its fields. Run by scripts/check-ffi-bindgen.sh.

import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import kotlin.system.exitProcess
import uniffi.tasty_account.*

private const val ACCOUNT = "00112233-4455-6677-8899-aabbccddeeff"

private class Store : TokenStore {
    var expiresIn: ULong? = null

    override fun save(tokens: TokenSet) {
        expiresIn = tokens.expiresInSeconds()
    }

    override fun clear() {}
}

private fun same(expected: Any?, actual: Any?) {
    check(expected == actual) { "expected $expected, got $actual" }
}

private fun run(server: HttpServer, seconds: ULong) {
    server.createContext("/") { exchange ->
        exchange.requestBody.readBytes()
        if (exchange.requestURI.path == "/api/v1/app-auth/token") {
            val body = """{"access_token":"a","token_type":"Bearer","expires_in":$seconds,
                "refresh_token":"r","scope":"settings-slots","account_id":"$ACCOUNT"}""".toByteArray()
            exchange.sendResponseHeaders(200, body.size.toLong())
            exchange.responseBody.write(body)
        } else {
            exchange.responseHeaders.add("Retry-After", seconds.toString())
            exchange.sendResponseHeaders(503, -1)
        }
        exchange.close()
    }
    server.start()
    val store = Store()
    val client = HubClient("http://127.0.0.1:${server.address.port}")
    val session = HubSession.restore(client, ACCOUNT, "r".toByteArray(), store)
    val save = SlotSave(ACCOUNT, 1u.toUByte(), 5uL, 1uL, byteArrayOf(1))
    val error = runCatching { session.saveSlot(save) }.exceptionOrNull()
    same(seconds, store.expiresIn)
    check(error is SessionFailure.Unconfirmed) { "expected Unconfirmed, got $error" }
    same(UnconfirmedKind.NO_RESPONSE, error.kind)
    val next = NextStep.ConfirmOutcome(seconds)
    same(next, error.nextStep())
    val cause = error.failure
    same(next, cause.nextStep())
    val failure = (cause as SessionFailure.Api).failure as ApiFailure.Transient
    same(seconds, failure.failure.retryAfterSeconds)
}

private fun accountNameIsHidden() {
    val account = AccountProfile("mina", LoginProvider.GITHUB)
    same("mina", account.displayName)
    val text = SettingsOverview(ACCOUNT, account, 0uL, null, 0uL, listOf()).toString()
    check("Github" in text && "mina" !in text) { "the account is written as $text" }
}

fun main() {
    try {
        accountNameIsHidden()
    } catch (error: Throwable) {
        System.err.println("the name of an account: $error")
        exitProcess(1)
    }
    val limit = 1uL shl 63
    for (seconds in listOf(30uL, limit - 1uL, limit, ULong.MAX_VALUE)) {
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        try {
            run(server, seconds)
        } catch (error: Throwable) {
            System.err.println("a wait of $seconds seconds: $error")
            exitProcess(1)
        } finally {
            server.stop(0)
        }
    }
}
