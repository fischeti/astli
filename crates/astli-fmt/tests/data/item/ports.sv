// Consecutive ports line up in three columns: the direction, the type and the
// name. A port without a type leaves its column empty.
module m #(
  parameter int unsigned Width = 8
) (
  input clk_i,
  input  logic rst_ni,
  input logic [Width-1:0] d_i,
  output logic [Width-1:0] q_o,  // registered
  output tlul_pkg::tl_d2h_t tl_o
);
endmodule
// A port without a direction leaves its column empty: an interface port, or
// an argument that takes the direction of the one before it.
module n (
  input logic clk_i,
  axi_if.slave  bus,
  output logic x
);
endmodule
class c;
  virtual function void check_rd_part(const ref data_model_t exp_data_part, addr_t addr, ref data_t data);
  endfunction
endclass
// A non-ANSI port may join signals, and an interface port declared in the
// body may name a modport.
module o ( { a,b } , c,x,y );
  input a;
  output b;
  input c;
  bus x;
  bus . mp y;
endmodule
