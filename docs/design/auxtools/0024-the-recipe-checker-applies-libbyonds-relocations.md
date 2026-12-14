# Applying `libbyond.so` relocations in the recipe checker

`libbyond.so` calls its own exported functions through relocations, so those call sites hold
unrelocated addresses on disk. `check_recipes` maps the file the same way the loader does and
applies `R_386_32` and `R_386_PC32` relocations so recipes that follow calls to exports do not land
on wrong addresses. Relocations against undefined (external) symbols are not applied, so a recipe
cannot follow a call into another library.

## Applies to

- `auxtools/examples/check_recipes.rs`
