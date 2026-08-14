import { SconError, type Span } from "./error.js";
import type { SconNumber } from "./value.js";

export function parseNumber(raw: string, span: Span): SconNumber {
  try {
    if (/[.eE]/.test(raw)) {
      const value = Number(raw);
      if (!Number.isFinite(value)) {
        throw invalidNumber(raw, span, "float value must be finite");
      }
      return { kind: "f64", value };
    }
    const value = BigInt(raw);
    if (raw === "-0") {
      throw invalidNumber(raw, span, "integer negative zero is invalid");
    }
    if (raw.startsWith("-")) {
      if (value < -(1n << 63n)) {
        throw invalidNumber(raw, span, "signed integer is below i64 minimum");
      }
      return { kind: "i64", value };
    }
    if (value > (1n << 64n) - 1n) {
      throw invalidNumber(raw, span, "unsigned integer exceeds u64 maximum");
    }
    return { kind: "u64", value };
  } catch (error) {
    if (error instanceof SconError) throw error;
    throw invalidNumber(raw, span, "number literal cannot be parsed");
  }
}

export function numberToString(value: SconNumber): string {
  if (value.kind !== "f64") return value.value.toString();
  if (value.value === 0) return Object.is(value.value, -0) ? "-0.0" : "0.0";
  return normalizeShortestDecimal(String(value.value));
}

function normalizeShortestDecimal(text: string): string {
  const negative = text.startsWith("-");
  const unsigned = negative ? text.slice(1) : text;
  const [significand, exponentText] = unsigned.toLowerCase().split("e");
  const explicitExponent = exponentText === undefined ? 0 : Number.parseInt(exponentText, 10);
  const pointAt = significand!.indexOf(".");
  const integerDigits = pointAt < 0 ? significand!.length : pointAt;
  let digits = significand!.replace(".", "");
  const leadingZeroes = digits.match(/^0*/)?.[0].length ?? 0;
  if (leadingZeroes === digits.length) return negative ? "-0.0" : "0.0";
  digits = digits.slice(leadingZeroes).replace(/0+$/, "");
  const decimalPosition = integerDigits + explicitExponent - leadingZeroes;
  const scientificExponent = decimalPosition - 1;
  let body: string;
  if (scientificExponent >= -6 && scientificExponent <= 20) {
    if (decimalPosition <= 0) {
      body = `0.${"0".repeat(-decimalPosition)}${digits}`;
    } else if (decimalPosition >= digits.length) {
      body = `${digits}${"0".repeat(decimalPosition - digits.length)}.0`;
    } else {
      body = `${digits.slice(0, decimalPosition)}.${digits.slice(decimalPosition)}`;
    }
  } else {
    const mantissa = digits.length === 1 ? digits : `${digits[0]}.${digits.slice(1)}`;
    body = `${mantissa}e${scientificExponent >= 0 ? "+" : ""}${scientificExponent}`;
  }
  return negative ? `-${body}` : body;
}

function invalidNumber(raw: string, span: Span, reason: string): SconError {
  return new SconError("InvalidNumber", `invalid SCON number ${JSON.stringify(raw)}: ${reason}`, span);
}
