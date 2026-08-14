package io.github.realmlabs.scon

public sealed interface SconValue {
    public data object Null : SconValue
    public data class Bool(val value: Boolean) : SconValue
    public data class Number(val value: SconNumber) : SconValue
    public data class StringValue(val value: String) : SconValue
    public data class ArrayValue(val values: List<SconValue>) : SconValue
    public data class ObjectValue(val values: LinkedHashMap<String, SconValue>) : SconValue
}

public sealed interface SconNumber {
    public fun toSconString(): String
    public fun asLongOrNull(): Long?
    public fun asULongOrNull(): ULong?
    public fun asDouble(): Double

    public data class I64(val value: Long) : SconNumber {
        override fun toSconString(): String = value.toString()
        override fun asLongOrNull(): Long = value
        override fun asULongOrNull(): ULong? = if (value >= 0) value.toULong() else null
        override fun asDouble(): Double = value.toDouble()
    }

    public data class U64(val value: ULong) : SconNumber {
        override fun toSconString(): String = value.toString()
        override fun asLongOrNull(): Long? = if (value <= Long.MAX_VALUE.toULong()) value.toLong() else null
        override fun asULongOrNull(): ULong = value
        override fun asDouble(): Double = value.toDouble()
    }

    public data class F64(val value: Double) : SconNumber {
        override fun toSconString(): String = canonicalF64Text(value)
        override fun asLongOrNull(): Long? = null
        override fun asULongOrNull(): ULong? = null
        override fun asDouble(): Double = value
    }

    public companion object {
        public fun parse(raw: String): SconNumber {
            return if (raw.indexOf('.') >= 0 || raw.indexOf('e') >= 0 || raw.indexOf('E') >= 0) {
                val value = raw.toDoubleOrNull()
                    ?: throw invalidNumber(raw)
                if (!value.isFinite()) throw invalidNumber(raw)
                F64(value)
            } else if (raw == "-0") {
                throw invalidNumber(raw)
            } else if (raw.startsWith("-")) {
                I64(raw.toLongOrNull() ?: throw invalidNumber(raw))
            } else {
                U64(raw.toULongOrNull() ?: throw invalidNumber(raw))
            }
        }

        private fun invalidNumber(raw: String): SconException =
            SconException(
                SconError(
                    code = SconErrorCode.InvalidNumber,
                    message = "invalid SCON number: $raw",
                ),
            )
    }

}

private fun canonicalF64Text(value: Double): String {
    if (value == 0.0) {
        return if (value.toRawBits() < 0) "-0.0" else "0.0"
    }
    return normalizeShortestDecimal(value.toString())
}

private fun normalizeShortestDecimal(text: String): String {
    val negative = text.startsWith('-')
    val unsigned = if (negative) text.substring(1) else text
    val exponentAt = unsigned.indexOfAny(charArrayOf('e', 'E'))
    val significand = if (exponentAt >= 0) unsigned.substring(0, exponentAt) else unsigned
    val explicitExponent = if (exponentAt >= 0) unsigned.substring(exponentAt + 1).toInt() else 0
    val pointAt = significand.indexOf('.')
    val integerDigits = if (pointAt >= 0) pointAt else significand.length
    var digits = significand.replace(".", "")
    val leadingZeroes = digits.indexOfFirst { it != '0' }.let { if (it < 0) digits.length else it }
    if (leadingZeroes == digits.length) return if (negative) "-0.0" else "0.0"
    digits = digits.substring(leadingZeroes).trimEnd('0')
    val decimalPosition = integerDigits + explicitExponent - leadingZeroes
    val scientificExponent = decimalPosition - 1
    val body = if (scientificExponent in -6..20) {
        when {
            decimalPosition <= 0 -> "0." + "0".repeat(-decimalPosition) + digits
            decimalPosition >= digits.length -> digits + "0".repeat(decimalPosition - digits.length) + ".0"
            else -> digits.substring(0, decimalPosition) + "." + digits.substring(decimalPosition)
        }
    } else {
        val mantissa = if (digits.length == 1) digits else digits.substring(0, 1) + "." + digits.substring(1)
        mantissa + "e" + (if (scientificExponent >= 0) "+" else "") + scientificExponent
    }
    return if (negative) "-$body" else body
}
