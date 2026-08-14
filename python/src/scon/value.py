from __future__ import annotations

from collections import OrderedDict
from dataclasses import dataclass
from math import copysign, isfinite
from typing import Literal

from .error import SconError

NumberKind = Literal["i64", "u64", "f64"]


@dataclass(frozen=True)
class SconNumber:
    kind: NumberKind
    value: int | float

    @staticmethod
    def parse(raw: str) -> SconNumber:
        try:
            if "." in raw or "e" in raw or "E" in raw:
                value = float(raw)
                if not isfinite(value):
                    raise ValueError("float value must be finite")
                return SconNumber("f64", value)
            if raw == "-0":
                raise ValueError("integer negative zero is not canonical")
            value = int(raw, 10)
            if raw.startswith("-"):
                if value < -(1 << 63):
                    raise ValueError("signed integer is below i64 minimum")
                return SconNumber("i64", value)
            if value > (1 << 64) - 1:
                raise ValueError("unsigned integer exceeds u64 maximum")
            return SconNumber("u64", value)
        except ValueError as exc:
            raise SconError("InvalidNumber", f"invalid SCON number {raw!r}: {exc}") from exc

    @staticmethod
    def from_float(value: float) -> SconNumber:
        if not isfinite(value):
            raise SconError("Serde", "non-finite floats cannot be serialized")
        return SconNumber("f64", value)

    def as_i64(self) -> int:
        if self.kind == "i64":
            return int(self.value)
        if self.kind == "u64" and int(self.value) <= (1 << 63) - 1:
            return int(self.value)
        raise SconError("Serde", "integer overflow")

    def as_u64(self) -> int:
        if self.kind == "u64":
            return int(self.value)
        if self.kind == "i64" and int(self.value) >= 0:
            return int(self.value)
        raise SconError("Serde", "integer overflow")

    def as_float(self) -> float:
        return float(self.value)

    def to_text(self) -> str:
        if self.kind == "f64":
            return _canonical_f64_text(float(self.value))
        return str(int(self.value))


def _canonical_f64_text(value: float) -> str:
    if value == 0:
        return "-0.0" if copysign(1.0, value) < 0 else "0.0"
    return _normalize_shortest_decimal(repr(value))


def _normalize_shortest_decimal(text: str) -> str:
    negative = text.startswith("-")
    unsigned = text[1:] if negative else text
    if "e" in unsigned.lower():
        significand, exponent_text = unsigned.lower().split("e", 1)
        explicit_exponent = int(exponent_text)
    else:
        significand = unsigned
        explicit_exponent = 0

    point_at = significand.find(".")
    if point_at < 0:
        point_at = len(significand)
    digits = significand.replace(".", "")
    leading_zeroes = len(digits) - len(digits.lstrip("0"))
    digits = digits[leading_zeroes:]
    if not digits:
        return "-0.0" if negative else "0.0"
    digits = digits.rstrip("0") or "0"
    decimal_position = point_at + explicit_exponent - leading_zeroes
    scientific_exponent = decimal_position - 1

    if -6 <= scientific_exponent <= 20:
        if decimal_position <= 0:
            body = "0." + "0" * -decimal_position + digits
        elif decimal_position >= len(digits):
            body = digits + "0" * (decimal_position - len(digits)) + ".0"
        else:
            body = digits[:decimal_position] + "." + digits[decimal_position:]
    else:
        significand_text = digits if len(digits) == 1 else digits[0] + "." + digits[1:]
        body = f"{significand_text}e{'+' if scientific_exponent >= 0 else ''}{scientific_exponent}"
    return "-" + body if negative else body


class SconArray(list["SconValue"]):
    pass


class SconObject(OrderedDict[str, "SconValue"]):
    pass


SconValue = None | bool | str | SconNumber | SconArray | SconObject


def clone_value(value: SconValue) -> SconValue:
    if isinstance(value, SconArray):
        return SconArray(clone_value(item) for item in value)
    if isinstance(value, SconObject):
        out = SconObject()
        for key, item in value.items():
            out[key] = clone_value(item)
        return out
    return value
