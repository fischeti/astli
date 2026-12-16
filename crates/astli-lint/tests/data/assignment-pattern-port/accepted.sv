// Not an untyped assignment pattern on a port: a typed pattern, a signal, a
// concatenation, a parameter's value, a subroutine's argument, and what a
// macro's body or its argument writes.
`define CFG(v) .cfg_i(v)
`define ZERO_CFG .cfg_i('{default: '0})

module sub #(
  parameter logic [1:0][3:0] Init = '0
) (
  input  logic [1:0][3:0] cfg_i,
  output logic [3:0]      q_o
);
  assign q_o = cfg_i[0] ^ cfg_i[1] ^ Init[0];
endmodule

module accepted (
  output logic [3:0] a_o,
  output logic [3:0] b_o,
  output logic [3:0] c_o,
  output logic [3:0] d_o,
  output logic [3:0] e_o,
  output logic [3:0] f_o
);
  typedef logic [1:0][3:0] cfg_t;

  function automatic logic [3:0] fold(cfg_t cfg);
    return cfg[0] ^ cfg[1];
  endfunction

  cfg_t cfg;

  assign cfg = '{default: '0};
  sub u_typed (.cfg_i(cfg_t'{default: '0}), .q_o(a_o));
  sub u_signal (.cfg_i(cfg), .q_o(b_o));
  sub u_concat ({4'h1, 4'h2}, c_o);
  sub #(.Init('{4'h1, 4'h2})) u_param (.cfg_i(cfg), .q_o(d_o));
  assign e_o = fold('{4'h1, 4'h2});
  // A macro's body and its arguments are text the tree does not parse.
  sub u_macro (`CFG('{default: '1}), .q_o(f_o));
  sub u_macro_body (`ZERO_CFG, .q_o());
endmodule
