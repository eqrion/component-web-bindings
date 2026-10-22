[Exposed=Window]
interface Path2D {};

[Exposed=Window]
interface ImageBitmap {};

[Exposed=Window]
interface Node {};

enum CanvasFillRule { "nonzero", "evenodd" };

[Exposed=Window]
interface Canvas {
  constructor();
  constructor(unsigned long width, unsigned long height);
  undefined fill(optional CanvasFillRule fillRule = "nonzero");
  undefined fill(Path2D path, optional CanvasFillRule fillRule = "nonzero");
  undefined drawImage(ImageBitmap image, double dx, double dy);
  undefined drawImage(ImageBitmap image, double dx, double dy, double dw, double dh);
  undefined drawImage(ImageBitmap image, double sx, double sy, double sw, double sh,
                      double dx, double dy, double dw, double dh);
  undefined sameNames(long a);
  undefined sameNames(DOMString a);
  undefined indistinguishable(long a);
  undefined indistinguishable(double a);
  undefined append((Node or DOMString)... nodes);
  static undefined log(DOMString first, DOMString... rest);
  undefined partlyUnsupported(DOMString a);
  undefined partlyUnsupported(any a, any b);
};
