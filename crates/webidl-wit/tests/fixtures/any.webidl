callback EventHandlerNonNull = any (Event event);
typedef EventHandlerNonNull? EventHandler;

dictionary MessageInit {
  any data;
};

[Exposed=Window]
interface Event {};

[Exposed=Window]
interface Any {
  undefined param(any a, optional any b, object c);
  any result();
  readonly attribute sequence<any> list;
  attribute any settable;
  object objectResult();
  MessageInit message(MessageInit init);
  attribute EventHandler onclick;
  undefined overloaded(DOMString a);
  undefined overloaded(any a);
};

[Exposed=Window]
namespace console {
  undefined log(any... data);
};
