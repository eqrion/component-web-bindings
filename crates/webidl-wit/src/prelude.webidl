// Definitions that specs rely on but no IDL defines.

// ECMAScript builtins.

[Exposed=*]
interface Error {
  readonly attribute DOMString name;
  readonly attribute DOMString message;
};

// CSSOM defines this in prose as either DOMString or USVString.
typedef DOMString CSSOMString;
