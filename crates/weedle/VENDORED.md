Vendored from `weedle2` 5.0.0 (https://github.com/mozilla/uniffi-rs/tree/main/weedle2), MIT.

Changes from upstream, to parse current spec WebIDL (`@webref/idl`):
- `parse` returns an error on trailing input instead of panicking.
- `async_iterable<...>` replaces the old `async iterable<...>` spelling.
- New types: `async_sequence<T>`, `ObservableArray<T>`, `bigint`.
- Generic type arguments accept extended attributes (`sequence<[EnforceRange] long>`).
- `required [EnforceRange] T` dictionary members.
- `const` members in namespaces.
- `callback constructor` definitions.
- `[Exposed=*]` wildcard extended attributes.
- Extended attribute values may be integers and floats (`ReflectDefault=1.0`, `ReflectRange=(0, 8)`).
- `undefined` as a type outside return types (`(Event or undefined)`).
