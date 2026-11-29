// A class may keep a type it declares to itself, or to its subclasses.
class C;
  local typedef logic [3:0] t;
  protected typedef logic [7:0] u;
  t x;
  u y;
endclass
