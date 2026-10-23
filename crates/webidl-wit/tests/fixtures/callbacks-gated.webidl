// features: subtyping,unions,overloads
callback EventListener = undefined (Event event);

[Exposed=Window]
interface Event {
  undefined listen(EventListener l);
};
