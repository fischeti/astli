// A net, a variable or a port where a constant is needed: a parameter's
// value or override, a generate condition, `case` selector or label, a
// generate loop's header, a declaration's dimension. A parameter, a genvar,
// an enum member, a constant function's locals, what a query of a type
// asks about, a pattern's key, an interface port's parameter and an enum's
// method are constants.
package pkg;
  logic shared;
  localparam int P = shared;
endpackage

interface bus #(parameter int W = 4) ();
endinterface

module sub #(parameter int W = 1) (bus port);
  localparam int V = port.W;
endmodule

module t (input logic [3:0] a, output logic [3:0] y, bus b);
  typedef enum logic [1:0] { Idle, Busy } state_e;
  typedef struct packed { logic [3:0] valid; } cfg_t;
  logic [3:0] v;
  wire n;
  state_e state;
  logic [3:0] valid;
  localparam int P = v;
  parameter int Q = a;
  localparam int R = n + pkg::shared;
  logic [P:0] w;
  logic [v:0] u;
  logic m [a];
  typedef logic [n-1:0] word_t;
  if (v) begin : g_if
  end
  case (a)
    v: begin : g_case
    end
  endcase
  for (genvar i = 0; i < v; i++) begin : g_loop
    localparam int G = i;
  end
  sub #(.W(n)) u_sub (.port(b));
  bus bs [v] ();

  function automatic int clog(int x);
    int r = 0;
    while (x > 1) begin
      x = x >> 1;
      r++;
    end
    return r;
  endfunction

  localparam int Fine = $bits(v) + $size(m) + $left(a) + clog(16) + int'(Busy) + state.num()
      + b.W + $bits(type(v));
  localparam cfg_t Cfg = '{valid: '1};
  logic [$bits(a)-1:0] z;
  assign y = a;
endmodule
