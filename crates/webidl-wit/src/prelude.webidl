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

// CSSOM defines this in prose as either DOMString or USVString.
typedef DOMString CSSOMString;
