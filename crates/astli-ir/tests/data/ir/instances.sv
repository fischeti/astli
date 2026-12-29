// What each port of an instance is connected to: by position, by name, by
// `.name` and by `.*`, one left out not listed. An array's elements are
// one instance. A definition no file declares may do anything with what it
// is given, and a gate is a node.
module child (input logic a, input logic [3:0] b, output logic [3:0] y, inout wire p);
endmodule

module bound (input logic a);
endmodule

// `.c()` leaves the port open for all its default, an empty position does not.
module given (input var bit [1:0] c = 2'b10);
endmodule

module top (input logic a, input logic [3:0] b, output logic [3:0] y, inout wire p);
  logic [3:0] hi, lo, idx;
  logic [7:0] many;
  child u_position (a, b, {hi[1:0], lo[3:2]}, p);
  child u_name (.b(b ^ {4{a}}), .y(hi), .p(), .a);
  child u_star (.y(many[idx[2:0]+:4]), .*);
  child u_array[1:0] (.a, .b, .y(many), .p);
  missing u_missing (.x(a), .y(lo[0]));
  and u_and (y[0], a, b[0]);
  given u_open (.c());
  given u_empty (,);
  assign implicit_net = a;
endmodule

bind top bound u_bound (.a(b[1]));
