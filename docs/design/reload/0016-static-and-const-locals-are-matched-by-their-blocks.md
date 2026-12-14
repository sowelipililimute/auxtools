# Matching `static` and `const` locals by enclosing blocks

Recompiled code renumbers its `static` and `const` locals, so each new local must be paired with the
old local whose slot it inherits, even when several blocks declare the same name. Both the launcher
(matching static slots) and
[the global init proc](0004-a-reboot-after-a-reload-runs-dmasms-global-init-proc.md) (renumbering
old statics) pair locals this way.

Each local is identified by its enclosing blocks, outermost first, along with the code heading each
block. A `for` loop's head (its init and increment) is its own block around the body, so a static
declared in the head is visible in the body and not after the loop. Pairing matches first by blocks
with their heading code, then by block kinds alone. Locals of one name in blocks of the same kinds
that cannot be paired one to one are not guessed and are returned as `Unmatched`. A new local with
no old local of that kind is new.

DreamMaker builds a static's initializer that names another static of the same proc declared later
in the same block (`var/static/count = length(letters)` followed by
`var/static/list/letters = list(1, 2)`). `visible_at` lists the statics and consts declared before
the static, and `later_at` collects those declared after it in the same or enclosing blocks so that
the compiler refuses an initializer that reads one (see
[refusing undefined variables and fields](../compiler/0036-refusing-undefined-variables-and-fields.md)).

## Applies to

- `dmasm/reload/src/reload/locals.rs`: `Declared`, `Step`, `declared`, `visible_at`, `later_at`,
  `matched`
