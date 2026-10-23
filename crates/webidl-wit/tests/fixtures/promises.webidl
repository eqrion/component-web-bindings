callback PromiseCallback = Promise<undefined> (Promise<Response> p);

dictionary ResponseInit {
  DOMString statusText;
};

[Exposed=Window]
interface Response {
  constructor(optional ResponseInit init = {});
  Promise<DOMString> text();
  Promise<undefined> close();
  Promise<sequence<Response>> all();
  Promise<any> json();
  Promise<ResponseInit?> init();
  Promise<ArrayBuffer> arrayBuffer();
  readonly attribute Promise<undefined> closed;
};

[Exposed=Window]
interface FetchEvent {
  undefined respondWith(Promise<Response> r);
  undefined waitUntil(Promise<any> f);
  undefined withCallback(PromiseCallback cb);
};

[Global=Window, Exposed=Window]
interface Window {
  Promise<Response> fetch(DOMString input);
};
