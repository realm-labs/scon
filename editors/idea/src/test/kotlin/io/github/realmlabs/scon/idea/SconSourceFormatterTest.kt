package io.github.realmlabs.scon.idea

import io.github.realmlabs.scon.parseSource
import io.github.realmlabs.scon.resolveSource
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class SconSourceFormatterTest {
    @Test
    fun preservesCommentsAndCompositionSyntax() {
        val source = """
            # root
            defaults{ # inline
            port=8080
            }
            server={host="127.0.0.1",ports=[ # ports
            ...${'$'}{base_ports},9090]}
            include "./extra.scon"
        """.trimIndent()

        val formatted = formatSconSource(source)

        assertEquals(
            "# root\n" +
                "defaults { # inline\n" +
                "  port = 8080\n" +
                "}\n" +
                "server = {\n" +
                "  host = \"127.0.0.1\"\n" +
                "  ports = [\n" +
                "    # ports\n" +
                "    ...${'$'}{base_ports},\n" +
                "    9090\n" +
                "  ]\n" +
                "}\n" +
                "include \"./extra.scon\"\n",
            formatted,
        )
        parseSource(formatted)
    }

    @Test
    fun escapesInterpolationSyntaxInQuotedKeys() {
        val source = "\"\\${'$'}{literal}\" = true"
        val formatted = formatSconSource(source)

        assertTrue(formatted.contains("\"\\${'$'}{literal}\""))
        assertEquals(resolveSource(source), resolveSource(formatted))
    }
}
