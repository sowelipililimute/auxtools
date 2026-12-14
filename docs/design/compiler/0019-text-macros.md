# Encoding text macros with BYOND's sentence, color, and embed rules

DreamMaker encodes text macros and embedded values into strings with `0xFF` codes and resolves some
of them, such as sentence-start capitalization, at compile time. Because the encoded string goes
into the string table, a single-byte difference changes the string ID, the bytecode, and the
runtime text.

## Sentence start

- Closing a tag restores the sentence-start state from before the tag. A lone `>` restores the state
  from the last tag start, or the string's initial state.
- Sentence detection reads a color macro's code byte as a character: blue (code `33`, `!`) starts a
  sentence, green and black (codes `32` and `34`, space and quote) leave the state unchanged, and
  every other color code ends the sentence start.

## Colors, styles, and embeds

- A new color ends the previous color, repeating a style ends that style, and repeating the current
  color resets all colors with code `30`. A macro that ends a color or style removes the space
  before it instead of the space after it.
- In DreamMaker (515.1637 and 516.1689), a closing style or color macro deletes the preceding byte
  whenever that byte is `0x20`, even when it is the code byte of `\green` (code `32`, `0x20`). So
  `"\green \red["` compiles to `FF FF 1F 5B`, dropping `\green`'s code byte and leaving `0xFF`
  followed directly by `0xFF`. dmasm drops the byte the same way, and auxtools' renderer reads
  `0xFF` followed by `0xFF` as `\green` followed by the next macro.
- DreamMaker (515.1637 and 516.1689) refuses `\strike` with
  `undefined text macro or escape sequence: \strike`, and dmasm refuses it too. Whether any BYOND
  build accepts `\strike` is not known.
- In `\ref [x]`, the space goes before the macro, and the macro consumes the value right after it.
- `\th` immediately after an embedded value turns it into an ordinal, replacing the value's embed
  code.
- Only the first reference macro applies to the next embedded value, unless an earlier article
  already consumed that value.
- `\ ` produces nothing and marks the end of a line continuation's indentation.
- A macro name continues across ASCII letters, ASCII digits, and non-ASCII bytes: DreamMaker
  (515.1637 and 516.1689) reads `"[x]\thé"` as an embed, `\t`, `h`, and `é`, and reads `"[n]\th1"`
  as a tab followed by `h1`, not the ordinal `\th` followed by `1`. Deliberate limit: dmasm refuses
  a text macro directly followed by an ASCII digit as unsupported (see
  [refusing cursed DM code as unsupported](0037-cursed-code-is-unsupported.md)). The escapes `\n` and
  `\t` followed by a digit (`"\n1"`, `"\t1"`) are not macros and compile normally.
- DreamMaker encodes a byte escape `\xNN` as the UTF-8 of U+00NN rather than the raw byte, so
  `"\xff\x41"` becomes `C3 BF 41`. dmasm does the same.

## Applies to

- `dmasm/compiler/src/compiler/strings.rs`: `text_byte`, `push`, and macro handling
- `auxtools/src/text_macros.rs`: `dm_source`, `Renderer`
