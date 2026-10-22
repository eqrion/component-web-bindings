enum ParamOnly { "same-origin", "rgba8unorm-srgb" };
enum Returned { "visible", "hidden" };
enum BadLabels { "", "2d", "text/html" };

[Exposed=Window]
interface Enums {
  undefined set(ParamOnly a, BadLabels b);
  readonly attribute Returned state;
};
