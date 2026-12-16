[Exposed=Window]
interface Request {};

[Exposed=Window]
interface Node {};

[Exposed=Window]
interface Event {};

typedef (Request or USVString) RequestInfo;
typedef (ArrayBuffer or ArrayBufferView) BufferSource;
enum Mode { "a", "b" };
enum Shade { "light", "dark" };

dictionary Options {
  boolean capture;
};

dictionary WithUnion {
  (DOMString or sequence<DOMString>) names;
};

[Exposed=Window]
interface Unions {
  undefined simple((DOMString or long) a);
  undefined named(RequestInfo input);
  RequestInfo returned();
  undefined options(optional (Options or boolean) options = {});
  undefined nullable((Node or DOMString)? a);
  undefined nested((DOMString or (long or Node)) a);
  undefined buffer((BufferSource or DOMString) a);
  undefined sequence((sequence<DOMString> or DOMString) a);
  undefined field(WithUnion w);
  undefined conflict((boolean or long) a);
  undefined enumConflict((Mode or DOMString) a);
  undefined enumNumeric((Mode or long) a);
  (Shade or double) resultEnumNumeric();
  undefined droppedCase((DOMString or symbol) a);
  (double or boolean) resultLossy();
  (bigint or double) resultConflict();
  (Event or undefined) withUndefined();
  (DOMString or symbol) resultUnsupported();
  attribute (Node or DOMString) settable;
};
