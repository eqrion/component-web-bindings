callback EventListener = undefined (Event event);

[Exposed=Window]
interface Event {};

[Exposed=Window]
interface Unsupported {
  undefined any(any a);
  undefined object(object a);
  Promise<undefined> promise();
  undefined callback(EventListener l);
  undefined arrayBuffer(ArrayBuffer a);
};
