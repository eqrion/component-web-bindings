// features: unions,overloads,casts
[Exposed=Window]
interface EventTarget {
  undefined dispatch();
};

[Exposed=Window]
interface Node : EventTarget {
  Node appendChild(Node node);
};

[Exposed=Window]
interface Element : Node {};

[Exposed=Window]
interface HTMLElement : Element {};

[Exposed=Window]
interface Text : Node {};

[Exposed=Window]
interface Builder {
  undefined cast(DOMString type);
};

[Exposed=Window]
interface Lonely {
  undefined log(any value);
};
