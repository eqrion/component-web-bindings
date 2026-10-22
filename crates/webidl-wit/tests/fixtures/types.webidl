typedef unsigned long long DOMTimeStamp;
typedef (ArrayBuffer or ArrayBufferView) BufferSource;

[Exposed=Window]
interface Types {
  undefined primitives(boolean a, byte b, octet c, short d, unsigned short e, long f, unsigned long g,
                       long long h, unsigned long long i, float j, unrestricted double k, bigint l);
  undefined strings(DOMString a, USVString b, ByteString c);
  DOMString? nullable(DOMString? a, optional DOMString b, optional DOMString? c = "x");
  sequence<long> sequences(sequence<DOMString> a, FrozenArray<Types> b);
  readonly attribute DOMTimeStamp timeStamp;
  readonly attribute record<DOMString, long> recordResult;
  undefined recordParam(record<DOMString, long> a);
  Float32Array typedArrays(Uint8Array a, BigInt64Array b);
  undefined buffers(BufferSource a, ArrayBufferView b);
  readonly attribute ArrayBufferView bufferResult;
  undefined resources(Types a, Types? b, sequence<Types> c);
};
