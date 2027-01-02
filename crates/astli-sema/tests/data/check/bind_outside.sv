// What a `bind` writes sees what its target declares and imports, and not
// what the file does outside its definitions, though Verilator takes it. An
// override of a type parameter is the exception: its type must be declared
// for both the `bind` and the target. In the value of a connection such a
// name may declare a net, as any other the target does not declare.
package pkg;
  localparam int OfPackage = 4;
  localparam int Imported = 5;
endpackage

localparam int Width = 3;
typedef enum logic {Idle, Busy} state_e;
typedef struct packed {int width;} config_t;
localparam config_t Config = '{width: 2};
function automatic int twice(int x);
  return 2 * x;
endfunction
import pkg::Imported;

module target;
  import pkg::OfPackage;
  localparam int Own = 2;
  logic q;
endmodule

module chk #(parameter int P = 1, parameter type T = logic) (input logic a);
endmodule

bind target chk #(.P(Width)) u_parameter (.a(q));
bind target chk #(.P(Busy)) u_member (.a(q));
bind target chk #(.P(Config.width)) u_struct (.a(q));
bind target chk #(.P(twice(2))) u_function (.a(q));
bind target chk #(.P(Imported)) u_imported (.a(q));
bind target chk #(.P(Own), .T(state_e)) u_type (.a(q));
bind target chk #(.P(OfPackage)) u_of_target (.a(q));
bind target chk #(.P(pkg::Imported)) u_scoped (.a(q));
bind target chk u_connection (.a(Width));
bind target chk u_path (.a(top.seen));

module top;
  logic seen;
  target u_t ();
endmodule
