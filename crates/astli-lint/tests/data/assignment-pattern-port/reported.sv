// An untyped assignment pattern connected to a port, which Synopsys VCS or
// RTL Architect was reported to reject: by name or by position, through
// parentheses, on each instance of an instantiation, of a module or an
// interface.
interface cfg_if (
  input logic [1:0][3:0] cfg_i
);
endinterface

module sub (
  input  logic [1:0][3:0] cfg_i,
  input  logic [3:0]      mask_i,
  output logic [3:0]      q_o
);
  assign q_o = (cfg_i[0] ^ cfg_i[1]) & mask_i;
endmodule

module reported (
  output logic [3:0] a_o,
  output logic [3:0] b_o,
  output logic [3:0] c_o
);
  sub u_named (.cfg_i('{default: '0}), .mask_i('1), .q_o(a_o));
  sub u_positional ('{4'h1, 4'h2}, '1, b_o);
  sub u_parens (.cfg_i(('{0: 4'h3, default: '0})), .mask_i('1), .q_o(c_o));
  cfg_if u_if_a (.cfg_i('{default: '1})), u_if_b ('{default: '0});
endmodule
