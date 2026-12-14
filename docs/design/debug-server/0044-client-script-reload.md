# Reloading the client script

BYOND's world data holds the client script's text as a `u32` string ID (`0xFFFF` for none) and a
file list of resource IDs (the included `.dms` files followed by the `client/script` file). Relative
to the file count's offset in the world data (see
[skin and script field offsets](../auxtools/0025-skin-and-script-field-offsets-are-read-from-byonds-code.md)
for how that offset is found), the text field is 8 bytes before it and the file list pointer is 4
bytes before it. A client script reload changes only the text field and leaves the list alone.

Because the text field's offset is derived, the debugger checks before its first write that the
field holds the build's text (identical text shares one interned string ID). On a mismatch, either
the layout guess is wrong or the world is out of date, and the reload is refused rather than writing
to the wrong address.

The field's reference to a string the debugger installed belongs to the debugger and is released
only when the debugger replaces its own string, never the build's string. The record of what was
installed (`OUR_TEXT`) is reset when the world ends.

## Applies to

- `debug_server/src/client_script.rs`: `NO_TEXT`, `fields`, `OUR_TEXT`, `check_built`, `write_text`
