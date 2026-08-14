const IDENTIFIER_START = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_"];
const IDENTIFIER_CONTINUE = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_0123456789-"];
const RESERVED_WORDS = ["include", "true", "false", "null"];

function characterClass(characters) {
  return `[${characters.map(character => character === "-" ? "\\-" : character).join("")}]`;
}

function identifierPattern() {
  const reservedInitials = new Set(RESERVED_WORDS.map(word => word[0]));
  const alternatives = [
    `${characterClass(IDENTIFIER_START.filter(character => !reservedInitials.has(character)))}${characterClass(IDENTIFIER_CONTINUE)}*`,
  ];

  for (const word of RESERVED_WORDS) {
    for (let length = 1; length < word.length; length++) {
      const prefix = word.slice(0, length);
      alternatives.push(prefix);
      alternatives.push(
        `${prefix}${characterClass(IDENTIFIER_CONTINUE.filter(character => character !== word[length]))}${characterClass(IDENTIFIER_CONTINUE)}*`,
      );
    }
    alternatives.push(`${word}${characterClass(IDENTIFIER_CONTINUE)}+`);
  }

  return new RegExp(alternatives.join("|"));
}

module.exports = grammar({
  name: "scon",

  word: $ => $.identifier,

  conflicts: $ => [
    [$.object_body],
    [$._member_separator],
  ],

  extras: $ => [
    /[ \t]/,
    $.comment,
  ],

  rules: {
    document: $ => optional(choice(
      seq(repeat($._newline), $.object, repeat($._newline)),
      seq(repeat($._newline), $.object_body),
      repeat1($._newline),
    )),

    object: $ => choice(
      seq("{", repeat($._newline), "}"),
      seq("{", repeat($._newline), $.object_body, "}"),
    ),

    // Factoring the body this way makes it impossible for an object spread to
    // occur after an include or field while still allowing any number of
    // leading spreads.
    object_body: $ => prec.right(1, seq(
      repeat(seq($.object_spread, $._member_separator)),
      choice($.object_spread, $._local_member),
      repeat(seq($._member_separator, $._local_member)),
      optional($._member_separator),
    )),

    _local_member: $ => choice($.include_directive, $.field),

    _member_separator: $ => prec.right(choice(
      seq(",", repeat($._newline)),
      seq(repeat1($._newline), optional(","), repeat($._newline)),
    )),

    include_directive: $ => seq(
      alias($.include_keyword, "include"),
      token.immediate(/[ \t]+/),
      alias($.include_path, $.string),
    ),

    field: $ => seq(
      $.path,
      choice(
        seq("=", $.value),
        $.object,
      ),
    ),

    value: $ => choice(
      $.object,
      $.array,
      $.string,
      $.number,
      $.boolean,
      $.null,
      $.substitution,
    ),

    array: $ => seq(
      "[",
      optional(seq(
        repeat($._newline),
        $.array_item,
        repeat(seq(",", repeat($._newline), $.array_item)),
        optional(","),
      )),
      repeat($._newline),
      "]",
    ),

    array_item: $ => choice(
      $.array_spread,
      $.value,
    ),

    object_spread: $ => seq("...", $.substitution),

    array_spread: $ => seq("...", $.substitution),

    substitution: $ => seq("${", $.path, "}"),

    path: $ => seq(
      $.path_segment,
      repeat(seq(".", $.path_segment)),
    ),

    path_segment: $ => choice(
      $.identifier,
      $.string,
    ),

    boolean: _ => choice("true", "false"),

    null: _ => "null",

    include_keyword: _ => token(prec(1, "include")),

    identifier: _ => token(identifierPattern()),

    number: _ => token(/-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?/),

    string: _ => token(seq(
      "\"",
      repeat(choice(
        /[^"\\\x00-\x1F]/,
        /\\["\\\/bfnrt$]/,
        /\\u[0-9A-Ca-cE-Fa-ce-f][0-9A-Fa-f]{3}/,
        /\\u[Dd][0-7][0-9A-Fa-f]{2}/,
      )),
      "\"",
    )),

    include_path: _ => token(seq(
      "\"",
      repeat(choice(
        /[^"\\$\x00-\x1F]/,
        /\\["\\\/bfnrt$]/,
        /\\u[0-9A-Ca-cE-Fa-ce-f][0-9A-Fa-f]{3}/,
        /\\u[Dd][0-7][0-9A-Fa-f]{2}/,
      )),
      "\"",
    )),

    comment: _ => token(choice(
      seq("#", /[^\r\n]*/),
      seq("//", /[^\r\n]*/),
    )),

    _newline: _ => /\r?\n/,
  },
});
