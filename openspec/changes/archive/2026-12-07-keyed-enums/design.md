# Design

## Context

[`Tagged`][tagged] already reads a node's YAML tag beside its value.
Its `Deserialize` impl requests a newtype by a name only ctl-input's Deserializer answers, and any other Deserializer reads the plain value.
`Keyed<T>` takes the same route.

## Decisions

### 1. The enum stays externally tagged

`T` derives `Deserialize` with no `tag` attribute, so serde's derive calls `deserialize_enum` and never buffers.
`T` implements `VariantKey` with `const KEY: &'static str`.

`Keyed<T>` asks for a newtype named `ctl_input::de::Keyed` and passes `T::KEY` through a seed.
ctl-input's Deserializer answers with an `EnumAccess` over the mapping node:

1. the variant is the string at `KEY`;
2. a unit variant needs no other entry;
3. a struct or newtype variant reads the other entries of the same node as its fields, through the mapping access every struct uses.

Alternative: a derive macro that sets the key.
It lost: a trait impl of one line needs no proc-macro crate, and `check:size` pays nothing for it.

### 2. Other Deserializers refuse it

A `Keyed<T>` read by serde_json or any other Deserializer fails with an error naming ctl-input.
Reading the plain value there would accept a different shape, so the type refuses instead of degrading as `Tagged` does.

### 3. Faults

| Input | Fault sits on |
|:--|:--|
| A mapping without `KEY` | the mapping, naming the key |
| `KEY` set to a name no variant has | the key's value, with the variant names |
| A field the variant refuses or lacks | that field, or the mapping for a missing one |

Unknown entries follow the variant's own `deny_unknown_fields`, as for any struct.

### 4. Output

`Keyed<T>` serializes `T` through a serializer adapter.
The adapter writes a struct variant as one map: `KEY` first, then the fields.
A unit variant writes a map with `KEY` alone.

## Risks

1. The schema of a `Keyed<T>` needs a `oneOf` with a `const` key per variant; the schema work ([CTC-070][ledger]) adds it when a command's input takes one.
2. A newtype variant reads its fields from the same node, so it must wrap a struct.
   A newtype over a scalar is refused with a fault on the mapping.

[tagged]: ../../../../crates/input/src/de/tagged.rs
[ledger]: ../../../../tasks.yaml
