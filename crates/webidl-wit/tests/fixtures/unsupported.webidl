callback EventListener = undefined (Event event);

[Exposed=Window]
interface Event {};

[Exposed=Window]
interface Unsupported {
  undefined union((DOMString or long) a);
  undefined any(any a);
  undefined object(object a);
  Promise<undefined> promise();
  undefined callback(EventListener l);
  undefined variadic(DOMString... data);
  undefined overload(long a);
  undefined overload(DOMString a);
  undefined arrayBuffer(ArrayBuffer a);
};
