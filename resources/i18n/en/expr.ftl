# SPDX-License-Identifier: GPL-3.0-or-later
# Errors in expressions, text templates and page range expressions. Id: expr-<ErrorKind::code>.

expr-unexpected-char = Unexpected character “{ $char }”.
expr-bad-number = The number is not written correctly.
expr-unknown-unit = Unknown unit “{ $unit }”. Possible units are mm, cm, in, pt and px@dpi.
expr-unterminated-string = The text lacks its closing quote.
expr-bad-escape = Unknown escape “\{ $char }”.
expr-unexpected-token = Unexpected: { $token }.
expr-unexpected-end = The expression ends too early.
expr-unclosed-placeholder = The placeholder lacks its closing brace.
expr-unbalanced-if = “{"{"}if{"}"}” and “{"{"}end{"}"}” do not match.
expr-unknown-variable = Unknown variable “{ $name }”.
expr-unknown-function = Unknown function “{ $name }”.
expr-wrong-argument-count = { $function } expects { $expected } arguments.
expr-type-mismatch = The values do not fit together ({ $detail }).
expr-division-by-zero = Division by zero.
expr-bad-format = The format specifier “{ $spec }” does not fit the value.
expr-page-out-of-range = Page { $page } is outside 1 to { $count }.
expr-bad-step = The step must be at least 1.
