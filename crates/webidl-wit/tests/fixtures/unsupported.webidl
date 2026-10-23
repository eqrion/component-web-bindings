[Exposed=Window]
interface Unsupported {
  Promise<undefined> promise();
  undefined arrayBuffer(ArrayBuffer a);
};
