// Each iteration of a generate loop is checked, also where only a later one
// is at fault: a bound, an index, an override, a cast, an enum's member or a
// name may take the genvar's value, by itself or through a parameter.
interface bus_if #(parameter int W = 8);
  logic [W-1:0] data;
  localparam int Table[2] = '{1, 2};
endinterface

interface other_if;
endinterface

module sink #(parameter int W = 8) (input logic [W-1:0] a);
  logic y;
  if (W > 2) begin : g_wide
    typedef enum logic [1:0] {A, B, C = 2'(W + 1), D = 2'd0} e;
  end
endmodule

module takes (bus_if bus);
endmodule

module top (input logic clk, input logic [7:0] v, output logic [7:0] o);
  localparam int Ns[2] = '{1, 2};
  const int Cs[2] = '{1, 2};
  typedef logic [1:0] pair_t[2];
  typedef logic [2:0] triple_t[2];
  logic [7:0] mem[4];
  logic [3:0] t2[2];
  logic [3:0] w0, w1, w2, w3, w4;

  // Alike: an element of a variable.
  for (genvar i = 0; i < 4; i++) begin : g_alike
    always_ff @(posedge clk) if (v[1:0] == i) mem[i] <= v + Cs[i];
    real r;
    logic bad;
    assign bad = v[i] & r;
  end

  for (genvar i = 0; i < 3; i++) begin : g_index
    localparam int N = Ns[i];
  end
  for (genvar i = 0; i < 3; i++) begin : g_through
    localparam int J = i + 1;
    if (1) begin : g_inner
      localparam int K = J;
      if (1) begin : g_deep
        logic [31:0] x;
        assign x = Ns[K - 1];
      end
    end
  end
  for (genvar i = 0; i < 3; i++) begin : g_guard
    int x, y, z;
    assign x = i < 2 ? Ns[1] : Ns[2];
    assign y = i < 2 || Ns[3] > 0;
    always_comb if (i == 2) z = Ns[4]; else z = 0;
  end
  for (genvar i = 1; i < 4; i++) begin : g_bound
    logic [1:0] a[i];
    logic [1:0] b[2];
    assign a = b;
    typedef logic [i:0] vec_t;
    vec_t c[2], d[2];
    logic [1:0] e[2];
    assign c = e;
    logic [i-1:0] f[2];
    if (1) begin : g_uses
      assign f = b;
    end
  end
  for (genvar i = 1; i >= 0; i--) begin : g_part
    assign w0 = v[0+:i];
    assign w1 = {i{v[0]}};
  end
  for (genvar i = 0; i < 3; i++) begin : g_enum
    typedef enum logic [1:0] {A = 2'(i), B = 2'd1, C = 2'd3} e_t;
    e_t e;
  end
  for (genvar i = 0; i < 3; i++) begin : g_type
    localparam type T = logic [i:0];
    T a[2];
    logic [2:0] b[2];
    assign a = b;
  end
  for (genvar i = 0; i < 4; i++) begin : g_sink
    sink #(.W(i + 1)) u_sink (.a(v[i:0]));
  end
  for (genvar i = 0; i < 3; i++) begin : g_function
    function automatic int pick(input int n);
      return Ns[i] + n;
    endfunction
    assign w2 = pick(i);
  end
  for (genvar i = 0; i < 3; i++) begin : g_const_call
    localparam int S = $clog2(i);
    logic [S:0] a[2];
    logic [1:0] b[2];
    assign a = b;
  end

  for (genvar i = 0; i < 2; i++) begin : g_bus
    if (i == 0) begin : g_if
      bus_if u ();
      real r;
      takes u_t (.bus(u));
    end else begin : g_if
      other_if u ();
      logic r;
      takes u_t (.bus(u));
    end
    logic q;
    assign q = ~g_if.r;
  end
  bus_if u_bus[2] ();
  for (genvar i = 0; i < 2; i++) begin : g_param
    logic x;
    assign x = u_bus[i].Table[i + 1];
  end
  for (genvar i = 0; i < 2; i++) begin : g_outer
    for (genvar j = 0; j < 2; j++) begin : g_nested
      logic x;
      assign x = Ns[i + j];
    end
  end
  for (genvar i = 0; i < 3; i++) begin : g_other
    if (i == 2) begin : g_last
      assign w3 = Ns[i];
    end
  end
  for (genvar i = 0; i < 2; i++) begin : g_choice
    if (i == 1) begin : g_x
      real r;
    end else begin : g_x
      logic r;
    end
    if (1) begin : g_y
      assign w4 = ~g_x.r;
    end
  end
endmodule
