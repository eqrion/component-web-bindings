[Exposed=Window]
interface XMLHttpRequest {
  attribute DOMString innerHTML;
  readonly attribute DOMString URL;
  undefined texImage2D(long level);
  const unsigned long COLOR_BUFFER_BIT = 0x00004000;
};

[Exposed=Window]
interface WebGL2RenderingContext {
  undefined bindBuffer(unsigned long target);
};

dictionary BiquadFilterOptions {
  float Q;
  float frequency;
};

[Exposed=Window]
interface BiquadFilterNode {
  constructor(optional BiquadFilterOptions options = {});
};

[Exposed=Window]
interface Keywords {
  attribute DOMString type;
  undefined use(DOMString from);
};
