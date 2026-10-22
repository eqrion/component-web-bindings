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
