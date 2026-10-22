[Exposed=Window]
interface Document {
  readonly attribute DOMString title;
};

[Global=Window, Exposed=Window]
interface Window {
  readonly attribute WindowProxy window;
  [LegacyUnforgeable] readonly attribute Document document;
  attribute DOMString name;
  undefined alert(DOMString message);
};

interface mixin WindowOrWorkerGlobalScope {
  DOMString btoa(DOMString data);
};
Window includes WindowOrWorkerGlobalScope;

[Exposed=(Window,Worker)]
namespace console {
  undefined clear();
};

[Exposed=Window]
namespace CSS {
  DOMString escape(DOMString ident);
  readonly attribute Document doc;
};

[Exposed=Worker]
namespace WorkerOnly {
  undefined f();
};
