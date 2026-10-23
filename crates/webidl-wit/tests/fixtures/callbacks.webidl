callback EventListener = undefined (Event event);
callback FrameRequestCallback = undefined (DOMHighResTimeStamp time);
callback interface NodeFilter {
  const unsigned short FILTER_ACCEPT = 1;
  unsigned short acceptNode(Node node);
};
callback interface TwoOps {
  undefined a();
  undefined b();
};
callback EventHandlerNonNull = any (Event event);
typedef EventHandlerNonNull? EventHandler;
callback Function = any (any... arguments);
callback constructor CustomElementConstructor = HTMLElement ();
callback Nested = undefined (EventListener inner, Init init);
callback Unused = undefined ();
typedef double DOMHighResTimeStamp;

dictionary Init {
  FrameRequestCallback onframe;
  NodeFilter filter;
};

[Exposed=Window]
interface Event {};

[Exposed=Window]
interface Node {};

[Exposed=Window]
interface HTMLElement {};

[Exposed=Window]
interface Callbacks {
  undefined addEventListener(DOMString type, EventListener? callback);
  undefined nested(Nested callback);
  attribute NodeFilter? filter;
  attribute EventHandler onclick;
  undefined twoOps(TwoOps t);
  undefined function(Function f);
  undefined define(CustomElementConstructor c);
  undefined either((EventListener or DOMString) a);
};

[Global=Window, Exposed=Window]
interface Window {
  unsigned long requestAnimationFrame(FrameRequestCallback callback);
};
