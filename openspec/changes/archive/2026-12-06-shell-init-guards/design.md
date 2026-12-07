# Design

## 1. Command arguments alongside `Hook::new`

`Hook::new(bin, subcommand, variable)` stays unchanged so existing callers and snapshots stay byte-identical.
It creates a hook with one argument (`subcommand`) and one `require_set(variable)` guard.

`Hook::command(bin, args)` declares a binary name and an iterator of plain argument words, validated by `is_arg_word`:

- non-empty;
- every character is an ASCII letter, digit, `-`, or `_`;
- starts with an ASCII letter, digit, or `-`;
- contains at least one ASCII letter or digit (rejecting bare `-` or `--`).

`Hook::arg(arg)` appends one validated argument word to an existing `Hook`.
When `args` is empty, the script runs `command <bin>` with no trailing space.

Alternative considered: loosening `Hook::new`'s `subcommand` validator to accept leading `-`.
Rejected because existing tests pin `Hook::new(bin, "-pick", var)` as `HookError::Subcommand`, and callers with flags or multiple arguments still need a multi-argument form.

## 2. Composable environment guards

`Hook` stores an ordered `Vec<EnvGuard>` behind three consuming builder methods that follow the crate's no-`with_` naming rule:

1. `Hook::require_set(variable)`: variable is set and non-empty.
2. `Hook::require_equals(variable, expected)`: variable equals an exact literal word.
3. `Hook::require_unset(variable)`: variable is unset or empty.

`variable` uses the existing `is_variable_name` validator (`[A-Za-z_][A-Za-z0-9_]*`).
`expected` uses `is_expected_word`: non-empty, starts with an ASCII letter or digit, and contains only ASCII letters, digits, `-`, `_`, or `.`.
Disallowing leading `-` keeps `test "$VAR" = value` unambiguous in every `test` implementation and keeps `shellcheck --enable=all` quiet with no quoting pitfalls.

Alternative considered: exposing a public `EnvGuard` enum or a shell-expression string.
Rejected because raw shell strings break ctl-core's ownership of shell syntax.
Keeping `EnvGuard` private also lets future guard rules join without breaking callers.

## 3. Shell rendering per shell

Each guard renders in declaration order before the `PATH` lookup for `bin`:

| Guard | bash and zsh | fish |
|:--|:--|:--|
| `require_set(V)` | `[[ -n ${V-} ]]` | `test -n "$V"` |
| `require_equals(V, E)` | `[[ ${V-} == E ]]` | `test "$V" = E` |
| `require_unset(V)` | `[[ -z ${V-} ]]` | `test -z "$V"` |

Clauses join with `&&` in bash and zsh, and `; and` in fish, followed by `type -P <bin> >/dev/null` (bash), `whence -p <bin> >/dev/null` (zsh), or `command -q <bin>` (fish).
When a hook declares zero guards, the `if` condition checks only that `<bin>` is on `PATH`.
With one `require_set(variable)` guard and one subcommand, the output is byte-identical to `Hook::new`.

## 4. Error variants

`HookError` is `#[non_exhaustive]` and gains two variants:

- `HookError::Arg(String)` for a rejected argument word;
- `HookError::Expected(String)` for a rejected `require_equals` literal value.

Both implement `Display` in lowercase naming the rejected value and allowed characters.
No automatic behaviour is added, so no environment override or disable path applies.
