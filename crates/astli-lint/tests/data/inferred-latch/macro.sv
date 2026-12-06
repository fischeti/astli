// What a macro writes is quoted as its call is written: the condition a
// macro is given, an `if` a macro writes whole, a selector and a label a
// macro spells.
`define READY(x) (x && d_i[0])
`define SET(v) if (en_i) v = d_i[1];
`define PICK(a, b) ((a) ^ (b))
`define ONE 2'b01

module macro_paths (
  input  logic       en_i,
  input  logic       sel_i,
  input  logic [1:0] d_i,
  output logic       a_o,
  output logic       b_o,
  output logic       c_o,
  output logic       e_o
);
  always_comb begin
    if (`READY(en_i)) a_o = d_i[1];
  end

  always_comb begin
    `SET(b_o)
  end

  always_comb begin
    case (`PICK(en_i, sel_i))
      1'b1: c_o = d_i[0];
    endcase
  end

  always_comb begin
    case (d_i)
      2'b00:  e_o = sel_i;
      `ONE:   if (en_i) e_o = !sel_i;
      default: e_o = 1'b1;
    endcase
  end
endmodule
