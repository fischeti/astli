// A use of a `let` has the type its expression has with the arguments in
// place: a formal with no type is what it is given, or its default, and one
// with a type is of that type, whatever it is given.
package p;
  typedef enum logic [1:0] {Idle, Busy} state_e;
  let either(a, b) = a | b;
  let width = 12;
endpackage

module m;
  import p::*;

  logic [7:0] a;
  logic [11:0] b;
  int i;
  real r;
  state_e state;
  string words [$];

  let max(a, b) = (a > b) ? a : b;
  let same(x, y = b) = x == y;
  let sum = a + b;
  let cast(byte x, y) = x + y;
  let mixed(untyped x, logic [3:0] y) = {x, y};
  let ranged([5:0] x) = x;
  let product(x, y) = ($bits(x) + $bits(y))'(x * y);
  let twice(x) = max(x, x) + sum;
  let longest(q) = q.max with (item.len());

  assign a = max(a, b);
  assign r = max(i, r);
  assign state = max(state, state);
  assign a = max(.b(a), .a(8'd3));
  assign a[0] = same(i);
  assign a[0] = same(a, i);
  assign i = sum;
  assign i = sum();
  assign i = cast(a, r);
  assign i = mixed(a, b);
  assign i = ranged(r);
  assign i = product(a, b);
  assign r = twice(r);
  assign i = twice(a);
  assign words = longest(words);
  assign i = max(max(a, b), max(i, a));
  assign b = p::either(a, state);
  assign b = width;

  // These are no use of a `let` the standard allows.
  let endless(x) = endless(x);
  let growing(x) = growing({x, x});
  assign i = endless(a);
  assign i = growing(a);
  assign i = max(a);
endmodule
