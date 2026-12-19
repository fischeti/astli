// What sema cannot evaluate stays unknown, with the reason it cannot: a
// constant whose value only running gives, or that names what nothing
// declares, is still a constant.
module top;
  localparam int Runtime = $urandom;
  localparam int Unresolved = Nowhere + 1;
  logic [7:0] q;
  assign q = Runtime;
  assign q = Unresolved;
  assign q = Nowhere;
endmodule
