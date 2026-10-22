[Exposed=Window]
interface AbortSignal {};

dictionary EventListenerOptions {
  boolean capture = false;
};

dictionary AddEventListenerOptions : EventListenerOptions {
  boolean passive;
  AbortSignal signal;
};

dictionary Returned {
  required DOMString name;
  AbortSignal signal;
};

dictionary Recursive {
  DOMString name;
  sequence<Recursive> children;
};

dictionary Empty {};

dictionary NullableDefault {
  DOMString? value = "x";
};

[Exposed=Window]
interface Dictionaries {
  undefined listen(optional AddEventListenerOptions options = {});
  Returned get(Returned input);
  undefined recursive(Recursive r);
  undefined trailingEmpty(long a, optional Empty options = {});
  undefined middleEmpty(optional Empty options = {}, long a);
  undefined nullableDefault(NullableDefault d);
};
