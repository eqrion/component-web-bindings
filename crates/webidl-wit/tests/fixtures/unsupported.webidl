[Exposed=Window]
interface Unsupported {
  undefined any(any a);
  undefined object(object a);
  Promise<undefined> promise();
  undefined arrayBuffer(ArrayBuffer a);
};
