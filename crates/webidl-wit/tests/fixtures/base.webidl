// features: none
[Exposed=Window]
interface EventTarget {
  constructor();
  boolean dispatchEvent(Event event);
  static EventTarget create();
};

[Exposed=Window]
interface Event {};

[Exposed=Window]
interface Node : EventTarget {
  readonly attribute Node? parentNode;
  Node cloneNode();
};

[Exposed=Window]
interface Element : Node {
  Element cloneNode();
  readonly attribute DOMString id;
};

typedef (ArrayBuffer or ArrayBufferView) BufferSource;

[Exposed=Window]
interface Unions {
  undefined union((DOMString or long) a);
  undefined collapses((BufferSource or Uint8Array) a);
};

[Exposed=Window]
interface Overloads {
  constructor();
  constructor(long a);
  undefined f(long a);
  undefined f(DOMString a, long b);
  undefined variadic(DOMString... data);
};
