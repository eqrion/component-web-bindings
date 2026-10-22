[Exposed=*]
interface EventTarget {
  constructor();
};

[Exposed=Window]
interface Node : EventTarget {
  readonly attribute Node? parentNode;
  attribute Node? link;
  Node appendChild(Node node);
  getter Node? item(unsigned long index);
  getter DOMString (DOMString name);
  static Node create();
  static attribute long counter;
  stringifier;
  [LegacyUnforgeable] readonly attribute boolean isTrusted;
};

partial interface Node {
  readonly attribute DOMString fromPartial;
  [Exposed=Worker] readonly attribute DOMString workerOnly;
};

[Exposed=(Window,Worker)]
partial interface Node {
  readonly attribute DOMString exposedPartial;
};

interface mixin ParentNode {
  readonly attribute unsigned long childElementCount;
};
Node includes ParentNode;

[Exposed=Worker]
interface WorkerOnly {};

[Exposed=Window]
interface UsesWorkerOnly {
  WorkerOnly get();
};

[Exposed=Window, LegacyNoInterfaceObject]
interface NoObject {};

[Exposed=Window]
interface URL {
  stringifier attribute USVString href;
  iterable<DOMString>;
};
