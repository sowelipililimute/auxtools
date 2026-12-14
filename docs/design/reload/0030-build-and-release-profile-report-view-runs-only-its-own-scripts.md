# Restricting the profile report webview to its own scripts

The VS Code extension displays the launcher's HTML profile report inside a webview. Because the
report embeds profile data containing names from the world, that data could contain markup.

When writing the embedded JSON, `html` escapes every `<` as `\u003c`. That prevents a raw `<` inside
the `<script>` element from closing it early (for example `</script>` in a name) and guarantees that
every `<script>` and `<style>` tag in the document belongs to the page itself. The replacement is
harmless because JSON contains `<` only inside strings, where `\u003c` means the same.

`confined` injects a Content Security Policy allowing only scripts and styles with a random nonce,
and adds that nonce to every `<script>` and `<style>` tag. The rewrite fails closed: a page without
`<head>` receives the policy at its start and no nonces, so none of its scripts or styles run. The
tag rewrite is safe only because the launcher escapes `<`. Without that escape, embedded world data
could inject a `<script>` tag that would receive the nonce.

## Applies to

- `editors/vscode/report.js`: `confined`
- `auxtools-cli/src/profile.rs`: `html`
