typedef (ArrayBuffer or ArrayBufferView) BufferSource;

[Exposed=Window]
interface Buffers {
  undefined send(ArrayBuffer data);
  Promise<ArrayBuffer> arrayBuffer();
  readonly attribute DataView view;
  readonly attribute Uint8ClampedArray clamped;
  readonly attribute Float16Array half;
  undefined putClamped(Uint8ClampedArray data);
  undefined sendSource(BufferSource data);
  readonly attribute BufferSource source;
  undefined shared(SharedArrayBuffer data);
  undefined either((ArrayBuffer or DOMString) data);
};
