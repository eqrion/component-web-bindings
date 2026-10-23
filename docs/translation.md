# WebIDL to WIT translation

Status: sketch.

The output targets the component JS-API (`design/mvp/JS-Reference.md`), plus these assumed extensions:

- `union` (component-model #724)
- `[overload]` names (#742)
- `wasm:js/callback` builtin (#743)
- `get`/`set` function sugar (📡 in `WIT.md`)
- `@external-id` on interface items and resource members (🏷️ in `WIT.md`), carried into the instance type so `JSName` sees it
- resource subtyping (unposted)
- JS-API special-cased `cast`/`cast-from`/`upcast` resource members (proposed below)

The goal: when the JS-API binds the generated WIT against the real web platform, every import calls the right WebIDL member, with the right `this`, on JS values WebIDL accepts. Correctness is defined by the JS-API conversion rules, so every rule below is justified by what `ToJSValue`/`ToComponentValue` and `read the imports` actually do. Anything lossy or unsupported produces a diagnostic. Nothing is silently wrong.

## Example

```webidl
[Exposed=Window]
interface Element : Node {
  attribute DOMString id;
  Element? querySelector(DOMString selectors);
};
dictionary AddEventListenerOptions : EventListenerOptions {
  boolean passive; boolean once; AbortSignal signal;
};
```

```wit
package wasm:js;

interface global {
  use callback.{callback};

  resource event-target {
    constructor() -> result<event-target, error>;
    cast: func() -> union<element, node, event-target /* ... */>;
    add-event-listener: func(%type: string, callback: option<borrow<callback>>,
        options: option<add-event-listener-options-or-boolean>) -> result<_, error>;
  }
  resource node: event-target {              // subtyping syntax is a placeholder
    cast-from: static func(value: borrow<event-target>) -> option<node>;
    text-content: get() -> option<string>;
    text-content: set(value: option<string>) -> result<_, error>;
    append-child: func(node: borrow<node>) -> result<node, error>;
  }
  resource element: node {
    cast-from: static func(value: borrow<event-target>) -> option<element>;
    id: get() -> string;
    id: set(value: string) -> result<_, error>;
    query-selector: func(selectors: string) -> result<option<element>, error>;
  }
  record add-event-listener-options {
    capture: option<bool>, passive: option<bool>, once: option<bool>,
    signal: option<borrow<abort-signal>>,
  }
  union add-event-listener-options-or-boolean {
    add-event-listener-options(add-event-listener-options),
    boolean(bool),
  }
  resource error { name: get() -> string; message: get() -> string; }
  resource DOM-exception: error { code: get() -> u16; }
}

interface scope {
  use global.{document as document-type, error};
  use callback.{callback};
  document: get() -> document-type;
  btoa: func(data: string) -> result<string, error>;
  request-animation-frame: func(callback: borrow<callback>) -> result<u32, error>;
}

interface console {
  use global.{js-value};
  @overload(n1) log: func(data1: option<js-value>);   // unrolled variadic, see variadics
}

interface callback {
  resource callback {
    event-listener: static func(rep: u64) -> callback;
  }
}

world window {
  import global;
  @external-id("wasm:js/global") import scope: scope;
  @external-id("wasm:js/global/console") import console: console;
  import callback;
  export callbacks: callbacks;
}

interface callbacks {
  use global.{event};
  resource event-listener { constructor(rep: u64); call: func(event: event); }
  resource frame-request-callback { constructor(rep: u64); call: func(time: f64); }
}
```

## Pipeline

1. Parse all WebIDL fragments (plus a hand-written prelude for ECMAScript builtins, see [Prelude](#prelude)).
2. Resolve: merge partials and mixins, resolve typedefs, flatten unions, then filter by `[Exposed]` for the target global.
3. Lower to a WIT model using the rules below.
4. Validate the model: JS-API name round-trip, strong uniqueness, and #724/#742 distinguishability.
5. Print WIT.

## Output layout

There is one `wasm:js` package per target global (Window, DedicatedWorkerGlobalScope, ...). The import name `wasm:js/global` is fixed, but what it contains depends on the global, so the targets can't share a package.

| WIT interface | Import name | Contents |
|---|---|---|
| `global` | `wasm:js/global` | All types: resources with their members, records, enums, unions |
| `scope` | `scope` + `@external-id("wasm:js/global")` | Members of the `[Global]` interface and its mixins |
| `<ns>` | `<ns>` + `@external-id("wasm:js/global/<NS>")` | One per WebIDL namespace |
| `callback` | `wasm:js/callback` | Revised #743 builtin |
| `callbacks` | `callbacks` (export) | The guest's callback classes |

Why split `global` and `scope`: strong uniqueness is case-insensitive, so `[get]document` collides with resource `document`. Window has many of these pairs (`navigator`, `location`, `history`, `screen`, ...). Both instances still read from `globalThis`, because `JSName` returns the `external-id` and that resolves as a builtin.

A `use` also exports the type from the instance, so `scope` renames the types that would collide: `use global.{document as document-type}`. The JS-API resolves a transparent type import without a lookup, so the alias name is never read.

Namespaces go through `wasm:js/global/<NS>` the same way. WIT can't name an interface `global/console`, so we use `external-id` instead of 🪺 nested projections.

This layout assumes wit-component prunes unused instance exports, so a component only links against what it uses. That matters because a resource import whose constructor is missing is a LinkError. This happens for `[SecureContext]` interfaces in insecure contexts, and for interfaces a browser hasn't shipped.

## Feature gates

Each extension the output relies on can be turned off with `--features`. With `--features none` the output is valid WIT today, which keeps it checkable with wit-parser and wasmparser. `get`/`set` and `@external-id` count as base. When a proposal lands, its gate is turned on alone to see what it adds.

Each gate has a fallback:
- `subtyping`: ancestors' members (except constructors) are copied into each resource. JS still finds them through the prototype chain, and statics through the constructor's. A redeclared property shadows the whole inherited property, accessor pairs included. There are no implicit upcasts, so an `element` can't be passed where a `borrow<node>` is expected. With `casts`, resources get an explicit `upcast` (see [casts](#casts-cast-cast-from-and-upcast)).
- `unions`: unions that collapse to a single case are still emitted as that type. Others drop the member.
- `overloads`: each overload gets a distinct label with the suffix appended (`draw-image-dx-dy`) and the same `@external-id("drawImage")`, which works with today's JS-API. Constructors can't be renamed, so only the first constructor is kept.
- Extensions without a faithful fallback drop the members that need them, with a diagnostic. `callbacks` is one: its output is valid WIT today, but it needs the #743 builtin at runtime. `promises` is another, and it needs `callbacks` and `unions`.

## Names

The JS-API maps labels to JS names with `CamelCase` (members) and `PascalCase` (types). The generator needs the inverse.

`ToLabel(ident, case)`:
1. Split `ident` into fragments. A new fragment starts at:
   - an uppercase letter that follows a lowercase letter or digit
   - the last uppercase letter of an uppercase run, when a lowercase letter follows it

   Digits stay attached to the fragment before them.
2. A fragment that is all uppercase letters or digits stays as an acronym. Any other fragment is lowercased into a word.
3. Join the fragments with `-`.
4. Check that `CamelCase(label) == ident` (or `PascalCase` for types). If the check fails, fall back to the sanitized label (split on the step 1 boundaries and `_`, lowercase every fragment) and attach `@external-id("<ident>")`. `JSName` returns the external-id, so lookups still use the exact JS name.

| JS | label |
|---|---|
| `getElementById` | `get-element-by-id` |
| `innerHTML` | `inner-HTML` |
| `XMLHttpRequest` | `XML-http-request` |
| `WebGL2RenderingContext` | `web-GL2-rendering-context` |
| `texImage2D` | `tex-image2-D` |
| `Float32Array` | `float32-array` |
| `URL` (type) | `URL` |
| `URL` (member, `Document.URL`) | `url` + `@external-id("URL")` |
| `COLOR_BUFFER_BIT` | `color-buffer-bit` + `@external-id("COLOR_BUFFER_BIT")` |

Which names JS observes decides how strict we are:
- Resources and their members (functions, getters, setters) are looked up by `JSName`, so they use `ToLabel` with the external-id fallback.
- Record fields are read with `CamelCase` and enum cases verbatim, and neither can carry an external-id. A field that fails the round-trip is dropped with a diagnostic; enums fall back to `string` (see [enums](#enums)).
- Record, enum, union and typedef names, and param names, are never seen by JS. They're sanitized freely with no round-trip check.

Other naming rules:
- WIT keywords get a `%` prefix.
- Names that collide after strong-uniqueness canonicalization get a diagnostic, and the later one is dropped.

## Types

| WebIDL | WIT | Notes |
|---|---|---|
| `undefined` (return) | no result | |
| `boolean` | `bool` | |
| `byte` `octet` `short` `unsigned short` `long` `unsigned long` | `s8` `u8` `s16` `u16` `s32` `u32` | |
| `long long`, `unsigned long long` | `f64` | JS-API `s64` is a BigInt. WebIDL's `ToNumber` throws on a BigInt, and `ToBigInt64` rejects the Number a web API returns. `f64` is exact for every value WebIDL can carry. |
| `float`, `unrestricted float` | `f32` | |
| `double`, `unrestricted double` | `f64` | |
| `bigint` | `s64` | wraps |
| `DOMString` `USVString` `ByteString` | `string` | lone surrogates in a `DOMString` become U+FFFD |
| `T?` | `option<T>` | |
| `sequence<T>` `FrozenArray<T>` `ObservableArray<T>` | `list<T>` | |
| `record<K, V>` | `map<K, V>` | broken as a param, see gaps |
| interface `I` | `own<i>` / `borrow<i>` | see ownership |
| dictionary | `record` | |
| enum | `enum` or `string` | |
| typedef | `type` alias | kept for docs |
| union | `union` (#724) | |
| callback, callback interface | `callback` from `wasm:js/callback` | |
| `BufferSource` `ArrayBufferView` `AllowSharedBufferSource` | `list<u8>` | params only, see buffers |
| `Int8Array` ... `Float64Array`, `BigInt64Array` | `list<s8>` ... `list<f64>`, `list<s64>` | matches the JS-API's scalar typed array class |
| `Uint8ClampedArray`, `Float16Array` | `list<u8>`, `list<f32>` | results only, see buffers |
| `ArrayBuffer`, `DataView` | `array-buffer`, `data-view` | resources from the prelude |
| `SharedArrayBuffer` | unsupported | |
| `object` | `object` resource | resource from global `Object`, see ownership |
| `any` | see `any` | |
| `Promise<T>` | see promises | |
| `symbol` | unsupported | |

### Nullable and optional

- `T?` becomes `option<T>`. `none` converts to `undefined`, and a WebIDL nullable accepts `undefined` as null. Going the other way, `null` and `undefined` both become `none`.
- An `optional T` argument becomes `option<T>`. `none` passes `undefined`, so WebIDL applies the default. The JS-API always passes every param, but WebIDL treats a trailing `undefined` optional argument as missing.
- `optional T?` and nullable non-required dictionary members collapse to one `option<T>`, because a nested option gets the `{kind, value}` representation in JS. This loses the ability to pass an explicit `null` when the default isn't null. We emit a diagnostic only in that case.

### Ownership

- Param positions, including records, lists and unions reachable only from params: `borrow`.
- Results, getters, and any type reachable from a result: `own`.
- Callback `call` params (export side): `own`, so a guest can keep an event.
- Setter params: `own`. The component model requires a setter's param type to equal its getter's result type, so setting `animation.effect` consumes the guest's handle.

A dictionary like `{ signal }` has to borrow. Otherwise passing it consumes the guest's only handle, and the guest can't abort later. If WIT tooling rejects `borrow` inside typedefs, that's a tooling bug to fix upstream.

A type reachable from both a param and a result (for example `WebGLContextAttributes`) uses `own` for now. Passing it consumes the guest's handles. Emitting a separate borrowed copy for params is a later refinement.

### Dictionaries

- Inheritance is flattened, with parent members first and WebIDL member order within each level.
- The field label is `ToLabel(member, camel)`. The JS-API reads and writes fields with `CamelCase`, so this round-trips.
- A `required` member becomes `T`. Other members become `option<T>`. Defaults are dropped because the JS side applies them when the value is `undefined`.
- WIT records can't be recursive, so a member whose type reaches back to its own dictionary (`HIDCollectionInfo.children`) is dropped.
- The component model has no empty records. A trailing optional argument whose dictionary has no representable fields is omitted, so WebIDL applies its default. Any other use of such a dictionary is unsupported.

### Enums

The JS-API passes the case label verbatim, so labels must equal the WebIDL strings exactly.
- These work: `"nonzero"`, `"same-origin"`, `"rgba8unorm-srgb"`, `"astc-4x4-unorm"`.
- These don't: `""` (ReferrerPolicy), `"2d"` (GPUTextureDimension), `"text/html"`.

If any value of an enum is invalid, the whole enum becomes `type e = string`, with its values listed in a doc comment.

An enum reachable from a result also becomes `string`. Specs add enum values over time, and a value the WIT doesn't list would make `ToComponentValue` throw, which traps a getter. Real `enum`s are only emitted for param-only enums.

### Unions (#724)

- Flatten the members, map each one, and dedupe identical WIT types. For example, `BufferSource` collapses to `list<u8>`. If only one type is left, emit no union.
- Nullable members and `undefined` are hoisted out: `option<union>`.
- Name: the typedef name if there is one, else `a-or-b-or-c`. Resource cases are `borrow` in params and `own` in results, so the `own` form of such a union gets an `-own` suffix (`request-info` and `request-info-own`).
- Case labels come from the case's WIT type: the resource, record or enum label, the primitive's WIT name (`s32`, `f64`, `string`), and `x-list` for lists. Distinct cases have distinct WIT types, so labels never collide. Two different unions that end up with the same name are an error.
- Distinguishability follows the #724 kinds. WebIDL's rules are finer (for example, `boolean` and numbers are distinguishable in WebIDL).
- Cases stay in WebIDL order. For imported resources, the first matching case wins (per the #724 discussion).
- Params: a case that can't be lowered, or that conflicts with an earlier case, is dropped with a diagnostic. The guest just can't pass it.
- Results: the host may return any case, and a value that fails to convert traps. So an unlowerable case drops the whole member. A conflicting case is only allowed when its values always convert to the earlier case: any string (result enums are `string`), or numbers into `bool` or a non-BigInt number. That is emitted with a lossy warning. `HTMLElement.hidden: (boolean or unrestricted double or DOMString)?` keeps `bool` and `string`.

### Buffers

- In-params map to `list<u8>` or typed lists and are copied in. The JS-API creates a fresh typed array, which WebIDL accepts.
- Returned typed arrays map to lists and are copied out.
- A returned `ArrayBuffer` or `DataView` isn't iterable, so `ToComponentValueList` would throw. Any exact `ArrayBuffer` or `DataView` therefore maps to the `array-buffer` or `data-view` resource, in params too, since WebIDL rejects the typed array the JS-API would pass.
- `Uint8ClampedArray` and `Float16Array` have no matching scalar typed array class. Results convert through the iterable path, into `list<u8>` and `list<f32>`. Params are dropped, because WebIDL rejects the `Uint8Array`/`Float32Array` the JS-API passes.
- A returned `BufferSource`, `ArrayBufferView` or `AllowSharedBufferSource` is dropped: the value can be an `ArrayBuffer`, a `DataView` or any typed array, and no list or single resource converts all of them. This mostly affects dictionaries that are both passed and returned (`VideoDecoderConfig.description`).
- Out-params like `readPixels`, `encodeInto` and `getRandomValues` lose their writes when copied. A per-member override maps them to the resource form instead.
- Guests move bytes in and out of an `array-buffer` with the prelude's `uint8-array` resource:

  ```wit
  resource uint8-array {
    constructor(buffer: borrow<array-buffer>, byte-offset: option<f64>, length: option<f64>) -> result<uint8-array, error>;
    buffer: get() -> array-buffer;
    set: func(source: list<u8>, offset: option<f64>) -> result<_, error>;
    slice: func(start: option<f64>, end: option<f64>) -> result<list<u8>, error>;
  }
  ```

  `Uint8Array` in signatures is still `list<u8>`. Only this resource's own constructor returns the resource, and its `slice` copies out a list.

### Prelude

Some JS types aren't in WebIDL. A hand-written `.webidl` prelude declares them so they go through the same pipeline: `Object`, `Error`, `ArrayBuffer`, `DataView` and `Uint8Array`. `Promise` is a WebIDL keyword, so its resource is built in instead (see [promises](#promises)). It also declares names specs use but define in prose, like `typedef DOMString CSSOMString`. `[LegacyWindowAlias]` names (`SVGPoint` for `DOMPoint`) become typedefs automatically.

They become resources with `instanceof` brand checks, except `Object` (see [`any`](#any)). `typedef ... JsValue` defines what `any` lowers to. `Error` gets `name`/`message`. `ArrayBuffer` gets a constructor, `byteLength` and `slice`. `DataView` gets a constructor, `buffer`, `byteOffset` and `byteLength`. `Uint8Array` gets `constructor(buffer)`, `buffer`, `set(list<u8>)` and `slice() -> list<u8>` (see [buffers](#buffers)).

## Interfaces to resources

- Inheritance uses resource subtyping: `resource element: node`. Only the interface's own members are declared, because inherited members are reached through a transparent upcast.
- Mixins are copied into each interface that includes them, since JS defines mixin members on each prototype.
- Constructor: `constructor(...) -> result<r, error>`. The `[constructor]r` import reads `R`.
- Regular operation: a method, `[method]r.op`. It reads `R.prototype.op` and is called with `this`.
- Static operation: `static func`.
- Attribute: `get`, plus `set` unless readonly. Static attributes use `static get`/`static set`. `find an accessor` walks the prototype chain, so inherited accessors resolve.
- `stringifier`: `to-string: func() -> string`.
- `iterable`/`maplike`/`setlike`:
  - `keys`, `values` and `entries` return lists. JS iterators are iterable, so `ToComponentValueList` consumes them.
  - `get`/`has`/`size` are added, plus `set`/`add`/`delete`/`clear` when the declaration isn't readonly.
  - `forEach` and async iterables are skipped.
- A named special operation like `getter Node? item(unsigned long)` becomes a normal method. Anonymous getters, setters and deleters are skipped.
- Constants have no WIT equivalent, so they're emitted as doc comments (gap).
- Skipped, with diagnostics:
  - interfaces with no interface object (`[LegacyNoInterfaceObject]`, or not exposed), since a resource import needs a callable constructor
  - `[LegacyFactoryFunction]` (`Image`, `Audio`, `Option`)
- `[LegacyNamespace=N]` interfaces go in the interface for namespace `N`.
- `[LegacyUnforgeable]` members live on the instance, not the prototype, so a `[method]` lookup can't find them. This affects all of `Location`, `Document.location` and `Event.isTrusted`. We emit them with a warning (gap).

### Global interface

- Members of the `[Global]` interface and its mixins go into `scope` as plain `func`/`get`/`set`. The JS-API calls them with `this` set to `undefined`, and WebIDL substitutes the global object. Unforgeable members like `document` are own properties of `globalThis`, so `find an accessor` still finds them.
- `Window` is also emitted as resource `window`, with its methods, for other windows (iframes, `MessageEvent.source`). `WindowProxy` maps to `window`.

### Namespaces

Each namespace becomes its own interface, imported through `wasm:js/global/<NS>`. Operations become plain functions and attributes become `get`.

## Exceptions

The JS-API traps and locks down the component when an import throws and its return type isn't a `result`. Any WebIDL operation can throw (bad arguments, `DOMException`), so:

- Operations, constructors and setters return `result<T, error>` by default.
- Getters return plain `T` by default.
- A curated [overrides](#overrides) file flips either default:
  - `nothrow` members drop the `result`.
  - `throws` getters gain one (for example `localStorage`).
- A wrong `nothrow` entry traps and locks down the component, so the bar is strict. Every value the WIT type allows must convert without throwing, and the spec steps must have no throw points.
  - `Element.getAttribute(string)` qualifies.
  - `Element.setAttribute` doesn't: it throws `InvalidCharacterError`.
- `error` is the prelude resource for global `Error`. Its `instanceof` brand check catches `TypeError`, `RangeError` and `DOMException`, since `DOMException.prototype` inherits from `Error.prototype`. A non-Error throw, like a string thrown by a polyfill, still traps.
- `Error.prototype.name` and an error's own `message` are data properties, so `find an accessor` can't bind `error.name`/`error.message` and calling them traps. We emit them anyway and rely on the JS-API adding a data-property fallback (gap).
- `DOM-exception` is declared as a subtype of `error`, so guests can inspect it with `DOM-exception.cast-from`.

## Overloads (#742)

- A WebIDL overload set becomes an `[overload]` set with one component function per overload. This covers constructors and static operations too. All of them resolve to the same JS function, which does WebIDL overload resolution itself. Each overload carries `@external-id("<op>")`, so `JSName` resolves it without the JS-API stripping the suffix.
- The WIT syntax is a placeholder, `@overload(suffix) fill: func(...)`, which desugars to `[overload][method]r.fill.suffix` (exact grammar TBD in #742).
- Suffix: the overload's param names after removing the prefix that all overloads in the set share. An empty suffix becomes `none`.
  - `fill` gives `fill-rule` and `path-fill-rule`.
  - `drawImage` gives `dx-dy`, `dx-dy-dw-dh` and `sx-sy-sw-sh-dx-dy-dw-dh`.
  - If the names don't tell the overloads apart (`f(long a)` and `f(DOMString a)`), the suffix is the param types instead: `s32` and `string`.
- Validation per #742: each pair of overloads needs a different arity or a distinguishable param, using the #724 kinds. On a conflict, the later overload is dropped with a diagnostic.
- An overload that can't be lowered is dropped on its own. If only one overload is left, it's emitted as a plain function with no suffix.
- Optional params inside overloads stay `option<T>`. WebIDL overload resolution with trailing `undefined` arguments picks the entries with optional params. This holds for the overload sets I checked, but the validation pass should confirm it per set.

## Variadics

- The JS-API passes args positionally, so a `list<T>` would arrive as a single Array argument, which is wrong.
- Instead, `T... args` is unrolled into an overload set with 0 to N extra args (N defaults to 4 and is configurable with `--max-variadic`), using suffixes `n0` to `nN`. The unrolled params are named `args1` to `argsN`. It combines with existing overloads: `f(long a)` plus `f(DOMString b, long... rest)` gives suffixes `a`, `b-n0`, ..., `b-n4`.
- A spread rule in the JS-API would be better (gap).

## Callbacks (revised #743)

A guest exports one class per WebIDL callback function or callback interface, named after it. The guest is expected to use a type-erased closure type internally.

The guest constructs an imported callback resource by calling a static method with the same component name as the exported function.

On the import side:
```wit
interface callback {
  resource callback {
    event-listener: static func(rep: u64) -> callback;
  }
}
```

On the export side (`export callbacks: callbacks;`):
```wit
interface callbacks {
  resource event-listener {
    constructor(rep: u64);
    call: func(event: event);
  }
}
```

- `callback` calls the class constructor with `rep` and wraps the resulting guest resource object in a JS function. Calling that function invokes `call`, converting its arguments and result per `call`'s signature.
- Lifetime: the JS function owns the guest object, so the guest destructor runs through the guest resource FinalizationRegistry when the function is collected. Dropping the guest's `own<callback>` only drops the host handle. Cycles through guest state aren't collectible.
- Passing a `u64` rep instead of `own<r>` avoids the rule that an import can't mention an exported resource type. `u64` fits a pointer on memory64.
- Every WebIDL callback type in a signature becomes `borrow<callback>` or `own<callback>`, so callbacks are untyped on the import side.
- Single-operation callback interfaces (`EventListener`, `NodeFilter`) map the same way, since JS accepts a plain function for them.
- Unsupported, so members that use them are dropped: callback interfaces with more than one operation, `callback constructor`, and variadic callback arguments (`Function`). A class whose signature can't be lowered (for example `EventHandlerNonNull`, which returns `any`) also drops its users.
- `call` params and its result are lowered like results: the host converts JS arguments, so the guest gets `own` handles, and enums are `string`. Exported functions can't return `borrow` either.
- Identity holds for `removeEventListener`: the host resource value keeps the same JS function.
- The generator emits one exported class per WebIDL callback type that a kept member reaches, including through dictionary fields and other classes' signatures. Classes aren't merged by lowered signature, so class names stay stable across profiles. See [closure types](#closure-types).
- The generator records the expected class in a doc comment on each function or record with a `callback` (`` /// `callback` expects class `event-listener`. ``, `` /// Returns class `node-filter`. ``), so bindings can expose typed APIs like `add_event_listener(type, impl FnMut(Event))`. A JSON sidecar should replace this. Passing a class with the wrong signature isn't a trap: the JS function throws a `TypeError` at call time, when argument conversion fails.
- Events can be dispatched synchronously (`click()`, `dispatchEvent`), so `call` can reenter the guest during an import call. The JS-API allows this, but bindings must not hold borrows across import calls (e.g. a `RefCell` in Rust).
- To specify:
  - The `callback` brand check (`IsCallable`), so getters like `onclick` can return functions.
  - Behavior during the start function, before guest resource classes exist. Probably an error.

### Closure types

One class per callback type is enough in every mainstream guest language, because their closures are already type-erased, or can be with one box:

| Language | Erased closure | `rep` |
|---|---|---|
| Rust | `Box<dyn FnMut(Event)>` | thin pointer to the box (a fat pointer doesn't fit in `u64` on memory64), or a slab index |
| C++ | `std::function<void(Event)>` | pointer to it |
| C | function pointer + `void*` | pointer to a `{fn, data}` pair |
| Go, C#, Swift, Kotlin | native closures/delegates | handle into a GC-rooted table |
| Python, JS (in wasm) | any callable | handle into a table |

Cost per call:
- The JS-to-guest boundary dominates: argument lifting, plus a handle table insert and later drop for each `own` resource argument.
- Type erasure adds one indirect call (a vtable or `std::function` dispatch), which is negligible next to that.
- Monomorphizing would remove the indirect call, but it needs a WIT export per closure type. That means generating WIT from guest source, which normal bindgen flows don't do. Not worth it.

Cost per creation:
- One allocation for the closure state (zero for captureless closures).
- One allocation for the `rep` box or slab entry. Bindings could merge this with the exported resource's own rep allocation.
- The `callback` import call, which reenters the guest to run the exported constructor.
- A JS function plus a FinalizationRegistry registration.

Two downsides:
- Destruction is GC-driven, so closure state lives until the JS function is collected, even after `removeEventListener`.
- Creation makes a nested round trip into the guest. To avoid it, the guest could run `resource.new` itself and pass the handle index, with the builtin taking the handle out of the caller's table. That's faster, but it reaches into the guest's handle table. Probably not worth it unless creation shows up in profiles.

## Casts: `cast`, `cast-from` and `upcast`

Upcasts are free with subtyping. Downcasts need a runtime check, and the JS-API already has one: the brand check. Putting casts on the resources themselves (instead of a separate namespace) gives more ergonomic bindings, so the JS-API special-cases these member names. They're emitted with the `casts` feature, and without it there are no downcasts.

```wit
resource event-target {
  cast: func() -> event-target-cast;
}
resource node: event-target {
  cast-from: static func(value: borrow<event-target>) -> option<node>;
}
union event-target-cast { HTML-element(HTML-element), element(element), text(text), node(node), event-target(event-target) }
```

- `[static]r.cast-from` is a point-to-point downcast. The generator emits it on every resource that has a parent, and the param is the hierarchy root. Behavior: take `v` = `rep.[[JSValue]]`. If `brand check(v, R.[[ConstructorObject]])` passes, return `some` of a new host resource value of type `R` holding `v`. Otherwise return `none`. It never throws.
- `[method]r.cast` returns the most specific subtype, which is what dynamic languages need to pick a wrapper class. It's emitted on hierarchy roots that have subtypes, since subtypes reach it through upcasts.
  - The result is the union `<root>-cast` of the root and all its transitive subtypes, with the most-derived types first (ties in name order). WebIDL has single inheritance, so the types that match form a chain, and the first match is the most specific.
  - The root itself is the last case, so a plain `new EventTarget()` still matches.
  - It needs `unions`. Without them, `cast` is dropped with a diagnostic.
- `read a scope of imports` implements these names with brand checks if looking them up on the constructor (or prototype) yields nothing. A WebIDL member with the same name as an emitted cast member is dropped with a `name-conflict` diagnostic. `MLGraphBuilder.cast` is fine, since `ML-graph-builder` has no subtypes and gets no `cast`.
- These names and placements avoid strong-uniqueness conflicts, so the JS-API can match them exactly.
- `cast`'s union has subtype-related resource cases, which #724 as proposed treats as indistinguishable. We'll relax union validation to allow them, with case order deciding.
- The union is big: `event-target-cast` has 343 cases on Window. It's computed over the types the [profile](#profiles) includes. We'll try this first and see how it goes.
- There's no `object` top type. Interfaces with no parent stay roots. `object` gets a `cast-from` overload per root instead, see [`any`](#any).

Without subtyping, there are no implicit upcasts, so every resource with a parent also gets:

```wit
resource element {
  upcast: func() -> node;
}
```

- `[method]r.upcast` returns a new host resource value of the parent type holding the same `rep.[[JSValue]]`. It always succeeds, since the value already passed `R`'s brand check, so it returns the parent directly instead of an `option`. Deeper upcasts chain, which bindings can hide (`From<Element> for EventTarget`).
- It targets the parent instead of the root, so passing an `element` to `append-child(borrow<node>)` takes one call.
- `cast` and `cast-from` need no changes. The root's `cast` is copied into every descendant like other inherited members, and `cast-from`'s root param is reachable through upcasts.

## `any`

The JS-API has no `any` type. The prelude declares `typedef (object or DOMString or unrestricted double)? JsValue`, and `any` lowers like it, so it follows the [union](#unions-724) rules:

```wit
union js-value { object(borrow<object>), %string(string), %f64(f64) }
union js-value-own { object(object), %string(string), %f64(f64) }
log: func(data1: option<js-value>);                // param
data: get() -> option<js-value-own>;               // result
```

- `null` and `undefined` become `none`. `optional any` collapses to the same `option`.
- Booleans and bigints are left out, because #724 treats them as indistinguishable from numbers. This is fine for `console.log`-style params. As a result type it's worse: a returned boolean traps, so every result that contains `any` (including fields of returned dictionaries) gets an `any-result` warning. A callback `call` result is produced by the guest, so it never traps.
- WebIDL `object` lowers to the prelude resource `object`. It's not a supertype of other resources. Its brand check is a real object check (`v` is an Object), not `instanceof Object`, so objects from other realms (iframes) convert too. The JS-API needs to special-case this (gap).
- In overload sets, `any` has every kind, so `f(DOMString)` and `f(any)` conflict.

Without a top type, a guest can't pass an `element` where `any` is expected. With `casts` and `overloads`, `object` gets a `cast-from` overload per hierarchy root (`@overload(event-target) cast-from: static func(value: borrow<event-target>) -> option<object>`). Roots are unrelated, so the overloads are distinguishable, and the object brand check always passes.

## Promises

The JS-API rejects `async` functions, and the `future<T>` conversion is TODO. Until it lands, the `promises` feature emulates promises with a `promise` resource and callbacks. It needs `callbacks` and `unions`, and without it, members that use promises are dropped.

```wit
resource promise {
  then: func(on-fulfilled: option<borrow<callback>>,
             on-rejected: option<borrow<callback>>) -> result<promise, error>;
}
/// Returns a promise for class `fulfilled-response`.
fetch: func(input: request-info, init: option<request-init>) -> result<promise, error>;

// in `callbacks`
resource fulfilled-response { constructor(rep: u64); call: func(value: response); }
resource rejected { constructor(rep: u64); call: func(reason: option<js-value-own>); }
```

- **Resource:** `promise` is the resource for global `Promise`, and `[method]promise.then` is `Promise.prototype.then`. It's emitted only when some kept member uses a promise.
- **Results:** `Promise<T>` becomes `own<promise>`. `T` is erased from the WIT type, and the generator records the class in a doc comment, the same way as for [callbacks](#callbacks-revised-743).
- **Typing comes from the callback class.** For every `T` a kept member returns, the generator emits an `on-fulfilled` class `fulfilled-<T>` with `call: func(value: T)`. `T` is lowered like a result, and the name uses the union case label (`fulfilled-string`, `fulfilled-response-list`, `fulfilled-any`). `Promise<undefined>` gets `fulfilled` with `call: func()`. The JS-API converts the resolved value with that signature, so the brand check still runs, just at resolution time. A single `rejected` class takes the reason as `any`, since a reason can be anything.
- **Conversion failures:** if the resolved value doesn't convert (a boolean in `any`), the JS function throws instead of calling the guest, so the guest's callback never runs. Results that resolve to `any` get the `any-result` warning.
- **Chaining:** the classes' `call` returns nothing, so the promise `then` returns resolves with `undefined` after the callback runs. That's enough to sequence work, but not to build a promise for a guest value.
- **Params:** WebIDL converts a `Promise<T>` argument with `PromiseResolve`, so any value works. A param lowers like the union `(Promise or T)`, so `respondWith` takes `union promise-or-response { promise(borrow<promise>), response(borrow<response>) }`. `T` follows the param union rules, and `Promise<undefined>` becomes `option<borrow<promise>>`.
- **Bindings:** Rust can wrap this as `impl Future<Output = Result<Response, Error>>`. Each callback wakes a oneshot and polls a local executor, the same pattern as wasm-bindgen-futures. Each `await` costs:
  - one `callback` creation
  - one `then` import call
  - one JS-to-guest call when the promise settles

  That's fine for I/O.
- **Gap:** `new Promise(executor)` and `Promise.withResolvers` give the guest a `resolve` function it can't call, because the JS-API has no way to invoke a `callback` with typed arguments. Most web APIs only consume promises (`respondWith`, `waitUntil`), so we skip these and wait for `future<T>`.
- Once `future<T>` is specified, it replaces all of this, and `promises` goes away.

## Profiles

Static languages can drop unused APIs at link time, using only the WIT. Dynamic languages can't, so they'd ship bindings for the whole platform. The generator therefore emits coherent subsets, driven by hand-curated profiles:

```toml
[profile.dom-core]
entries = [
  "Document.getElementById",
  "Document.createElement",
  "Node",                       # every member of Node
  "Element",
  "EventTarget.addEventListener",
]

[profile.canvas-2d]
include = ["dom-core"]
entries = ["HTMLCanvasElement", "CanvasRenderingContext2D", "Window.requestAnimationFrame"]
exclude = ["CanvasRenderingContext2D.drawFocusIfNeeded"]
```

- **Entries:** an entry is an interface (meaning all its members), a single member, a namespace, or a dictionary/enum/typedef.
- **Closure:** start from the entries' members and follow every type they reference.
  - **Interfaces reached by reference:** these are included as types only, with no members. Without this rule, `Element` alone pulls in `ShadowRoot`, `Attr`, `DOMTokenList`, `NamedNodeMap` and everything they reference.
  - **Parents:** always included, as types only unless listed, so the subtyping chain stays intact.
  - **Subtypes:** never pulled in automatically. `cast` unions only cover subtypes the profile includes.
  - **Structural types** (dictionaries, enums, unions, typedefs) are included fully, because their fields are part of the value.
  - **Callback types** add their class to the `callbacks` export.
- **Composition:** `include` merges other profiles, and `exclude` drops members after the closure. An exclude that leaves a dangling reference is an error, not a silent drop.
- **Output:** one `wasm:js` package per profile and target global. The tool reports the closure, meaning which entry pulled in which type, so profiles are easy to tune.

### Overrides

Facts about an API that the WebIDL doesn't encode live in one shared, curated file, separate from profiles:
- `nothrow` operations and setters, and `throws` getters ([exceptions](#exceptions))
- out-params that need the buffer resource form ([buffers](#buffers))
- overload suffix overrides

## Extended attributes

- Ignored, because they only affect behavior on the JS side: `Clamp`, `EnforceRange`, `LegacyNullToEmptyString`, `AllowShared`, `SameObject`, `NewObject`, `CEReactions`, `PutForwards`, `Replaceable`, `LegacyLenientThis`, `Default`.
- `Exposed` and `SecureContext` are used for filtering and diagnostics.
- `LegacyUnforgeable` is a gap (see above).

Docs: each item gets a `///` comment with the WebIDL name and spec link, from webref metadata.

## JS-API gaps found

1. `[LegacyUnforgeable]` members can't be found by prototype lookup. Probably not important for now, we could workaround by having WebIDL define a shadowed duplicate on the prototype.
2. `s64`/`u64` as BigInt don't interoperate with WebIDL `long long`. We work around it with `f64`. Probably fine, all those callers only expect the SAFE_INT range anyways.
3. `map<K, V>` becomes a `Map`, but WebIDL `record` reads own properties, so a lone `record<>` param gets an empty object.
4. No spread for variadics.
5. `[get]` imports can't bind data properties. This blocks constants (`COLOR_BUFFER_BIT`), `Error.prototype.name` and an error's `message`. This is follow-up 6 in the reference.
6. Enum strings that aren't labels (`"2d"`, `""`) and record fields that `CamelCase` can't produce have no `external-id` escape hatch.
7. Resource imports with a missing constructor are LinkErrors (feature testing). Pruning doesn't help with `cast`: its union mentions every subtype, so using `cast` imports all of them. A missing constructor should instead give a resource whose brand check never matches.
8. Special-cased `cast`/`cast-from`/`upcast` member imports.
9. #724: union validation must allow subtype-related resource cases, with order deciding.
10. No way to call a JS function (`callback`) from the guest with typed arguments. This blocks `new Promise`/`withResolvers`.
11. The `object` resource needs a real object brand check instead of `instanceof Object`, which fails for cross-realm objects.

## Open questions

1. Callback creation: keep the reentrant constructor call, or have the builtin take a guest-created handle index?
2. Profiles: is the TOML shape right, and where do curated profiles and overrides live (this repo, or alongside webref data)?

Decided: union validation is relaxed for `cast`; `any` union default; `long long` becomes `f64`; `result` by default plus curated overrides; no `object` top type; placeholder syntax as written; variadics unroll to 4; types reachable from params and results use `own`; enums reachable from results become `string`; callback classes are 1:1 with WebIDL callback types; callback reps are `u64`; promise emulation is the `promises` feature. Profiles live in this repo.
