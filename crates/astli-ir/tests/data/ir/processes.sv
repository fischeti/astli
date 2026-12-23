// Each process and assignment is a node that lists the bits it reads and
// writes: a constant select's exactly, a computed one's as some of them,
// and those of the functions it calls, however deep. A process's own
// variables are no signals. What only simulation runs is apart, and a
// package's variable is beyond the module.
package pkg;
  int count;
endpackage

module top #(parameter int W = 8) (
  input logic clk_i,
  input logic rst_ni,
  input logic [W-1:0] a_i,
  input logic [2:0] sel_i,
  inout wire pad_io,
  output logic [W-1:0] y_o,
  output logic q_o = 1'b0,
  output logic [7:0] count_o, zeroed_o
);
  typedef struct packed {
    logic valid;
    logic [6:0] data;
  } word_t;
  word_t w;
  logic [3:0][7:0] mem;
  logic unused;
  logic start = a_i[0];
  wire sum = a_i[1] ^ a_i[2];

  function automatic logic inner();
    return w.valid;
  endfunction
  function automatic logic outer(input logic x);
    logic t;
    t = inner() & x;
    return t;
  endfunction

  always_comb begin
    logic tmp;
    tmp = a_i[7];
    w = '0;
    w.data[2:0] = a_i[6:4];
    w.data[6:3] = {4{tmp}};
  end
  always_ff @(posedge clk_i or negedge rst_ni)
    if (!rst_ni) q_o <= 1'b0;
    else q_o <= outer(sum);
  always_ff @(posedge clk_i) mem[sel_i[1:0]] <= a_i;
  always_latch if (sel_i[2]) y_o[3:0] = mem[1][3:0];
  assign y_o[4] = a_i[sel_i], y_o[W-1:5] = '0;
  assign pad_io = q_o ? sum : 1'bz;
  always @(posedge clk_i) pkg::count = pkg::count + 1;
  initial $display("%b", unused);
  assert property (@(posedge clk_i) sum |-> q_o);

  // Two that lower, here where nothing is simulated, as an older Verilator
  // is wrong about them: a nonblocking assignment wins over a blocking one,
  // and an automatic variable of two states starts as 0.
  always @(posedge clk_i) begin
    if (sel_i[0]) count_o <= count_o + 1;
    if (sel_i[1]) count_o = a_i;
    if (sel_i[2]) count_o[1:0] <= 2'b10;
  end
  always_comb begin
    automatic bit [7:0] zero;
    if (sel_i[0]) zero = a_i;
    zeroed_o = zero;
  end
endmodule
