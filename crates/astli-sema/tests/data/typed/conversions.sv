// An implicit conversion stands where a value of one type is used at
// another: of its width, of its signing, from four states to two, and to
// another kind of type; and an operand is extended to the type the
// expression around it is evaluated at, unlike a value given to a target.
module top;
  logic [3:0] a;
  logic [7:0] b;
  logic signed [7:0] s;
  bit [7:0] two;
  real r;
  int i;
  typedef enum logic [1:0] {IDLE, BUSY} state_t;
  state_t state;
  assign b = a;
  assign s = b;
  assign two = b;
  assign b = a + a;
  assign b = {a, a} * 2;
  always_comb begin
    r = i;
    i = r;
    state = IDLE;
    b = state;
    if (a == b) i = 0;
  end
endmodule
