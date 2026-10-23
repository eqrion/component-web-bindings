// Definitions that specs rely on but no IDL defines.

// ECMAScript builtins.

[Exposed=*]
interface Object {};

// What `any` lowers to. Booleans and bigints are left out, because #724
// can't distinguish them from numbers.
typedef (object or DOMString or unrestricted double)? JsValue;

[Exposed=*]
interface Error {
  readonly attribute DOMString name;
  readonly attribute DOMString message;
};

// Exact `ArrayBuffer`s and `DataView`s aren't iterable, so they can't be
// returned as lists.
[Exposed=*]
interface ArrayBuffer {
  constructor(unsigned long long length);
  readonly attribute unsigned long long byteLength;
  ArrayBuffer slice(optional long long begin, optional long long end);
};

[Exposed=*]
interface DataView {
  constructor(ArrayBuffer buffer, optional unsigned long long byteOffset,
              optional unsigned long long byteLength);
  readonly attribute ArrayBuffer buffer;
  readonly attribute unsigned long long byteOffset;
  readonly attribute unsigned long long byteLength;
};

// How guests copy bytes in and out of an `ArrayBuffer`. Signatures still
// see `Uint8Array` as `list<u8>`, so `slice` copies out.
[Exposed=*]
interface Uint8Array {
  constructor(ArrayBuffer buffer, optional unsigned long long byteOffset,
              optional unsigned long long length);
  readonly attribute ArrayBuffer buffer;
  undefined set(sequence<octet> source, optional unsigned long long offset);
  Uint8Array slice(optional long long start, optional long long end);
};

// CSSOM defines this in prose as either DOMString or USVString.
typedef DOMString CSSOMString;
